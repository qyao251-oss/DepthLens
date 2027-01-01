use crate::adapter::OpenInterestHistory;
use crate::{
    Event, PushFrequency, TickerInfo, Timeframe, UnixMs,
    adapter::limiter::FixedWindowRateLimiterConfig,
    adapter::{Exchange, KlinePage, MarketKind, StreamTicksize},
    unit::qty::RawQtyUnit,
};

use super::{AdapterError, HttpHub, RequestPort};
use std::time::Duration;

mod network;
pub(in crate::adapter) use network::OkxTransport;
mod quality;
pub use quality::OkxSample;
pub mod fetch;
pub mod stream;

/// A single fixed endpoint pair for public REST and both WebSocket channels.
/// The launchers never retry against a different region on a failed request.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct OkxEndpoints {
    pub rest: &'static str,
    pub ws: &'static str,
    pub region: &'static str,
    pub sample: &'static str,
}

fn endpoints_for(us: bool) -> OkxEndpoints {
    if us {
        OkxEndpoints {
            rest: "https://us.okx.com/api/v5",
            ws: "wsus.okx.com",
            region: "US",
            sample: "ETH-USDT",
        }
    } else {
        OkxEndpoints {
            rest: "https://openapi.okx.com/api/v5",
            ws: "ws.okx.com",
            region: "Global",
            sample: "ETH-USDT-SWAP",
        }
    }
}

pub fn okx_endpoints() -> OkxEndpoints {
    static ENDPOINTS: std::sync::OnceLock<OkxEndpoints> = std::sync::OnceLock::new();
    *ENDPOINTS
        .get_or_init(|| endpoints_for(std::env::var("DEPTHLENS_OKX_US").as_deref() == Ok("1")))
}

impl OkxEndpoints {
    /// The isolated chart check and command-line diagnostic share one selection.
    /// Never use unchecked input to construct a fixed-size ticker or a request URL.
    pub fn diagnostic_symbol(self) -> Result<String, &'static str> {
        if self.region == "US"
            && let Some(input) = std::env::var_os("DEPTHLENS_OKX_SPOT")
        {
            return us_spot_symbol(input.to_str().ok_or("Invalid US spot pair")?);
        }
        Ok(self.sample.to_owned())
    }
}

fn us_spot_symbol(input: &str) -> Result<String, &'static str> {
    let symbol = input.trim().to_ascii_uppercase();
    if symbol.len() <= crate::Ticker::MAX_LEN as usize
        && let Some((base, quote)) = symbol.split_once('-')
        && !base.is_empty()
        && base.bytes().all(|c| c.is_ascii_alphanumeric())
        && matches!(quote, "USDT" | "USDC" | "USD")
    {
        return Ok(symbol);
    }
    Err("Expected a US spot pair such as BTC-USDT, ETH-USDT or SOL-USDT")
}

#[test]
fn spot_selection_normalizes_symbols_without_accepting_paths_or_derivatives() {
    for s in ["eth-usdt", " ETH-USDT ", "Eth-Usdt"] {
        assert_eq!(us_spot_symbol(s), Ok("ETH-USDT".into()));
    }
    for s in ["BTC-USD", "SOL-USDC", "1INCH-USDT"] {
        assert_eq!(us_spot_symbol(s).unwrap(), s);
    }
    for s in [
        "",
        "-USD",
        "ABC",
        "BTC-USDT-SWAP",
        "../BTC-USD",
        "ETH-USDT&x=1",
        "1234567890123456789012345-USDT",
        "BTC|USD",
        "BTC-EUR",
    ] {
        assert!(us_spot_symbol(s).is_err());
    }
}

#[test]
fn okx_region_selects_a_consistent_pair() {
    let us = endpoints_for(true);
    assert_eq!(us.rest, "https://us.okx.com/api/v5");
    assert_eq!(us.ws, "wsus.okx.com");
    assert!(!us.sample.ends_with("-SWAP"));
    assert_eq!(endpoints_for(false).ws, "ws.okx.com");
    assert_eq!(endpoints_for(false).rest, "https://openapi.okx.com/api/v5");
}

const LIMIT: usize = 20;
const REFILL_RATE: Duration = Duration::from_secs(2);
const LIMITER_BUFFER_PCT: f32 = 0.05;

fn exchange_from_market_type(market_type: MarketKind) -> Exchange {
    match market_type {
        MarketKind::Spot => Exchange::OkexSpot,
        MarketKind::LinearPerps => Exchange::OkexLinear,
        MarketKind::InversePerps => Exchange::OkexInverse,
    }
}

fn raw_qty_unit_from_market_type(market: MarketKind) -> RawQtyUnit {
    match market {
        MarketKind::Spot => RawQtyUnit::Base,
        MarketKind::LinearPerps | MarketKind::InversePerps => RawQtyUnit::Contracts,
    }
}

fn timeframe_to_okx_bar(tf: Timeframe) -> Option<&'static str> {
    Some(match tf {
        Timeframe::M1 => "1m",
        Timeframe::M3 => "3m",
        Timeframe::M5 => "5m",
        Timeframe::M15 => "15m",
        Timeframe::M30 => "30m",
        Timeframe::H1 => "1H",
        Timeframe::H2 => "2H",
        Timeframe::H4 => "4H",
        Timeframe::H12 => "12Hutc",
        Timeframe::D1 => "1Dutc",
        _ => return None,
    })
}

#[derive(Debug, Clone, Copy)]
pub struct OkexConfig {
    pub limit: usize,
    pub refill_rate: Duration,
    pub limiter_buffer_pct: f32,
}

impl Default for OkexConfig {
    fn default() -> Self {
        Self {
            limit: LIMIT,
            refill_rate: REFILL_RATE,
            limiter_buffer_pct: LIMITER_BUFFER_PCT,
        }
    }
}

impl OkexConfig {
    fn limiter_config(self) -> FixedWindowRateLimiterConfig {
        FixedWindowRateLimiterConfig::new(
            self.limit,
            self.refill_rate,
            self.limiter_buffer_pct,
            reqwest::StatusCode::TOO_MANY_REQUESTS,
        )
    }
}

pub type OkexLimiter = crate::adapter::limiter::FixedWindowRateLimiter;

type OkexCommand = super::FetchCommand<Vec<MarketKind>>;

#[derive(Clone)]
pub struct OkexHandle {
    request_port: RequestPort<OkexCommand>,
    transport: OkxTransport,
}

impl OkexHandle {
    pub(in crate::adapter) fn new(
        client: reqwest::Client,
        transport: OkxTransport,
    ) -> Result<Self, AdapterError> {
        let worker = Worker::new(client)?;
        let request_port = super::spawn_fetch_worker(worker);

        Ok(Self {
            request_port,
            transport,
        })
    }

    pub(in crate::adapter) async fn check_transport(&self) -> Result<(), AdapterError> {
        self.transport.check_tls().await
    }

    pub async fn fetch_ticker_metadata(
        &self,
        market_scope: Vec<MarketKind>,
    ) -> Result<super::TickerMetadata, AdapterError> {
        self.request_port
            .request(move |reply| OkexCommand::TickerMetadata {
                market_scope,
                reply,
            })
            .await
    }

    pub async fn fetch_ticker_stats(
        &self,
        market_scope: Vec<MarketKind>,
    ) -> Result<super::TickerStatsMap, AdapterError> {
        self.request_port
            .request(move |reply| OkexCommand::TickerStats {
                market_scope,
                reply,
            })
            .await
    }

    pub async fn fetch_klines_page(
        &self,
        ticker: TickerInfo,
        timeframe: Timeframe,
        from: UnixMs,
        to: UnixMs,
    ) -> Result<KlinePage, AdapterError> {
        self.request_port
            .request(move |reply| OkexCommand::Klines {
                ticker,
                timeframe,
                from,
                to,
                reply,
            })
            .await
    }

    pub async fn fetch_open_interest(
        &self,
        ticker: TickerInfo,
        timeframe: Timeframe,
        range: Option<(UnixMs, UnixMs)>,
    ) -> Result<OpenInterestHistory, AdapterError> {
        self.request_port
            .request(move |reply| OkexCommand::OpenInterest {
                ticker,
                timeframe,
                range,
                reply,
            })
            .await
    }

    pub fn connect_depth_stream(
        self,
        ticker_info: TickerInfo,
        depth_aggr: StreamTicksize,
        push_freq: PushFrequency,
    ) -> impl futures::Stream<Item = Event> {
        stream::connect_depth_stream(ticker_info, depth_aggr, push_freq, self.transport)
    }

    pub fn connect_trade_stream(
        self,
        streams: Vec<TickerInfo>,
        market_type: MarketKind,
    ) -> impl futures::Stream<Item = Event> {
        stream::connect_trade_stream(streams, market_type, self.transport)
    }

    pub fn connect_kline_stream(
        self,
        streams: Vec<(TickerInfo, Timeframe)>,
        market_type: MarketKind,
    ) -> impl futures::Stream<Item = Event> {
        stream::connect_kline_stream(streams, market_type, self.transport)
    }
}

struct Worker {
    hub: HttpHub<OkexLimiter>,
}

impl Worker {
    fn new(client: reqwest::Client) -> Result<Self, AdapterError> {
        let config = OkexConfig::default();

        let limiter = OkexLimiter::new(config.limiter_config());
        let hub = HttpHub::with_client(client, limiter);

        Ok(Self { hub })
    }
}

impl super::FetchCommandHandler<Vec<MarketKind>> for Worker {
    fn venue(&self) -> crate::adapter::Venue {
        crate::adapter::Venue::Okex
    }

    fn fetch_ticker_metadata(
        &mut self,
        market_scope: Vec<MarketKind>,
    ) -> futures::future::BoxFuture<'_, Result<super::TickerMetadata, AdapterError>> {
        Box::pin(async move { fetch::fetch_ticker_metadata(&mut self.hub, &market_scope).await })
    }

    fn fetch_ticker_stats(
        &mut self,
        market_scope: Vec<MarketKind>,
    ) -> futures::future::BoxFuture<'_, Result<super::TickerStatsMap, AdapterError>> {
        Box::pin(async move { fetch::fetch_ticker_stats(&mut self.hub, &market_scope).await })
    }

    fn fetch_klines(
        &mut self,
        ticker_info: TickerInfo,
        timeframe: Timeframe,
        from: UnixMs,
        to: UnixMs,
    ) -> futures::future::BoxFuture<'_, Result<KlinePage, AdapterError>> {
        Box::pin(async move {
            fetch::fetch_klines(&mut self.hub, ticker_info, timeframe, from, to).await
        })
    }

    fn fetch_open_interest(
        &mut self,
        ticker_info: TickerInfo,
        timeframe: Timeframe,
        range: Option<(UnixMs, UnixMs)>,
    ) -> futures::future::BoxFuture<'_, Result<OpenInterestHistory, AdapterError>> {
        Box::pin(async move {
            fetch::fetch_historical_oi(&mut self.hub, ticker_info, range, timeframe).await
        })
    }
}
