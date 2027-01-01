//! Read-only connectivity and data quality checks using the desktop adapters.
//! Example: cargo run --locked -p flowsurface-exchange --example okx_probe -- ETH-USDT-SWAP
use flowsurface_exchange::{
    Event, PushFrequency, Ticker, TickerInfo, Timeframe, UnixMs,
    adapter::{AdapterHandles, Exchange, OkxSample, StreamConfig, Venue, okx_endpoints},
    unit::qty::{SizeUnit, set_preferred_currency},
};
use futures::StreamExt;
use serde_json::Value;
use std::{collections::BTreeMap, process::ExitCode, time::Duration};
use tokio::time::{Instant, timeout};

fn stamp() -> String {
    chrono::Utc::now().to_rfc3339()
}

async fn check_rest(client: &reqwest::Client, path: &str) -> Result<(), String> {
    let response = client
        .get(format!("{}/market/{path}", okx_endpoints().rest))
        .send()
        .await
        .map_err(|e| format!("{e:?}"))?
        .error_for_status()
        .map_err(|e| e.to_string())?;
    let v: Value = response.json().await.map_err(|e| e.to_string())?;
    if v["code"] != "0" {
        return Err(format!("{} {}", v["code"], v["msg"]));
    }
    let rows = v["data"]
        .as_array()
        .filter(|rows| !rows.is_empty())
        .ok_or("empty response")?;
    let book = path.starts_with("books?");
    let ts = if book {
        if ["bids", "asks"]
            .iter()
            .any(|key| rows[0][key].as_array().is_none_or(Vec::is_empty))
        {
            return Err("empty book side".into());
        }
        &rows[0]["ts"]
    } else {
        &rows[0][0]
    };
    let ts = ts
        .as_str()
        .and_then(|s| s.parse::<u64>().ok())
        .ok_or("invalid timestamp")?;
    let distance = UnixMs::now().as_u64().abs_diff(ts);
    if distance > if book { 15_000 } else { 150_000 } {
        return Err(format!(
            "stale data or incorrect local clock: ts={ts} difference={distance}ms"
        ));
    }
    println!(
        "{} HTTP {} rows={} latest_ts={ts} clock_difference_ms={distance}",
        stamp(),
        path,
        rows.len()
    );
    Ok(())
}

fn report(label: &str, result: Result<(), String>) -> bool {
    match result {
        Ok(()) => true,
        Err(err) => {
            println!("{} FAIL {label} | {err}", stamp());
            false
        }
    }
}

const SOAK: Duration = Duration::from_secs(120);

/// In extended mode count contiguous exchange time and elapsed wall time.
/// Reject a silent book or a missing minute even if the feed later catches up.
#[derive(Default)]
struct Soak {
    first: Option<(Instant, u64)>,
    last_book: Option<(Instant, u64)>,
    last_minute: Option<u64>,
    aligned_minutes: u32,
    max_gap_ms: u64,
}

impl Soak {
    fn book(&mut self, now: Instant, ts: u64) -> Result<(), String> {
        if let Some((at, prev)) = self.last_book {
            if ts < prev || ts - prev > 10_000 || now.duration_since(at) > Duration::from_secs(10) {
                return Err(format!("book continuity lost: prev={prev} ts={ts}"));
            }
            if ts == prev {
                return Ok(());
            }
            self.max_gap_ms = self.max_gap_ms.max(ts - prev);
        }
        self.last_book = Some((now, ts));
        Ok(())
    }

    fn aligned(&mut self, now: Instant, book: u64, minute: u64) -> Result<bool, String> {
        let (start, first) = *self.first.get_or_insert((now, book));
        if let Some(last) = self.last_minute
            && minute != last
            && minute != last + 60_000
        {
            return Err(format!(
                "missing aligned minute: last={last} current={minute}"
            ));
        }
        if self.last_minute != Some(minute) {
            self.aligned_minutes += 1;
            self.last_minute = Some(minute);
            println!(
                "{} aligned minute={minute} count={}",
                stamp(),
                self.aligned_minutes
            );
        }
        Ok(now.duration_since(start) >= SOAK
            && Duration::from_millis(book.saturating_sub(first)) >= SOAK)
    }
}

async fn inspect(handles: &AdapterHandles, info: TickerInfo, extended: bool) -> Result<(), String> {
    let venue = info.exchange();
    let freq = PushFrequency::ServerDefault;
    let mut depth = handles.depth_stream(&StreamConfig::new(info, venue, None, freq));
    let mut trades = handles.trade_stream(&StreamConfig::new(vec![info], venue, None, freq));
    let mut candles = handles.kline_stream(&StreamConfig::new(
        vec![(info, Timeframe::M1)],
        venue,
        None,
        freq,
    ));
    let mut frames = 0;
    let mut ready = [false; 3];
    let mut retries = 0;
    let mut sample = OkxSample::default();
    let mut trade_count = 0;
    let mut candle_seen = false;
    let mut footprint = BTreeMap::new();
    let mut soak = Soak::default();
    let mut bar_updates = 0;
    let deadline = tokio::time::sleep(Duration::from_secs(35));
    tokio::pin!(deadline);
    loop {
        let (channel, event) = tokio::select! {
            _= &mut deadline => return Err(format!("timeout: books={frames} trades={trade_count} 1m_candle={candle_seen}")),
            v=depth.next()=>("books",v),
            v=trades.next()=>("trades",v),
            v=candles.next()=>("candle1m",v),
        };
        match event.ok_or_else(|| format!("{channel} ended"))? {
            Event::Connected(_) => {
                ready[match channel {
                    "books" => 0,
                    "trades" => 1,
                    _ => 2,
                }] = true;
                println!("{} {channel} subscription ready", stamp());
            }
            Event::Disconnected(_, why) => {
                if extended {
                    return Err(format!(
                        "soak interrupted: {channel} disconnected after {frames} book frames: {why}"
                    ));
                }
                retries += 1;
                println!("{} {channel} disconnected: {why}, retry {retries}", stamp());
                ready[match channel {
                    "books" => 0,
                    "trades" => 1,
                    _ => 2,
                }] = false;
                frames = 0;
                sample = OkxSample::default();
                candle_seen = false;
                bar_updates = 0;
                trade_count = 0;
                footprint.clear();
            }
            Event::DepthReceived(_, ts, book) => {
                if book.bids.is_empty() || book.asks.is_empty() {
                    return Err("empty live book side".into());
                }
                let ts = ts.as_u64();
                if UnixMs::now().as_u64().abs_diff(ts) > 15_000 {
                    return Err(format!("stale depth or clock error: {ts}"));
                }
                if frames == 0 {
                    println!(
                        "{} snapshot ts={ts} bids={} asks={}",
                        stamp(),
                        book.bids.len(),
                        book.asks.len()
                    );
                }
                if extended {
                    soak.book(Instant::now(), ts)?;
                }
                frames += 1;
                sample.observe_book(ts);
            }
            Event::TradesReceived(_, _, batch) => {
                for trade in batch.iter() {
                    let ts = trade.time.as_u64();
                    if UnixMs::now().as_u64().abs_diff(ts) > 15_000 {
                        return Err(format!("stale trade or clock error: {ts}"));
                    }
                    let row = footprint
                        .entry((ts / 60_000, trade.price))
                        .or_insert([0.0; 2]);
                    row[trade.is_sell as usize] += trade.qty.to_f64();
                    sample.observe_trade(ts);
                    trade_count += 1;
                }
            }
            Event::KlineReceived(_, bar) => {
                if UnixMs::now().as_u64().abs_diff(bar.time.as_u64()) > 120_000 {
                    return Err("stale candle or clock error".into());
                }
                sample.observe_candle(bar.time.as_u64());
                candle_seen = true;
                bar_updates += 1;
            }
            _ => {}
        }
        if ready.iter().all(|r| *r)
            && let Some((d, t, c)) = sample.aligned(UnixMs::now().as_u64())
        {
            if extended {
                let now = Instant::now();
                if soak.first.is_none() {
                    deadline
                        .as_mut()
                        .reset(now + SOAK + Duration::from_secs(35));
                }
                if !soak.aligned(now, d, c)? {
                    continue;
                }
                println!(
                    "{} soak_seconds={} aligned_minutes={} max_exchange_book_gap_ms={}",
                    stamp(),
                    SOAK.as_secs(),
                    soak.aligned_minutes,
                    soak.max_gap_ms
                );
            }
            println!(
                "{} books={frames} trades={trade_count} candle_updates={bar_updates} retries={retries} last_depth_ts={d} last_trade_ts={t} candle_ts={c}",
                stamp()
            );
            println!("Partial sample from public trades, in base units. No historical backfill.");
            for ((minute, price), [buy, sell]) in footprint {
                println!(
                    "minute_ts={} price={} aggressive_buy={buy:.8} aggressive_sell={sell:.8}",
                    minute * 60_000,
                    price.to_f64()
                );
            }
            return Ok(());
        }
    }
}

#[tokio::main(flavor = "current_thread")]
async fn main() -> ExitCode {
    let endpoints = okx_endpoints();
    println!(
        "{} OKX {} | {} | wss://{}",
        stamp(),
        endpoints.region,
        endpoints.rest,
        endpoints.ws
    );
    let mut extended = false;
    let mut instrument = None;
    for arg in std::env::args().skip(1) {
        if arg == "--soak" && !extended {
            extended = true;
        } else if !arg.starts_with('-') && instrument.is_none() {
            instrument = Some(arg);
        } else {
            eprintln!("Usage: okx_probe [INSTRUMENT] [--soak]");
            return ExitCode::FAILURE;
        }
    }
    if extended {
        println!(
            "{} Extended check: {} seconds after first alignment",
            stamp(),
            SOAK.as_secs()
        );
    }
    let symbol = match instrument {
        Some(value) => value.to_ascii_uppercase(),
        None => match endpoints.diagnostic_symbol() {
            Ok(symbol) => symbol,
            Err(reason) => {
                eprintln!("{reason}");
                return ExitCode::FAILURE;
            }
        },
    };
    if symbol.len() > 28
        || symbol.is_empty()
        || !symbol
            .bytes()
            .all(|c| c.is_ascii_alphanumeric() || c == b'-')
    {
        eprintln!("Expected an OKX instrument, e.g. ETH-USDT-SWAP or ETH-USDT");
        return ExitCode::FAILURE;
    }
    println!(
        "{} DepthLens public feed check {} | {symbol}",
        stamp(),
        env!("CARGO_PKG_VERSION")
    );
    let exchange = if symbol.ends_with("-USD-SWAP") {
        Exchange::OkexInverse
    } else if symbol.ends_with("-SWAP") {
        Exchange::OkexLinear
    } else {
        Exchange::OkexSpot
    };
    if exchange == Exchange::OkexInverse {
        eprintln!("Volume check supports linear perpetuals and spot only.");
        return ExitCode::FAILURE;
    }
    let ticker = Ticker::new(&symbol, exchange);
    set_preferred_currency(SizeUnit::Base);
    let (handles, client) = match AdapterHandles::okx_public() {
        Ok(pair) => pair,
        Err(e) => {
            eprintln!("{} FAIL network configuration | {e}", stamp());
            return ExitCode::FAILURE;
        }
    };
    println!(
        "{} OKX network: explicit proxy={} extra trust bundle={}",
        stamp(),
        std::env::var_os("DEPTHLENS_OKX_PROXY").is_some(),
        std::env::var_os("DEPTHLENS_OKX_CA_PEM").is_some()
    );
    let book = format!("books?instId={symbol}&sz=5");
    let hist = format!("history-candles?instId={symbol}&bar=1m&limit=3");
    let markets = [ticker.market_type()];
    let (transport, snapshot, history, meta) = tokio::join!(
        async {
            handles
                .check_okx_transport()
                .await
                .map_err(|e| e.to_string())
        },
        check_rest(&client, &book),
        check_rest(&client, &hist),
        timeout(
            Duration::from_secs(17),
            handles.fetch_ticker_metadata(Venue::Okex, &markets)
        )
    );
    if transport.is_ok() {
        println!(
            "{} {} TCP + TLS verified, subscriptions pending",
            stamp(),
            endpoints.ws
        );
    }
    let mut ok = report("WebSocket transport", transport);
    ok &= report("HTTP snapshot", snapshot);
    ok &= report("HTTP 1m history", history);
    let data = meta
        .map_err(|_| "metadata timeout".to_owned())
        .and_then(|r| r.map_err(|e| e.to_string()))
        .and_then(|m| {
            m.get(&ticker)
                .copied()
                .flatten()
                .ok_or("instrument unavailable in this market".into())
        });
    match data {
        Ok(info) => {
            println!(
                "{} instrument {ticker} tick={} contract={:?}",
                stamp(),
                info.min_ticksize.as_f64(),
                info.contract_size.map(|v| v.as_f64())
            );
            let end = UnixMs::now().as_u64() / 60_000 * 60_000;
            let result = handles
                .fetch_klines_page(info, Timeframe::M1, (end - 180_000).into(), end.into())
                .await
                .map_err(|e| e.to_string())
                .and_then(|page| {
                    if !page.data.iter().map(|bar| bar.time.as_u64()).eq([end - 180_000, end - 120_000, end - 60_000]) {
                        return Err(format!(
                            "expected 3 consecutive completed minutes before {end}, received {} rows",
                            page.data.len()
                        ));
                    }
                    println!(
                        "{} desktop history: 3 completed one-minute candles",
                        stamp()
                    );
                    Ok(())
                });
            ok &= report("desktop history", result);
            ok &= report(
                "live subscriptions",
                inspect(&handles, info, extended).await,
            );
        }
        Err(err) => {
            println!(
                "{} FAIL metadata | {err}. Live data check skipped without instrument units.",
                stamp()
            );
            ok = false;
        }
    }
    if ok {
        println!("{} PASS public sample only. GUI not tested here.", stamp());
        ExitCode::SUCCESS
    } else {
        println!("{} INCOMPLETE. No simulated data used.", stamp());
        ExitCode::FAILURE
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn extended_sample_requires_elapsed_and_exchange_time() {
        let mut s = Soak::default();
        let now = Instant::now();
        assert!(!s.aligned(now, 61_000, 60_000).unwrap());
        assert!(
            !s.aligned(now + Duration::from_secs(60), 121_000, 120_000)
                .unwrap()
        );
        assert!(
            !s.aligned(now + Duration::from_secs(119), 181_000, 180_000)
                .unwrap()
        );
        assert!(!s.aligned(now + SOAK, 180_999, 180_000).unwrap());
        assert!(s.aligned(now + SOAK, 181_000, 180_000).unwrap());
        assert_eq!(s.aligned_minutes, 3);
    }

    #[test]
    fn soak_rejects_a_missing_minute_or_stalled_book() {
        let mut s = Soak::default();
        let now = Instant::now();
        s.aligned(now, 61_000, 60_000).unwrap();
        assert!(s.aligned(now + SOAK, 181_000, 180_000).is_err());
        s.book(now, 61_000).unwrap();
        s.book(now + Duration::from_secs(9), 61_000).unwrap();
        assert!(s.book(now + Duration::from_secs(11), 61_001).is_err());
        assert!(s.book(now, 60_000).is_err());
        assert!(s.book(now, 71_001).is_err());
    }
}
