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
use tokio::time::timeout;

fn stamp() -> String {
    chrono::Utc::now().to_rfc3339()
}

// This check stays independent of REST metadata. A successful TLS handshake
// alone does not certify that any market subscription was accepted.
async fn socket_tls() -> Result<(), String> {
    use tokio_rustls::{
        TlsConnector,
        rustls::{ClientConfig, RootCertStore},
    };
    let host = okx_endpoints().ws;
    let tcp = timeout(
        Duration::from_secs(8),
        tokio::net::TcpStream::connect((host, 443)),
    )
    .await
    .map_err(|_| "TCP timeout")?
    .map_err(|e| format!("TCP {e}"))?;
    println!("{} {host} TCP connected", stamp());
    let roots = RootCertStore::from_iter(webpki_roots::TLS_SERVER_ROOTS.iter().cloned());
    let config = ClientConfig::builder()
        .with_root_certificates(roots)
        .with_no_client_auth();
    let tls = TlsConnector::from(std::sync::Arc::new(config));
    timeout(
        Duration::from_secs(8),
        tls.connect(host.try_into().map_err(|_| "invalid hostname")?, tcp),
    )
    .await
    .map_err(|_| "TLS handshake timeout")?
    .map_err(|e| format!("TLS {e}"))?;
    println!(
        "{} {host} TLS verified, subscription not yet checked",
        stamp()
    );
    Ok(())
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

async fn inspect(handles: &AdapterHandles, info: TickerInfo) -> Result<(), String> {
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
            }
            _ => {}
        }
        if ready.iter().all(|r| *r)
            && let Some((d, t, c)) = sample.aligned(UnixMs::now().as_u64())
        {
            println!(
                "{} books={frames} trades={trade_count} retries={retries} last_depth_ts={d} last_trade_ts={t} candle_ts={c}",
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
    let symbol = std::env::args()
        .nth(1)
        .unwrap_or_else(|| endpoints.sample.into())
        .to_uppercase();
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
    let client = reqwest::Client::builder()
        .timeout(Duration::from_secs(12))
        .build()
        .expect("HTTP client");
    let handles = AdapterHandles::spawn_venues(&client, [Venue::Okex], None);
    let book = format!("books?instId={symbol}&sz=5");
    let hist = format!("history-candles?instId={symbol}&bar=1m&limit=3");
    let markets = [ticker.market_type()];
    let (transport, snapshot, history, meta) = tokio::join!(
        socket_tls(),
        check_rest(&client, &book),
        check_rest(&client, &hist),
        timeout(
            Duration::from_secs(17),
            handles.fetch_ticker_metadata(Venue::Okex, &markets)
        )
    );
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
            ok &= report("live subscriptions", inspect(&handles, info).await);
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
