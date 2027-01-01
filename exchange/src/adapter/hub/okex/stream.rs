use crate::{
    Event, Price, PushFrequency, Ticker, TickerInfo, Timeframe, Trade,
    adapter::{
        MarketKind, StreamKind, StreamTicksize,
        hub::{HeartbeatPolicy, TradeBuffer, WsAdapter, WsSession, WsTransport},
    },
    depth::{DeOrder, DepthPayload, DepthUpdate, LocalDepthCache},
    serde_util::{self, de_string_to_number},
    unit::qty::{QtyNormalization, SizeUnit, volume_size_unit},
};

use super::{okx_endpoints, raw_qty_unit_from_market_type, timeframe_to_okx_bar};
use fastwebsockets::Frame;
use futures::Stream;
use rustc_hash::{FxHashMap, FxHashSet};
use serde::Deserialize;
use serde_json::Value;
use std::collections::HashMap;
use std::time::Instant;
use std::{sync::Arc, time::Duration};

const OKX_PING_PAYLOAD: &[u8] = b"ping";
const OKX_HEARTBEAT: HeartbeatPolicy = HeartbeatPolicy::ping_after_idle_text(
    OKX_PING_PAYLOAD,
    Duration::from_secs(20),
    Duration::from_secs(20),
);

#[derive(Deserialize, Debug)]
struct SonicTrade {
    #[serde(rename = "ts", deserialize_with = "de_string_to_number")]
    pub time: u64,
    #[serde(rename = "px", deserialize_with = "de_string_to_number")]
    pub price: f64,
    #[serde(rename = "sz", deserialize_with = "de_string_to_number")]
    pub qty: f64,
    #[serde(
        rename = "tradeId",
        default,
        deserialize_with = "serde_util::de_opt_string_to_number"
    )]
    pub id: Option<u64>,
    pub side: Side,
}

#[derive(Deserialize, Debug)]
#[serde(rename_all = "lowercase")]
enum Side {
    #[serde(alias = "BUY")]
    Buy,
    #[serde(alias = "SELL")]
    Sell,
}

#[derive(Deserialize)]
struct Book {
    #[serde(rename = "seqId")]
    seq: u64,
    #[serde(rename = "prevSeqId")]
    prev: i64,
    #[serde(deserialize_with = "de_string_to_number")]
    ts: u64,
    bids: Vec<DeOrder>,
    asks: Vec<DeOrder>,
}

// Bound both message count and total encoded size while waiting for the ACKs.
const EARLY_FRAMES: usize = 256;
const EARLY_BYTES: usize = 1024 * 1024;
const ACK_TIMEOUT: Duration = Duration::from_secs(12);
const SNAPSHOT_TIMEOUT: Duration = Duration::from_secs(15);
// The books channel sends an empty update after about a minute of inactivity.
const BOOK_TIMEOUT: Duration = Duration::from_secs(75);

struct Subscription {
    message: Value,
    pending: Vec<Value>,
    started: Instant,
    confirmed: Option<Instant>,
    early: Vec<Value>,
    early_bytes: usize,
}

impl Subscription {
    fn new(message: Value) -> Self {
        Self {
            message,
            pending: Vec::new(),
            started: Instant::now(),
            confirmed: None,
            early: Vec::new(),
            early_bytes: 0,
        }
    }

    fn reset(&mut self) {
        self.pending = self.message["args"].as_array().cloned().unwrap_or_default();
        self.started = Instant::now();
        self.confirmed = None;
        self.early.clear();
        self.early_bytes = 0;
    }

    fn ready(&self) -> bool {
        self.confirmed.is_some()
    }

    fn check(&self) -> Result<(), String> {
        if let Some(missing) = self.pending.first()
            && self.started.elapsed() >= ACK_TIMEOUT
        {
            return Err(format!(
                "OKX subscription confirmation timed out: {missing}"
            ));
        }
        Ok(())
    }

    fn decode(&mut self, payload: &[u8]) -> Result<Vec<Value>, String> {
        self.check()?;
        if payload == b"pong" {
            return Ok(Vec::new());
        }
        let v: Value =
            serde_json::from_slice(payload).map_err(|e| format!("OKX invalid JSON: {e}"))?;
        let arg = &v["arg"];
        let matches = |expected: &Value| {
            expected["channel"] == arg["channel"] && expected["instId"] == arg["instId"]
        };
        match v["event"].as_str() {
            Some("subscribe") => {
                let count = self.pending.len();
                self.pending.retain(|expected| !matches(expected));
                if count != self.pending.len() {
                    log::info!("OKX subscribed: {arg}");
                    if self.pending.is_empty() {
                        self.confirmed = Some(Instant::now());
                        self.early_bytes = 0;
                        return Ok(std::mem::take(&mut self.early));
                    }
                }
            }
            Some("error" | "channel-conn-count-error" | "unsubscribe") => {
                return Err(format!(
                    "OKX subscription failed: {} {} {}",
                    v["code"], v["msg"], arg
                ));
            }
            Some("notice") => log::warn!("OKX service notice: {}", v["msg"]),
            Some(_) => {}
            None if self.ready() => return Ok(vec![v]),
            None => {
                if !self.message["args"]
                    .as_array()
                    .is_some_and(|args| args.iter().any(matches))
                {
                    return Err(format!("OKX unexpected pre-ack data: {arg}"));
                }
                if self.early.len() >= EARLY_FRAMES
                    || payload.len() > EARLY_BYTES - self.early_bytes
                {
                    return Err("OKX pre-ack queue full, resubscribing".into());
                }
                self.early_bytes += payload.len();
                self.early.push(v);
            }
        }
        Ok(Vec::new())
    }
}

async fn connect_and_subscribe(
    streams: &Value,
    topic: &str,
    proxy_cfg: Option<&crate::proxy::Proxy>,
) -> Result<WsTransport, String> {
    let domain = okx_endpoints().ws;
    let url = format!("wss://{domain}/ws/v5/{topic}");

    let mut websocket = WsTransport::establish(domain, &url, proxy_cfg)
        .await
        .map_err(|err| format!("Failed to connect: {err}"))?;

    tokio::time::timeout(
        ACK_TIMEOUT,
        websocket.write_frame(Frame::text(fastwebsockets::Payload::Owned(
            streams.to_string().into_bytes(),
        ))),
    )
    .await
    .map_err(|_| "OKX subscription write timed out")?
    .map_err(|e| format!("Failed subscribing: {e}"))?;

    Ok(websocket)
}

// A venue may replay a recent execution after a reconnect. Preserve out-of-order
// executions and scope the bounded cache to a single instrument and adapter.
#[derive(Default)]
struct RecentTrades {
    order: std::collections::VecDeque<u64>,
    ids: FxHashSet<u64>,
}

impl RecentTrades {
    fn insert(&mut self, id: u64) -> bool {
        if !self.ids.insert(id) {
            return false;
        }
        self.order.push_back(id);
        if self.order.len() > 4096
            && let Some(old) = self.order.pop_front()
        {
            self.ids.remove(&old);
        }
        true
    }
}

struct TradeAdapter {
    recent: FxHashMap<Ticker, RecentTrades>,
    symbol_to_ticker: FxHashMap<String, Ticker>,
    buffer: TradeBuffer,
    subscription: Subscription,
    proxy_cfg: Option<crate::proxy::Proxy>,
}

impl TradeAdapter {
    fn ingest(&mut self, mut frame: Value) -> Result<(), String> {
        let arg = &frame["arg"];
        if arg["channel"] != "trades" {
            return Err(format!("OKX unexpected trade channel: {arg}"));
        }
        let symbol = arg["instId"].as_str().ok_or("OKX missing trade symbol")?;
        let ticker = *self
            .symbol_to_ticker
            .get(symbol)
            .ok_or_else(|| format!("OKX unexpected trade symbol: {symbol}"))?;
        let &(info, qty_norm) = self
            .buffer
            .ticker_info(&ticker)
            .ok_or("OKX missing trade metadata")?;
        let trades: Vec<SonicTrade> = serde_json::from_value(frame["data"].take())
            .map_err(|e| format!("OKX malformed trade: {e}"))?;
        for t in trades {
            if t.time == 0
                || !t.price.is_finite()
                || !t.qty.is_finite()
                || t.price <= 0.0
                || t.qty <= 0.0
            {
                return Err("OKX invalid trade values".into());
            }
            if let Some(id) = t.id
                && !self.recent.entry(ticker).or_default().insert(id)
            {
                continue;
            }
            self.buffer.push(
                ticker,
                Trade {
                    id: t.id,
                    time: t.time.into(),
                    is_sell: matches!(t.side, Side::Sell),
                    price: Price::from_f64(t.price).round_to_min_tick(info.min_ticksize),
                    qty: qty_norm.normalize_qty(t.qty, t.price),
                },
            );
        }
        Ok(())
    }
}

impl WsAdapter for TradeAdapter {
    fn heartbeat_policy(&self) -> HeartbeatPolicy {
        OKX_HEARTBEAT
    }

    async fn connect(&mut self) -> Result<WsTransport, String> {
        connect_and_subscribe(
            &self.subscription.message,
            "public",
            self.proxy_cfg.as_ref(),
        )
        .await
    }

    fn is_ready(&self) -> bool {
        self.subscription.ready()
    }

    fn check_health(&self) -> Result<(), String> {
        self.subscription.check()
    }

    async fn on_connected(&mut self) -> Vec<Event> {
        self.subscription.reset();
        self.buffer.flush()
    }

    async fn on_text(&mut self, payload: &[u8]) -> Result<Vec<Event>, String> {
        for frame in self.subscription.decode(payload)? {
            self.ingest(frame)?;
        }
        Ok(Vec::new())
    }

    async fn on_disconnected(&mut self, _reason: &str) -> Vec<Event> {
        self.subscription.reset();
        self.buffer.flush()
    }

    async fn on_tick(&mut self) -> Vec<Event> {
        self.buffer.flush()
    }
}

pub fn connect_trade_stream(
    streams: Vec<TickerInfo>,
    market_type: MarketKind,
    proxy_cfg: Option<crate::proxy::Proxy>,
) -> impl Stream<Item = Event> {
    let stream_scope: Arc<[StreamKind]> = Arc::from(
        streams
            .iter()
            .map(|ticker_info| StreamKind::Trades {
                ticker_info: *ticker_info,
            })
            .collect::<Vec<_>>()
            .into_boxed_slice(),
    );

    WsSession::new(stream_scope).run(trade_adapter(&streams, market_type, proxy_cfg))
}

fn trade_adapter(
    streams: &[TickerInfo],
    market_type: MarketKind,
    proxy_cfg: Option<crate::proxy::Proxy>,
) -> TradeAdapter {
    let args = streams
        .iter()
        .map(|ticker_info| {
            let (symbol_str, _) = ticker_info.ticker.to_full_symbol_and_type();
            serde_json::json!({
                "channel": "trades",
                "instId": symbol_str,
            })
        })
        .collect::<Vec<_>>();

    let subscribe_message = serde_json::json!({
        "op": "subscribe",
        "args": args,
    });

    let size_in_quote_ccy = volume_size_unit() == SizeUnit::Quote;
    let ticker_info_map = streams
        .iter()
        .map(|ticker_info| {
            (
                ticker_info.ticker,
                (
                    *ticker_info,
                    QtyNormalization::with_raw_qty_unit(
                        size_in_quote_ccy,
                        *ticker_info,
                        raw_qty_unit_from_market_type(market_type),
                    ),
                ),
            )
        })
        .collect::<FxHashMap<Ticker, (TickerInfo, QtyNormalization)>>();

    let symbol_to_ticker = streams
        .iter()
        .map(|ticker_info| {
            let (symbol_str, _) = ticker_info.ticker.to_full_symbol_and_type();
            (symbol_str, ticker_info.ticker)
        })
        .collect::<FxHashMap<String, Ticker>>();

    TradeAdapter {
        recent: FxHashMap::default(),
        symbol_to_ticker,
        buffer: TradeBuffer::new(ticker_info_map),
        subscription: Subscription::new(subscribe_message),
        proxy_cfg,
    }
}

struct DepthAdapter {
    stream: StreamKind,
    ticker_info: TickerInfo,
    qty_norm: QtyNormalization,
    orderbook: LocalDepthCache,
    last_book: Option<Instant>,
    subscription: Subscription,
    proxy_cfg: Option<crate::proxy::Proxy>,
}

impl WsAdapter for DepthAdapter {
    fn heartbeat_policy(&self) -> HeartbeatPolicy {
        OKX_HEARTBEAT
    }

    async fn connect(&mut self) -> Result<WsTransport, String> {
        connect_and_subscribe(
            &self.subscription.message,
            "public",
            self.proxy_cfg.as_ref(),
        )
        .await
    }

    fn is_ready(&self) -> bool {
        self.subscription.ready() && self.last_book.is_some()
    }

    fn check_health(&self) -> Result<(), String> {
        self.subscription.check()?;
        let symbol = self.ticker_info.ticker;
        match self.last_book {
            None if self
                .subscription
                .confirmed
                .is_some_and(|at| at.elapsed() >= SNAPSHOT_TIMEOUT) =>
            {
                Err(format!("OKX {symbol} initial books snapshot timed out"))
            }
            Some(at) if at.elapsed() >= BOOK_TIMEOUT => {
                Err(format!("OKX {symbol} stale order book, resubscribing"))
            }
            _ => Ok(()),
        }
    }

    async fn on_connected(&mut self) -> Vec<Event> {
        self.subscription.reset();
        self.clear_book();
        Vec::new()
    }

    async fn on_text(&mut self, payload: &[u8]) -> Result<Vec<Event>, String> {
        self.subscription
            .decode(payload)?
            .into_iter()
            .map(|frame| self.apply_book(frame))
            .collect()
    }

    async fn on_disconnected(&mut self, _reason: &str) -> Vec<Event> {
        self.subscription.reset();
        self.clear_book();
        Vec::new()
    }
}

impl DepthAdapter {
    fn apply_book(&mut self, mut frame: Value) -> Result<Event, String> {
        let arg = &frame["arg"];
        let symbol = self.ticker_info.ticker;
        if arg["channel"] != "books" || arg["instId"].as_str() != Some(symbol.as_str()) {
            return Err(format!("OKX unexpected book channel or instrument: {arg}"));
        }
        let [book]: [Book; 1] = serde_json::from_value(frame["data"].take())
            .map_err(|e| format!("OKX {symbol} invalid book: {e}"))?;
        let snapshot = match frame["action"].as_str() {
            Some("snapshot") if book.prev == -1 => true,
            Some("update") => {
                let last = self.orderbook.last_update_id;
                if self.last_book.is_none() || u64::try_from(book.prev) != Ok(last) {
                    return Err(format!(
                        "OKX {symbol} book sequence gap: last={last} prev={} seq={}, resubscribing",
                        book.prev, book.seq
                    ));
                }
                // Repeated sequences are empty keepalives. A smaller sequence
                // can be a valid reset when the predecessor matches.
                if book.seq == last && (!book.bids.is_empty() || !book.asks.is_empty()) {
                    return Err(format!("OKX {symbol} conflicting repeated sequence {last}"));
                }
                false
            }
            _ => {
                return Err(format!(
                    "OKX {symbol} invalid book action or snapshot predecessor"
                ));
            }
        };
        if book.ts == 0
            || (snapshot && book.bids.is_empty() && book.asks.is_empty())
            || book.bids.iter().chain(&book.asks).any(|level| {
                !level.price.is_finite()
                    || level.price <= 0.0
                    || !level.qty.is_finite()
                    || level.qty < 0.0
                    || (snapshot && level.qty == 0.0)
            })
        {
            return Err(format!("OKX {symbol} invalid book values"));
        }
        let depth = DepthPayload {
            last_update_id: book.seq,
            time: book.ts.into(),
            bids: book.bids,
            asks: book.asks,
        };
        let update = if snapshot {
            log::info!(
                "OKX {symbol} initial depth: seq={} ts={} bids={} asks={}",
                book.seq,
                book.ts,
                depth.bids.len(),
                depth.asks.len()
            );
            DepthUpdate::Snapshot(depth)
        } else {
            DepthUpdate::Diff(depth)
        };
        self.orderbook.update_with_qty_norm(
            update,
            self.ticker_info.min_ticksize,
            Some(self.qty_norm),
        );
        self.last_book = Some(Instant::now());
        Ok(Event::DepthReceived(
            self.stream,
            book.ts.into(),
            self.orderbook.depth.clone(),
        ))
    }

    fn clear_book(&mut self) {
        self.orderbook = LocalDepthCache::default();
        self.last_book = None;
    }
}

pub fn connect_depth_stream(
    ticker_info: TickerInfo,
    depth_aggr: StreamTicksize,
    push_freq: PushFrequency,
    proxy_cfg: Option<crate::proxy::Proxy>,
) -> impl Stream<Item = Event> {
    let adapter = depth_adapter(ticker_info, depth_aggr, push_freq, proxy_cfg);
    let stream_scope = Arc::from(vec![adapter.stream].into_boxed_slice());
    WsSession::new(stream_scope).run(adapter)
}

fn depth_adapter(
    ticker_info: TickerInfo,
    depth_aggr: StreamTicksize,
    push_freq: PushFrequency,
    proxy_cfg: Option<crate::proxy::Proxy>,
) -> DepthAdapter {
    let stream = StreamKind::Depth {
        ticker_info,
        depth_aggr,
        push_freq,
    };

    let ticker = ticker_info.ticker;

    let (symbol_str, market_type) = ticker.to_full_symbol_and_type();

    let subscribe_message = serde_json::json!({
        "op": "subscribe",
        "args": [
            { "channel": "books",  "instId": symbol_str },
        ],
    });

    let size_in_quote_ccy = volume_size_unit() == SizeUnit::Quote;
    let qty_norm = QtyNormalization::with_raw_qty_unit(
        size_in_quote_ccy,
        ticker_info,
        raw_qty_unit_from_market_type(market_type),
    );

    DepthAdapter {
        stream,
        ticker_info,
        qty_norm,
        orderbook: LocalDepthCache::default(),
        last_book: None,
        subscription: Subscription::new(subscribe_message),
        proxy_cfg,
    }
}

struct KlineAdapter {
    subscription: Subscription,
    proxy_cfg: Option<crate::proxy::Proxy>,
    lookup: Arc<HashMap<(String, String), (TickerInfo, Timeframe)>>,
    size_in_quote_ccy: bool,
    market_type: MarketKind,
}

impl WsAdapter for KlineAdapter {
    fn heartbeat_policy(&self) -> HeartbeatPolicy {
        OKX_HEARTBEAT
    }

    async fn connect(&mut self) -> Result<WsTransport, String> {
        connect_and_subscribe(
            &self.subscription.message,
            "business",
            self.proxy_cfg.as_ref(),
        )
        .await
    }

    fn is_ready(&self) -> bool {
        self.subscription.ready()
    }

    fn check_health(&self) -> Result<(), String> {
        self.subscription.check()
    }

    async fn on_connected(&mut self) -> Vec<Event> {
        self.subscription.reset();
        Vec::new()
    }

    async fn on_text(&mut self, payload: &[u8]) -> Result<Vec<Event>, String> {
        let mut events = Vec::new();
        for v in self.subscription.decode(payload)? {
            let channel = v["arg"]["channel"].as_str().unwrap_or("");
            let inst = v["arg"]["instId"].as_str().unwrap_or("");
            let &(ticker_info, timeframe) = self
                .lookup
                .get(&(channel.to_string(), inst.to_string()))
                .ok_or_else(|| {
                    format!("OKX unexpected candle channel or symbol: {channel} {inst}")
                })?;
            let qty_norm = QtyNormalization::with_raw_qty_unit(
                self.size_in_quote_ccy,
                ticker_info,
                raw_qty_unit_from_market_type(self.market_type),
            );

            let rows = v["data"]
                .as_array()
                .filter(|rows| !rows.is_empty())
                .ok_or_else(|| format!("OKX missing candle data: {channel} {inst}"))?;
            for row in rows {
                let kline = super::fetch::parse_candle(row, ticker_info, qty_norm)
                    .ok_or_else(|| format!("OKX invalid candle: {channel} {inst}"))?;
                events.push(Event::KlineReceived(
                    StreamKind::Kline {
                        ticker_info,
                        timeframe,
                    },
                    kline,
                ));
            }
        }

        Ok(events)
    }

    async fn on_disconnected(&mut self, _reason: &str) -> Vec<Event> {
        self.subscription.reset();
        Vec::new()
    }
}

pub fn connect_kline_stream(
    streams: Vec<(TickerInfo, Timeframe)>,
    market_type: MarketKind,
    proxy_cfg: Option<crate::proxy::Proxy>,
) -> impl Stream<Item = Event> {
    let stream_scope: Arc<[StreamKind]> = Arc::from(
        streams
            .iter()
            .map(|(ticker_info, timeframe)| StreamKind::Kline {
                ticker_info: *ticker_info,
                timeframe: *timeframe,
            })
            .collect::<Vec<_>>()
            .into_boxed_slice(),
    );

    let mut args = Vec::with_capacity(streams.len());
    let mut lookup = HashMap::new();
    for (ticker_info, timeframe) in &streams {
        let ticker = ticker_info.ticker;

        if let Some(bar) = timeframe_to_okx_bar(*timeframe) {
            let (symbol, _mt) = ticker.to_full_symbol_and_type();
            let channel = format!("candle{bar}");
            args.push(serde_json::json!({
                "channel": channel,
                "instId": symbol,
            }));
            lookup.insert((channel, symbol), (*ticker_info, *timeframe));
        }
    }

    let subscribe_message = serde_json::json!({
        "op": "subscribe",
        "args": args,
    });

    let lookup = Arc::new(lookup);
    let size_in_quote_ccy = volume_size_unit() == SizeUnit::Quote;

    let adapter = KlineAdapter {
        subscription: Subscription::new(subscribe_message),
        proxy_cfg,
        lookup,
        size_in_quote_ccy,
        market_type,
    };

    WsSession::new(stream_scope).run(adapter)
}

#[cfg(test)]
mod tests;
