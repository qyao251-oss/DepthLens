//! Isolated chart verification window. No saved layout, credentials or disk feed cache.
use super::{Chart, kline::KlineChart};
use crate::{
    style,
    widget::chart::heatmap::{self, HeatmapShader},
};
use data::{
    UserTimezone,
    chart::{Basis, KlineChartKind, ViewConfig, indicator::HeatmapIndicator},
};
use exchange::{
    Event, Kline, PushFrequency, Ticker, TickerInfo, Timeframe, Trade, UnixMs, Volume,
    adapter::{
        AdapterHandles, Exchange, OkxSample, StreamConfig, StreamKind, Venue, okx_endpoints,
    },
    depth::Depth,
    unit::{Price, PriceStep, Qty, qty::set_preferred_currency},
};
use iced::{
    Element, Length, Subscription, Task, Theme,
    futures::{SinkExt, StreamExt, stream::select_all},
    widget::{center, column, container, row, rule, text},
};
use std::{
    borrow::Cow,
    time::{Duration, Instant},
};

#[derive(Clone, Debug)]
enum Message {
    Frame,
    Heat(heatmap::Message),
    Foot(super::Message),
    Instrument(TickerInfo),
    Fault(String),
    Feed(Event),
}

struct Panels {
    heat: HeatmapShader,
    foot: KlineChart,
    books: u64,
    trades: u64,
    bars: u64,
    sample: OkxSample,
}
impl Panels {
    fn new(info: TickerInfo, fixture: bool) -> Self {
        let mut step = PriceStep::from(info.min_ticksize);
        if !fixture {
            step.units *= 10;
        }
        let mut heat = HeatmapShader::new(
            Basis::Time(Timeframe::MS500),
            step,
            info,
            vec![],
            vec![HeatmapIndicator::Volume],
            None,
        );
        heat.update_theme(&theme());
        let mut foot = KlineChart::new(
            ViewConfig::default(),
            Basis::Time(Timeframe::M1),
            step,
            &[],
            vec![],
            &[],
            info,
            &KlineChartKind::Footprint {
                clusters: data::chart::kline::ClusterKind::Table,
                scaling: Default::default(),
                studies: vec![],
            },
            None,
        );
        foot.mut_state().cell_width = 112.;
        Self {
            heat,
            foot,
            books: 0,
            trades: 0,
            bars: 0,
            sample: OkxSample::default(),
        }
    }
    fn depth(&mut self, ts: UnixMs, book: &Depth) {
        self.heat.insert_depth(book, ts);
        self.books += 1;
        self.sample.observe_book(ts.as_u64());
    }
    fn trades(&mut self, ts: UnixMs, trades: &[Trade]) {
        self.heat.insert_trades(trades, ts);
        self.foot.insert_trades(trades);
        self.foot.invalidate(None);
        self.trades += trades.len() as u64;
        if let Some(time) = trades.iter().map(|t| t.time).max() {
            self.sample.observe_trade(time.as_u64());
        }
    }
    fn candle(&mut self, bar: Kline) {
        self.foot.update_latest_kline(&bar, UnixMs::now());
        self.foot.invalidate(None);
        self.bars += 1;
        self.sample.observe_candle(bar.time.as_u64());
    }
    fn synchronized(&self) -> bool {
        self.sample.aligned(UnixMs::now().as_u64()).is_some()
    }
}

fn theme() -> Theme {
    data::config::theme::Theme::default().into()
}

struct Check {
    fixture_time: Option<Instant>,
    panels: Option<Box<Panels>>,
    reason: String,
    ready: [bool; 3],
    was_synced: bool,
    symbol: String,
}

impl Check {
    fn new(fixture: bool) -> (Self, Task<Message>) {
        let mut s = Self {
            fixture_time: None,
            panels: None,
            reason: "正在加载欧易美国站现货列表".into(),
            ready: [false; 3],
            was_synced: false,
            symbol: String::new(),
        };
        if fixture {
            s.panels = Some(Box::new(fixture_panels()));
            s.fixture_time = Some(Instant::now());
            return (s, Task::none());
        }
        match okx_endpoints().diagnostic_symbol() {
            Ok(symbol) => s.symbol = symbol,
            Err(_) => {
                s.reason = "请输入美国站现货交易对，例如 BTC-USDT。".into();
                return (s, Task::none());
            }
        }
        let feed = public_feed(s.symbol.clone());
        (s, Task::run(feed, std::convert::identity))
    }

    fn update(&mut self, msg: Message) {
        match msg {
            Message::Instrument(info) => {
                self.panels = Some(Box::new(Panels::new(info, false)));
                self.reason = "正在等待盘口、成交和 1 分钟 K 线".into();
            }
            Message::Fault(error) => {
                log::warn!("Chart check | {error}");
                self.reason = error;
                self.panels = None;
                self.ready = [false; 3];
                self.was_synced = false;
            }
            _ => {
                let Some(p) = self.panels.as_mut() else {
                    return;
                };
                match msg {
                    Message::Frame => {
                        p.heat
                            .invalidate(Some(self.fixture_time.unwrap_or_else(Instant::now)));
                        let synced = self.fixture_time.is_none()
                            && self.ready.iter().all(|x| *x)
                            && p.synchronized();
                        if self.was_synced != synced {
                            log::info!(
                                "Chart check | synchronized={synced} books={} trades={} candle_updates={}",
                                p.books,
                                p.trades,
                                p.bars
                            );
                            self.was_synced = synced;
                        }
                    }
                    Message::Heat(msg) => p.heat.update(msg),
                    Message::Foot(msg) => super::update(&mut p.foot, &msg),
                    Message::Feed(Event::Connected(streams)) => {
                        for stream in streams.iter() {
                            self.ready[slot(stream)] = true;
                        }
                        if self.ready.iter().all(|x| *x) {
                            self.reason = "等待最新盘口与成交时间同步".into();
                        }
                    }
                    Message::Feed(Event::Disconnected(streams, reason)) => {
                        for stream in streams.iter() {
                            self.ready[slot(stream)] = false;
                        }
                        log::warn!("Chart check disconnected | {reason}");
                        self.reason = "连接已断开，正在重试。详情见运行日志。".into();
                        self.was_synced = false;
                        **p = Panels::new(p.heat.ticker_info, false);
                    }
                    Message::Feed(Event::DepthReceived(_, ts, book))
                        if !book.bids.is_empty() && !book.asks.is_empty() =>
                    {
                        p.depth(ts, &book)
                    }
                    Message::Feed(Event::DepthReceived(..)) => {
                        p.sample = OkxSample::default();
                        self.was_synced = false;
                    }
                    Message::Feed(Event::TradesReceived(_, ts, rows)) => p.trades(ts, &rows),
                    Message::Feed(Event::KlineReceived(_, bar)) => p.candle(bar),
                    _ => {}
                }
            }
        }
    }
    fn view(&self) -> Element<'_, Message> {
        let Some(p) = &self.panels else {
            return center(
                column![
                    text(format!(
                        "OKX US   /   {}   /   公开现货行情验证",
                        self.symbol
                    ))
                    .size(20),
                    text(&self.reason).size(15)
                ]
                .spacing(12),
            )
            .padding(35)
            .into();
        };
        let (label, color) = if self.fixture_time.is_some() {
            (
                "离线测试   /   模拟数据   /   TEST-USD",
                iced::Color::from_rgb8(255, 190, 90),
            )
        } else if self.was_synced {
            ("行情已同步", iced::Color::from_rgb8(72, 214, 167))
        } else {
            (self.reason.as_str(), iced::Color::from_rgb8(250, 178, 93))
        };
        let label = if self.fixture_time.is_some() {
            Cow::Borrowed(label)
        } else {
            Cow::Owned(format!("OKX US   /   {}   /   {label}", self.symbol))
        };
        let left = column![
            text("盘口热力图   /   500 ms   +   成交气泡").size(15),
            p.heat.view(UserTimezone::Utc).map(Message::Heat)
        ]
        .spacing(10)
        .width(Length::FillPortion(14));
        let right = column![
            text("足迹图   /   1 分钟   /   主动卖出 × 主动买入").size(15),
            super::view(&p.foot, &[], UserTimezone::Utc).map(Message::Foot)
        ]
        .spacing(10)
        .width(Length::FillPortion(11));
        container(
            column![
                row![
                    text(label).size(16).color(color),
                    iced::widget::space::horizontal(),
                    text(format!(
                        "{} 帧盘口   /   {} 笔成交   /   {} 次 K 线更新   /   UTC",
                        p.books, p.trades, p.bars
                    ))
                    .size(14)
                ]
                .spacing(10),
                rule::horizontal(1),
                row![left, rule::vertical(1), right]
                    .spacing(14)
                    .height(Length::Fill)
            ]
            .spacing(14),
        )
        .padding(16)
        .into()
    }
}

fn slot(kind: &StreamKind) -> usize {
    match kind {
        StreamKind::Depth { .. } => 0,
        StreamKind::Trades { .. } => 1,
        StreamKind::Kline { .. } => 2,
    }
}

fn public_feed(symbol: String) -> impl iced::futures::Stream<Item = Message> {
    iced::stream::channel(64, async move |mut tx| {
        if okx_endpoints().region != "US" {
            let _ = tx
                .send(Message::Fault(
                    "Start this check with Charts-US.cmd.".into(),
                ))
                .await;
            return;
        }
        let handles = match AdapterHandles::okx_public() {
            Ok((handles, _)) => handles,
            Err(e) => {
                log::error!("OKX US network configuration | {e}");
                let _ = tx
                    .send(Message::Fault(
                        "OKX 网络配置无效，请运行 Check-OKX-US.cmd 查看原因。".into(),
                    ))
                    .await;
                return;
            }
        };
        let venue = Exchange::OkexSpot;
        let ticker = Ticker::new(&symbol, venue);
        let info = loop {
            let result = tokio::time::timeout(
                Duration::from_secs(17),
                handles.fetch_ticker_metadata(Venue::Okex, &[ticker.market_type()]),
            )
            .await;
            let why = match result {
                Ok(Ok(map)) => match map.get(&ticker).copied().flatten() {
                    Some(info) => break info,
                    None => {
                        let _ = tx
                            .send(Message::Fault(format!(
                                "当前可用的美国站现货列表中没有 {symbol}，请重新选择交易对。"
                            )))
                            .await;
                        return;
                    }
                },
                Ok(Err(e)) => {
                    log::warn!("OKX US metadata | {e}");
                    "未能加载美国站现货列表，请运行 Check-OKX-US.cmd 查看网络诊断"
                }
                Err(_) => "美国站现货列表请求超时",
            };
            if tx
                .send(Message::Fault(format!("{why}。15 秒后自动重试。")))
                .await
                .is_err()
            {
                return;
            }
            tokio::time::sleep(Duration::from_secs(15)).await;
        };
        if tx.send(Message::Instrument(info)).await.is_err() {
            return;
        }
        let freq = PushFrequency::ServerDefault;
        let mut stream = select_all([
            handles.depth_stream(&StreamConfig::new(info, venue, None, freq)),
            handles.trade_stream(&StreamConfig::new(vec![info], venue, None, freq)),
            handles.kline_stream(&StreamConfig::new(
                vec![(info, Timeframe::M1)],
                venue,
                None,
                freq,
            )),
        ]);
        while let Some(event) = stream.next().await {
            if tx.send(Message::Feed(event)).await.is_err() {
                return;
            }
        }
        let _ = tx
            .send(Message::Fault("Stream ended. Restart this check.".into()))
            .await;
    })
}

// Deterministic renderer input, unreachable from the live stream and normal dashboard.
fn fixture_panels() -> Panels {
    let info = TickerInfo::new(Ticker::new("TEST-USD", Exchange::OkexSpot), 0.1, 0.01, None);
    let mut p = Panels::new(info, true);
    let start = 1_767_225_600_000_u64;
    let mut rows = Vec::new();
    for i in 0..480_u64 {
        let time = UnixMs::new(start + i * 500);
        let x = i as f64;
        let mid = 1000 + (5.0 * (x / 28.).sin() + 2.0 * (x / 8.).cos() + x / 70.).round() as i64;
        let mut book = Depth::default();
        for side in [-1, 1] {
            for level in 1..=80 {
                let tick = mid + side * level;
                let band = (tick.unsigned_abs() * 37 + i / 27) % 31;
                let qty = if band == 0 {
                    44.
                } else if band < 4 {
                    18.
                } else {
                    1. + ((tick.unsigned_abs() * 19 + i / 8) % 8) as f64
                };
                let levels = if side < 0 {
                    &mut book.bids
                } else {
                    &mut book.asks
                };
                levels.insert(Price::from_f64(tick as f64 / 10.), Qty::from_f64(qty));
            }
        }
        p.depth(time, &book);
        if i % 3 != 0 {
            let sell = (i * 19) % 13 < 6;
            rows.push(Trade {
                id: Some(i + 1),
                time,
                is_sell: sell,
                price: Price::from_f64((mid + if sell { -1 } else { 1 }) as f64 / 10.),
                qty: Qty::from_f64(if i % 29 == 0 {
                    18.
                } else {
                    1. + (i * 7 % 5) as f64
                }),
            });
        }
        if i % 120 == 119 {
            let prices = rows.iter().map(|t| t.price);
            let bar = Kline::new(
                time.floor_to(Timeframe::M1).as_u64(),
                rows.first().unwrap().price.to_f64(),
                prices.clone().max().unwrap().to_f64(),
                prices.min().unwrap().to_f64(),
                rows.last().unwrap().price.to_f64(),
                Volume::TotalOnly(Qty::from_f64(rows.iter().map(|t| t.qty.to_f64()).sum())),
                info.min_ticksize,
            );
            p.candle(bar);
            p.trades(time, &rows);
            rows.clear();
        }
    }
    log::info!(
        "Chart check | synthetic fixture books={} trades={} candles={}",
        p.books,
        p.trades,
        p.bars
    );
    p
}

pub fn run(fixture: bool) -> iced::Result {
    set_preferred_currency(exchange::SizeUnit::Base);
    iced::application(move || Check::new(fixture), Check::update, Check::view)
        .settings(iced::Settings {
            antialiasing: true,
            fonts: vec![
                Cow::Borrowed(style::AZERET_MONO_BYTES),
                Cow::Borrowed(style::ICONS_BYTES),
            ],
            ..Default::default()
        })
        .title(if fixture {
            "DepthLens | Offline chart fixture"
        } else {
            "DepthLens | OKX US chart check"
        })
        .window_size(iced::Size::new(1420., 790.))
        .theme(|_: &Check| theme())
        .subscription(|s| {
            if s.panels.is_some() {
                iced::time::every(Duration::from_millis(33)).map(|_| Message::Frame)
            } else {
                Subscription::none()
            }
        })
        .run()
}
