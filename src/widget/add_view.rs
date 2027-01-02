// DepthLens modification, 2026-12-31.
use data::layout::pane::ContentKind;
use iced::{
    Alignment, Element, Length,
    widget::{button, column, container, responsive, row, text},
};

fn label(kind: ContentKind) -> &'static str {
    match kind {
        ContentKind::CandlestickChart => "K 线图",
        ContentKind::FootprintChart => "足迹图",
        ContentKind::ShaderHeatmap => "挂单热力图",
        ContentKind::Ladder => "盘口阶梯",
        ContentKind::TimeAndSales => "逐笔成交",
        ContentKind::GexChart => "期权 GEX",
        ContentKind::ComparisonChart => "行情对比",
        ContentKind::NewsTracker => "市场新闻",
        ContentKind::HeatmapChart => "经典热力图",
        ContentKind::Starter => unreachable!("not addable"),
    }
}

fn description(kind: ContentKind) -> &'static str {
    match kind {
        ContentKind::CandlestickChart => "按时间查看开高低收",
        ContentKind::FootprintChart => "逐根查看各价位成交量",
        ContentKind::ShaderHeatmap => "挂单变化与成交气泡",
        ContentKind::Ladder => "实时买卖盘深度",
        ContentKind::TimeAndSales => "查看已发生成交",
        ContentKind::GexChart => "BTC / ETH / SOL 期权敞口",
        ContentKind::ComparisonChart => "对比多个市场",
        ContentKind::NewsTracker => "加密市场新闻及影响",
        ContentKind::HeatmapChart => "原版画布渲染器",
        ContentKind::Starter => unreachable!("not addable"),
    }
}

fn ellipsize(value: &str, available_width: f32) -> String {
    let max_chars = ((available_width - 4.0).max(20.0) / 6.2).floor() as usize;
    let char_count = value.chars().count();
    if char_count <= max_chars {
        value.to_owned()
    } else {
        let keep = max_chars.saturating_sub(3);
        format!("{}...", value.chars().take(keep).collect::<String>())
    }
}

pub fn selector<'a, Message: Clone + 'a>(
    columns: usize,
    on_select: impl Fn(ContentKind) -> Message + Copy + 'a,
) -> Element<'a, Message> {
    let card = |kind| {
        button(responsive(move |size| -> Element<'a, Message> {
            let description = ellipsize(description(kind), size.width);
            container(
                column![
                    text(label(kind)).size(crate::style::text_size::SECTION),
                    text(description)
                        .size(crate::style::text_size::SMALL)
                        .wrapping(iced::widget::text::Wrapping::None)
                        .style(|theme: &iced::Theme| iced::widget::text::Style {
                            color: Some(theme.palette().background.weak.text),
                        }),
                ]
                .spacing(3)
                .width(Length::Fill),
            )
            .height(Length::Fill)
            .align_y(Alignment::Center)
            .into()
        }))
        .on_press(on_select(kind))
        .width(Length::Fill)
        .height(Length::Fixed(58.0))
        .padding(8)
        .style(crate::style::button::add_view_card)
    };

    if columns <= 1 {
        ContentKind::ADDABLE
            .into_iter()
            .fold(column![].spacing(6), |column, kind| column.push(card(kind)))
            .width(Length::Fill)
            .into()
    } else {
        let mut grid = column![].spacing(6).align_x(Alignment::Center);
        for kinds in ContentKind::ADDABLE.chunks(2) {
            let mut grid_row = row![].spacing(6).width(Length::Fill);
            for &kind in kinds {
                grid_row = grid_row.push(card(kind));
            }
            if kinds.len() == 1 {
                grid_row = grid_row.push(iced::widget::Space::new().width(Length::Fill));
            }
            grid = grid.push(grid_row);
        }
        grid.width(Length::Fill).into()
    }
}
