//! First-run workspace using the original Flowdepth panels and live public streams.
//! Saved layouts are loaded unchanged; this is only used when a default is needed.
use data::{
    Dashboard, Pane,
    chart::{
        Autoscale, Basis, KlineChartKind, ViewConfig,
        heatmap::{HeatmapStudy, ProfileKind},
        indicator::{HeatmapIndicator, KlineIndicator},
        kline::{ClusterKind, ClusterScaling},
    },
    layout::pane::{Axis, LinkGroup, Settings},
    stream::{PersistDepth, PersistStreamKind},
};
use exchange::{PushFrequency, TickMultiplier, Ticker, Timeframe, adapter::Exchange};

fn split(axis: Axis, ratio: f32, a: Pane, b: Pane) -> Pane {
    Pane::Split {
        axis,
        ratio,
        a: Box::new(a),
        b: Box::new(b),
    }
}

fn kline(ticker: Ticker, footprint: bool) -> Pane {
    let timeframe = if footprint {
        Timeframe::M1
    } else {
        Timeframe::M15
    };
    let mut streams = vec![PersistStreamKind::Kline { ticker, timeframe }];
    if footprint {
        streams.push(PersistStreamKind::Trades { ticker });
    }
    Pane::KlineChart {
        layout: ViewConfig {
            splits: vec![0.8],
            autoscale: Some(Autoscale::FitToVisible),
        },
        kind: if footprint {
            KlineChartKind::Footprint {
                clusters: ClusterKind::default(),
                scaling: ClusterScaling::default(),
                studies: vec![],
            }
        } else {
            KlineChartKind::Candles
        },
        drawings: vec![],
        stream_type: streams,
        settings: Settings {
            selected_basis: Some(Basis::Time(timeframe)),
            tick_multiply: footprint.then_some(TickMultiplier(50)),
            ..Settings::default()
        },
        indicators: vec![KlineIndicator::Volume],
        link_group: Some(LinkGroup::A),
    }
}

pub(crate) fn default_workspace() -> Dashboard {
    // Only the instrument identifier is persisted. Tick/lot sizes are resolved from
    // actual exchange metadata before streams start; no synthetic prices are used.
    let ticker = Ticker::new("BTC-USDT", Exchange::OkexSpot);
    workspace(ticker, false)
}

pub(crate) fn order_flow(ticker: Ticker) -> Dashboard {
    workspace(ticker, true)
}

fn workspace(ticker: Ticker, ladder: bool) -> Dashboard {
    let tick = Some(TickMultiplier(10));
    let heatmap = Pane::ShaderHeatmap {
        studies: vec![HeatmapStudy::VolumeProfile(ProfileKind::default())],
        stream_type: vec![
            PersistStreamKind::Depth(PersistDepth {
                ticker,
                depth_aggr: ticker.exchange.stream_ticksize(tick, TickMultiplier(50)),
                push_freq: PushFrequency::ServerDefault,
            }),
            PersistStreamKind::Trades { ticker },
        ],
        settings: Settings {
            selected_basis: Some(Basis::Time(Timeframe::MS500)),
            tick_multiply: tick,
            ..Settings::default()
        },
        indicators: vec![HeatmapIndicator::Volume],
        link_group: Some(LinkGroup::A),
    };
    let tape = Pane::TimeAndSales {
        stream_type: vec![PersistStreamKind::Trades { ticker }],
        settings: Settings::default(),
        link_group: Some(LinkGroup::A),
    };
    if ladder {
        let dom = Pane::Ladder {
            stream_type: vec![
                PersistStreamKind::Depth(PersistDepth {
                    ticker,
                    depth_aggr: ticker.exchange.stream_ticksize(tick, TickMultiplier(50)),
                    push_freq: PushFrequency::ServerDefault,
                }),
                PersistStreamKind::Trades { ticker },
            ],
            settings: Settings {
                tick_multiply: tick,
                ..Settings::default()
            },
            link_group: Some(LinkGroup::A),
        };
        return Dashboard {
            pane: split(
                Axis::Vertical,
                0.72,
                split(Axis::Horizontal, 0.60, heatmap, kline(ticker, true)),
                split(Axis::Horizontal, 0.55, dom, tape),
            ),
            popout: vec![],
        };
    }
    Dashboard {
        pane: split(
            Axis::Vertical,
            0.62,
            split(Axis::Horizontal, 0.72, heatmap, kline(ticker, false)),
            split(Axis::Horizontal, 0.62, kline(ticker, true), tape),
        ),
        popout: vec![],
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn default_is_a_live_upstream_workspace_not_a_diagnostic_fixture() {
        fn walk(pane: &Pane, kinds: &mut Vec<&'static str>) {
            let streams = match pane {
                Pane::Split { a, b, .. } => {
                    walk(a, kinds);
                    walk(b, kinds);
                    return;
                }
                Pane::ShaderHeatmap { stream_type, .. } => {
                    kinds.push("heatmap");
                    stream_type
                }
                Pane::KlineChart {
                    kind, stream_type, ..
                } => {
                    kinds.push(if matches!(kind, KlineChartKind::Footprint { .. }) {
                        "footprint"
                    } else {
                        "candles"
                    });
                    stream_type
                }
                Pane::TimeAndSales { stream_type, .. } => {
                    kinds.push("tape");
                    stream_type
                }
                _ => panic!("unexpected default pane"),
            };
            assert!(!streams.is_empty());
            assert!(
                streams
                    .iter()
                    .all(|s| s.ticker() == Ticker::new("BTC-USDT", Exchange::OkexSpot))
            );
        }
        let mut kinds = Vec::new();
        walk(&default_workspace().pane, &mut kinds);
        assert_eq!(kinds, ["heatmap", "candles", "footprint", "tape"]);
        let encoded = serde_json::to_string(&default_workspace()).unwrap();
        assert!(serde_json::from_str::<Dashboard>(&encoded).is_ok());
    }
}
