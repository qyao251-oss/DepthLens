//! Desktop shortcuts use the main layout manager and venue-specific metadata.
use super::{Flowsurface, LayoutId, Message, Task, dashboard, layout, modal, widget};
use data::layout::pane::ContentKind;
use exchange::{
    TickerInfo,
    adapter::{Exchange, Venue},
};
use iced::{
    Alignment, Element,
    widget::{button, column, container, row, space, text, text_input},
};
use uuid::Uuid;

#[derive(Debug, Clone)]
pub(super) enum Action {
    Tools,
    Flow,
    Sources,
    Demo,
    Market(Exchange),
    Symbol(String),
    Open,
}
#[derive(PartialEq)]
enum Drawer {
    Closed,
    Flow,
    Sources,
}
pub(super) struct State {
    market: Exchange,
    symbol: String,
    drawer: Drawer,
    error: Option<&'static str>,
}
impl Default for State {
    fn default() -> Self {
        Self {
            market: Exchange::OkexSpot,
            symbol: "ETH-USDT".into(),
            drawer: Drawer::Closed,
            error: None,
        }
    }
}

fn normalize(s: &str) -> String {
    s.trim()
        .to_ascii_uppercase()
        .replace(['-', '/', '_', ' '], "")
}
fn resolve(
    market: Exchange,
    symbol: &str,
    items: impl Iterator<Item = TickerInfo>,
) -> Result<TickerInfo, &'static str> {
    let key = normalize(symbol);
    if key.is_empty() || key.len() > 56 || !key.bytes().all(|b| b.is_ascii_alphanumeric()) {
        return Err("请输入完整交易对，如 ETH-USDT。");
    }
    let mut matches = items.filter(|i| {
        if i.exchange() != market {
            return false;
        }
        let full = normalize(&i.ticker.to_full_symbol_and_type().0);
        let alias = normalize(&i.ticker.display_symbol_and_type().0);
        key == full
            || key == alias
            || (market == Exchange::OkexLinear && full.strip_suffix("SWAP") == Some(key.as_str()))
    });
    let found = matches
        .next()
        .ok_or("该市场暂未找到此交易对。请查看数据状态，或打开离线演示。")?;
    if matches.next().is_some() {
        return Err("存在多个匹配项，请从工具首页选择具体标的。");
    }
    Ok(found)
}

impl Flowsurface {
    fn show_layout(&mut self, id: Uuid) -> Task<Message> {
        self.desktop.drawer = Drawer::Closed;
        if self
            .layout_manager
            .active_layout_id()
            .is_some_and(|l| l.unique == id)
        {
            return Task::none();
        }
        self.update(Message::Layouts(
            modal::layout_manager::Message::SelectActive(id),
        ))
    }

    pub(super) fn handle_desktop(&mut self, a: Action) -> Task<Message> {
        use Action::*;
        self.desktop.error = None;
        match a {
            Tools => {
                if let Some(l) = self.layout_manager.layouts.iter().find(|l| {
                    l.dashboard.popout.is_empty()
                        && l.dashboard.panes.len() == 1
                        && l.dashboard
                            .panes
                            .iter()
                            .all(|(_, p)| p.content.kind() == ContentKind::Starter)
                }) {
                    return self.show_layout(l.id.unique);
                }
                let id = Uuid::new_v4();
                self.layout_manager.insert_layout(
                    LayoutId {
                        unique: id,
                        name: format!("工具首页 {}", self.layout_manager.layouts.len() + 1),
                    },
                    dashboard::Dashboard::empty(id),
                );
                return self.show_layout(id);
            }
            Flow | Sources => {
                let target = if matches!(a, Flow) {
                    Drawer::Flow
                } else {
                    Drawer::Sources
                };
                self.desktop.drawer = if self.desktop.drawer == target {
                    Drawer::Closed
                } else {
                    target
                }
            }
            Demo => {
                let result = std::env::current_exe().and_then(|exe| {
                    let mut cmd = std::process::Command::new(exe);
                    cmd.arg("--fixture-charts")
                        .env(
                            "FLOWSURFACE_DATA_PATH",
                            data::data_path(Some("OfflinePreview")),
                        )
                        .env_remove("FLOWSURFACE_LOG_DIR");
                    cmd.spawn().map(|mut child| {
                        std::thread::spawn(move || {
                            let _ = child.wait();
                        });
                    })
                });
                if result.is_err() {
                    self.desktop.error = Some("无法启动演示窗口，请查看本地日志。")
                }
            }
            Symbol(s) => self.desktop.symbol = s.chars().take(56).collect(),
            Market(m) => self.desktop.market = m,
            Open => {
                let m = self.desktop.market;
                let info = match resolve(
                    m,
                    &self.desktop.symbol,
                    self.sidebar.tickers_info().values().flatten().copied(),
                ) {
                    Ok(info) => info,
                    Err(err) => {
                        self.desktop.error = Some(err);
                        return Task::none();
                    }
                };
                let name = format!("{} · {}", m, info.ticker.display_symbol_and_type().0);
                if let Some(l) = self.layout_manager.layouts.iter().find(|l| {
                    l.id.name == name
                        && l.dashboard.panes.len() == 4
                        && l.dashboard
                            .panes
                            .iter()
                            .all(|(_, p)| p.stream_pair().is_some_and(|t| t.ticker == info.ticker))
                }) {
                    return self.show_layout(l.id.unique);
                }
                let id = Uuid::new_v4();
                let workspace = layout::dashboard_from_data(layout::order_flow(info.ticker), id);
                self.layout_manager
                    .insert_layout(LayoutId { unique: id, name }, workspace);
                return self.show_layout(id);
            }
        }
        Task::none()
    }

    pub(super) fn desktop_bar(&self) -> Element<'_, Message> {
        use Action::*;
        let nav = |s: &'static str, a| {
            button(text(s).size(13))
                .padding([6, 11])
                .on_press(Message::Desktop(a))
        };
        let d = &self.desktop;
        let header = row![
            text("DepthLens").size(17),
            nav("工具首页", Tools),
            nav("订单流四窗", Flow),
            nav("离线演示", Demo),
            nav("数据状态", Sources),
            space::horizontal(),
            text("公开行情   /   只读").size(12)
        ]
        .spacing(8)
        .align_y(Alignment::Center);
        let mut body = column![header].spacing(8);
        if d.drawer == Drawer::Flow {
            body = body.push(
                row![
                    widget::pick_list(Exchange::ALL, Some(d.market), |m| Message::Desktop(Market(
                        m
                    )))
                    .width(190)
                    .text_size(13),
                    text_input("交易对", &d.symbol)
                        .on_input(|s| Message::Desktop(Symbol(s)))
                        .on_submit(Message::Desktop(Open))
                        .width(154)
                        .size(14),
                    nav("打开四窗", Open),
                    text("热力图  ·  足迹  ·  盘口  ·  逐笔").size(12)
                ]
                .spacing(9)
                .align_y(Alignment::Center),
            );
        } else if d.drawer == Drawer::Sources {
            let mut list = row![].spacing(12);
            for v in Venue::ALL {
                list = list.push(
                    column![
                        text(v.to_string()).size(14),
                        text(self.sidebar.tickers_table.desktop_status(v)).size(12)
                    ]
                    .width(iced::Length::Fill),
                );
            }
            body = body.push(list).push(
                row![
                    button(text("刷新列表").size(13)).on_press(Message::RefreshMetadata),
                    button(text("打开数据目录").size(13)).on_press(Message::DataFolderRequested),
                    text("标的数可能包含缓存。请以实际收到的盘口更新为准。").size(12)
                ]
                .spacing(10)
                .align_y(Alignment::Center),
            );
        }
        if let Some(e) = d.error {
            body = body.push(text(e).size(13))
        }
        container(body).padding([7, 14]).into()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use data::Pane;
    use exchange::Ticker;
    #[test]
    fn exact_market_lookup_never_substitutes_a_venue() {
        let spot = Exchange::OkexSpot;
        let info = |s, v| TickerInfo::new(Ticker::new(s, v), 0.01, 0.001, None);
        let a = info("ETH-USDT", spot);
        let b = info("ETHUSDT", Exchange::BinanceSpot);
        let c = info("ETH-USDT-SWAP", Exchange::OkexLinear);
        for name in ["ETH-USDT", "eth/usdt", "eth_usdt", "ETHUSDT"] {
            assert_eq!(
                resolve(spot, name, [b, c, a].into_iter()).unwrap().ticker,
                a.ticker
            );
        }
        assert!(resolve(spot, "ETH-USDT", [b, c].into_iter()).is_err());
        assert!(resolve(spot, "ETH", [a].into_iter()).is_err());
        assert!(resolve(spot, "ETH-USDT", [a, a].into_iter()).is_err());
        assert!(resolve(spot, "TEST-USD", std::iter::empty()).is_err());
    }
    #[test]
    fn four_views_restore_and_switch_without_overwriting_the_original() {
        use data::layout::pane::LinkGroup;
        let ticker = Ticker::new("ETH-USDT", Exchange::OkexSpot);
        let config = layout::order_flow(ticker);
        let stored = serde_json::to_vec(&config).unwrap();
        let restored: data::Dashboard = serde_json::from_slice(&stored).unwrap();
        fn check(p: &Pane, ticker: Ticker) -> usize {
            match p {
                Pane::Split { a, b, .. } => check(a, ticker) + check(b, ticker),
                Pane::ShaderHeatmap {
                    link_group,
                    stream_type,
                    ..
                }
                | Pane::Ladder {
                    link_group,
                    stream_type,
                    ..
                }
                | Pane::TimeAndSales {
                    link_group,
                    stream_type,
                    ..
                }
                | Pane::KlineChart {
                    link_group,
                    stream_type,
                    ..
                } => {
                    assert_eq!(*link_group, Some(LinkGroup::A));
                    assert!(
                        !stream_type.is_empty() && stream_type.iter().all(|s| s.ticker() == ticker)
                    );
                    1
                }
                _ => panic!("invalid panel"),
            }
        }
        assert_eq!(check(&restored.pane, ticker), 4);
        let mut manager = modal::LayoutManager::new();
        let first = manager.active_layout_id().unwrap().unique;
        let id = Uuid::new_v4();
        manager.insert_layout(
            LayoutId {
                unique: id,
                name: "test".into(),
            },
            layout::dashboard_from_data(restored, id),
        );
        manager.set_active_layout(id).unwrap();
        let dash = &manager.get(id).unwrap().dashboard;
        for kind in [
            ContentKind::Ladder,
            ContentKind::TimeAndSales,
            ContentKind::FootprintChart,
            ContentKind::ShaderHeatmap,
        ] {
            assert!(
                dash.panes.iter().any(|(_, p)| p.content.kind() == kind),
                "{kind:?}"
            );
        }
        manager.set_active_layout(first).unwrap();
        assert_eq!(manager.get(first).unwrap().dashboard.panes.len(), 4);
        assert_eq!(manager.get(id).unwrap().dashboard.panes.len(), 4);
        assert_eq!(ContentKind::ADDABLE.len(), 9);
    }
}
