//! Static read-only BTC context. Never feed recordings to live streams or indicators.
use data::{layout::pane::ContentKind, stream::PersistStreamKind};
use exchange::{Ticker, Timeframe, adapter::Exchange};
use iced::{
    Alignment, Color, Element, Length,
    widget::{column, container, svg, text},
};
use std::sync::LazyLock;

macro_rules! chart {
    ($name:literal) => {{
        static IMAGE: LazyLock<svg::Handle> = LazyLock::new(|| {
            svg::Handle::from_memory(
                include_bytes!(concat!("../../../assets/recorded/", $name, ".svg")).as_slice(),
            )
        });
        IMAGE.clone()
    }};
}

fn snapshot(
    kind: ContentKind,
    streams: &[PersistStreamKind],
) -> Option<(svg::Handle, &'static str, &'static str)> {
    let btc = Ticker::new("BTC-USDT", Exchange::OkexSpot);
    if streams.is_empty() || streams.iter().any(|s| s.ticker() != btc) {
        return None;
    }
    let has = |tf| {
        streams
            .iter()
            .any(|s| matches!(s,PersistStreamKind::Kline{timeframe,..} if *timeframe==tf))
    };
    match kind {
        ContentKind::HeatmapChart | ContentKind::ShaderHeatmap | ContentKind::Ladder => Some((
            chart!("depth"),
            "16:39:09  ·  400 档累计深度",
            "买一 46,899.9   /   卖一 46,900.0   ·   绿买红卖，横向每 0.5 USDT 一格",
        )),
        ContentKind::CandlestickChart if has(Timeframe::M15) => Some((
            chart!("15m"),
            "截至 16:30  ·  15 分钟 K 线",
            "90 根已收盘   ·   低 46,397.8   高 49,657.1   收 46,916.5",
        )),
        ContentKind::FootprintChart | ContentKind::CandlestickChart if has(Timeframe::M1) => {
            Some((
                chart!("1m"),
                "截至 16:39  ·  1 分钟 K 线",
                "90 根已收盘   ·   低 46,684.4   高 47,056.3   收 46,900.0",
            ))
        }
        ContentKind::TimeAndSales => Some((
            chart!("tape"),
            "16:37:54 – 16:39:08  ·  100 笔成交",
            "按成交顺序排列   ·   绿为主动买，红为主动卖   ·   最大 0.20348 BTC",
        )),
        _ => None,
    }
}

pub(super) fn view<M: 'static>(
    kind: ContentKind,
    streams: &[PersistStreamKind],
) -> Option<Element<'static, M>> {
    let (image, title, legend) = snapshot(kind, streams)?;
    Some(
        container(
            column![
                text("历史快照 · 非实时   |   OKX BTC-USDT")
                    .color(Color::from_rgb8(255, 192, 93))
                    .size(16),
                text(format!("2027-01-02  {title}   UTC+8")).size(13),
                svg(image).width(Length::Fill).height(Length::Fill),
                text(legend).size(12),
                text("实时标的未就绪，请查看顶部「数据状态」").size(12)
            ]
            .spacing(5)
            .align_x(Alignment::Center),
        )
        .padding(10)
        .width(Length::Fill)
        .height(Length::Fill)
        .into(),
    )
}

#[test]
fn snapshots_never_cross_market_or_timeframe() {
    for (venue, name, tf, eligible) in [
        (Exchange::OkexSpot, "BTC-USDT", Timeframe::M15, true),
        (Exchange::OkexSpot, "BTC-USDT", Timeframe::H1, false),
        (Exchange::OkexSpot, "ETH-USDT", Timeframe::M15, false),
        (Exchange::BinanceSpot, "BTCUSDT", Timeframe::M15, false),
    ] {
        let streams = [PersistStreamKind::Kline {
            ticker: Ticker::new(name, venue),
            timeframe: tf,
        }];
        assert_eq!(
            snapshot(ContentKind::CandlestickChart, &streams).is_some(),
            eligible
        );
    }
}
