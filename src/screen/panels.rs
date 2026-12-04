use super::*;

pub(super) fn earthquake_summary(
    b: &Bulletin,
    notices: QuakeNotices<'_>,
    width: usize,
    rows: usize,
    ansi: bool,
) -> Vec<String> {
    let eew = match notices.eew {
        Some(true) => "あり",
        Some(false) => "なし",
        None => "未受信",
    };
    let flags = [
        format!("EEW {eew}"),
        format!("津波 {}", notices.tsunami.unwrap_or("未確認")),
    ];
    let mut content = Vec::new();
    if rows >= 6
        && width >= BADGE_TEXT_OFFSET + 14
        && let Some(badge) = b
            .maximum
            .as_ref()
            .and_then(|level| intensity_badge_rows(level, ansi))
    {
        let mut heading = color(&pad("最大震度", BADGE_WIDTH), MUTED, ansi);
        if rows < 8
            && let Some(stamp) = b.origin.or(b.issued)
        {
            let label = if b.origin.is_some() {
                "発生"
            } else {
                "発表"
            };
            let date = format!("{label} {}", stamp.format("%m/%d %H:%M"));
            write!(
                heading,
                "  {}",
                color(&fit(&date, width - BADGE_TEXT_OFFSET), MUTED, ansi)
            )
            .unwrap();
        }
        content.push(heading);
        let facts = overview_facts(b, width - BADGE_TEXT_OFFSET);
        for (badge, fact) in badge.into_iter().zip(facts.iter().chain(&flags)) {
            content.push(format!(
                "{badge}  {}",
                color(&fit(fact, width - BADGE_TEXT_OFFSET), INK, ansi),
            ));
        }
    } else {
        let name = if b.name.is_empty() { &b.label } else { &b.name };
        content.push(color(&fit(name, width), INK, ansi));
        if let Some(level) = &b.maximum {
            let label = if width >= "最大震度".width() + 1 + level.label().width() {
                "最大震度"
            } else {
                "震度"
            };
            let value = fit(level.label(), width.saturating_sub(label.width() + 1));
            let background = level
                .index()
                .map(|index| PALETTE[(map::STATION + index) as usize]);
            content.push(format!(
                "{} {}",
                color(label, MUTED, ansi),
                eew_badge(&value, background, ansi)
            ));
        }
        let facts = magnitude_and_depth(b);
        if !facts.is_empty() {
            content.push(color(&fit(&facts, width), MUTED, ansi));
        }
        let combined = flags.join("  ");
        if combined.width() <= width {
            content.push(color(&combined, INK, ansi));
        } else {
            content.extend(flags.iter().map(|flag| color(&fit(flag, width), INK, ansi)));
        }
    }
    let stamps = times(b, width);
    let available = rows.saturating_sub(content.len());
    content.extend(
        stamps
            .iter()
            .skip(stamps.len().saturating_sub(available))
            .map(|date| color(&fit(date, width), MUTED, ansi)),
    );
    content.truncate(rows);
    content
}

pub(super) fn earthquake_sidebar(
    scene: &Scene<'_>,
    history: History<'_>,
    width: usize,
    rows: usize,
    ansi: bool,
) -> (Vec<String>, usize) {
    let Scene {
        bulletin: b,
        quake_notices: notices,
        layer,
        station_grouping: grouping,
        reading_start: start,
        ..
    } = *scene;
    const MIN_HISTORY: usize = 3;
    let min_readings =
        3 + usize::from(layer == Layer::Stations && grouping == StationGrouping::Intensity);
    if rows < MIN_HISTORY + min_readings + 2 {
        return (history.bottom_section(width, rows, ansi), 0);
    }

    let summary_rows = (rows - MIN_HISTORY - min_readings - 1).min(8);
    let mut lines = vec![section_heading("地震の概要", width, ansi)];
    lines.extend(earthquake_summary(b, notices, width, summary_rows, ansi));
    lines.resize_with(1 + summary_rows, String::new);

    let remaining = rows - lines.len();
    let max_history = remaining - min_readings;
    let available = if history.row_limit == AUTO_HISTORY_ROWS {
        (remaining / 2).max(MIN_HISTORY).min(max_history)
    } else {
        max_history
    };
    let history_height = history.target_height(available);
    let slots = remaining - history_height - 1;
    let (title, entries, limit) = match layer {
        Layer::Stations => station_readings_window(b, grouping, start, slots, width),
        Layer::Regions => {
            let count = b.regions.len();
            let (start, shown, entries, limit) = regional_window(b, start, slots);
            let mut title = format!("各地の震度 · {}", layer.label());
            if shown > 0 && shown < count {
                write!(title, "  {}–{}/{count}", start + 1, start + shown).unwrap();
            }
            (title, entries, limit)
        }
    };
    lines.push(section_heading(&title, width, ansi));
    if entries.is_empty() {
        lines.push(color(&fit("震度データなし", width), MUTED, ansi));
    } else {
        lines.extend(entries.iter().map(|line| line.render(width, ansi)));
    }
    lines.resize_with(rows - history_height, String::new);
    lines.extend(history.section(width, history_height, ansi));
    (lines, limit)
}

pub(super) fn eew_badge(value: &str, background: Option<Rgb>, ansi: bool) -> String {
    if let Some(background) = background.filter(|_| ansi) {
        let mut badge = String::new();
        map::rgb(&mut badge, background, true);
        badge.push_str(&color(value, badge_ink(background), true));
        badge
    } else {
        value.to_owned()
    }
}

const BADGE_WIDTH: usize = 10;
const BADGE_TEXT_OFFSET: usize = BADGE_WIDTH + 2;

pub(super) fn intensity_badge_rows(level: &Level, ansi: bool) -> Option<[String; 5]> {
    // Each terminal row carries two dot rows; the first upper half is padding.
    const DIGITS: [[&str; 4]; 7] = [
        ["  ▄ ", "▀▀█ ", "  █ ", "▄▄█▄"],
        [" ▄▄ ", "▀  █", " ▄▀ ", "█▄▄▄"],
        ["▄▄▄▄", "   █", "▀▀▀█", "▄▄▄█"],
        ["▄  ▄  ", "█  █  ", "▀▀▀█▀▀", "   █  "],
        ["▄▄▄▄", "█   ", "▀▀▀█", "▄▄▄█"],
        ["▄▄▄▄", "█   ", "█▀▀█", "█▄▄█"],
        ["▄▄▄▄", "  ▄▀", " ▄▀ ", " █  "],
    ];
    const MINUS: [&str; 4] = ["   ", "▀▀▀", "   ", "   "];
    const PLUS: [&str; 4] = [" ▄ ", "▀█▀", "   ", "   "];
    let background = PALETTE[(map::STATION + level.index()?) as usize];
    let label = short_intensity_label(level);
    let digits = DIGITS[usize::from(label.as_bytes()[0] - b'1')];
    let sign = match &label[1..] {
        "-" => Some(MINUS),
        "+" => Some(PLUS),
        _ => None,
    };
    let left_padding = " ".repeat((BADGE_WIDTH - digits[0].width()) / 2);
    Some(std::array::from_fn(|row| {
        if let Some(digit) = digits.get(row) {
            let value = match sign {
                Some(sign) => format!(" {digit} {} ", sign[row]),
                None => pad(&format!("{left_padding}{digit}"), BADGE_WIDTH),
            };
            eew_badge(&value, Some(background), ansi)
        } else if ansi {
            // Paint half a cell of color to match the one-dot top margin.
            color(&"▀".repeat(BADGE_WIDTH), background, true)
        } else {
            " ".repeat(BADGE_WIDTH)
        }
    }))
}

fn overview_facts(b: &Bulletin, width: usize) -> Vec<String> {
    let name = if b.name.is_empty() { "不明" } else { &b.name };
    if b.plum_assumed_hypocenter {
        return vec![name.to_owned(), plum_hypocenter_label(width).into()];
    }
    vec![
        name.to_owned(),
        if b.magnitude.is_empty() {
            "M 不明".into()
        } else {
            format!("M{}", b.magnitude)
        },
        b.depth.map_or_else(
            || "深さ 不明".into(),
            |km| format!("深さ {}", depth_label(km)),
        ),
    ]
}

pub fn append_eew_events(
    rows: &mut Vec<String>,
    events: &[&Bulletin],
    selected: usize,
    display: Display,
) {
    let visible = events
        .len()
        .min(display.rows.saturating_sub(rows.len() + 8))
        .min(6);
    if visible == 0 {
        return;
    }
    let start = selected
        .saturating_sub(visible - 1)
        .min(events.len() - visible);
    let width = display.width();
    for (index, report) in events.iter().enumerate().skip(start).take(visible) {
        let (kind, ink) = if report.has_eew_warning() {
            ("警報", WARNING_INK)
        } else if report.eew_cancelled {
            ("取消", MUTED)
        } else {
            ("予報", FORECAST_INK)
        };
        let cursor = if index == selected { "▸" } else { " " };
        let name = if report.name.is_empty() {
            "震源地不明"
        } else {
            &report.name
        };
        let mut text = format!("{cursor} {kind}  {name}");
        if let Some(issued) = report.issued {
            write!(text, "  {}", issued.format("%H:%M:%S")).unwrap();
        }
        if let Some(level) = &report.maximum {
            write!(text, "  推定最大 {}", short_intensity_label(level)).unwrap();
        }
        if let Some(area) = report.warning_areas.first() {
            write!(text, "  ·  対象 {area}").unwrap();
            if report.warning_areas.len() > 1 {
                write!(text, " ほか{}", report.warning_areas.len() - 1).unwrap();
            }
        }
        rows.push(color(&fit(&text, width), ink, display.colors));
    }
}

pub(super) fn eew_banner(b: &Bulletin, width: usize, ansi: bool, demo: bool) -> Vec<String> {
    let (kind, background) = if b.eew_cancelled {
        ("取消", None)
    } else if b.warning {
        ("警報", Some(WARNING_INK))
    } else {
        (
            "予報",
            Some(if b.has_eew_warning() {
                WARNING_INK
            } else {
                FORECAST_INK
            }),
        )
    };
    let prefix = if demo { "【デモ・架空】" } else { "" };
    let title = format!("{prefix}緊急地震速報（{kind}）");
    let mut report = b
        .eew_serial
        .map_or_else(String::new, |number| format!("第{number}報"));
    if b.eew_final && !b.eew_cancelled {
        report.push_str(if report.is_empty() {
            "最終報"
        } else {
            "（最終報）"
        });
    }
    let mut rows = if report.is_empty() {
        wrap(&title, width)
    } else if title.width() + 1 + report.width() <= width {
        vec![format!("{title} {report}")]
    } else {
        let mut rows = wrap(&title, width);
        rows.extend(wrap(&report, width));
        rows
    };
    for row in &mut rows {
        let inset = (width - row.width()) / 2;
        let centered = pad(&format!("{}{row}", " ".repeat(inset)), width);
        *row = eew_badge(&centered, background, ansi);
    }
    rows
}

pub(super) fn eew_overview(
    b: &Bulletin,
    width: usize,
    height: usize,
    ansi: bool,
    source: Option<&str>,
) -> Vec<String> {
    let inner = width - TEXT_FRAME_MARGIN;
    let capacity = height.saturating_sub(2);
    let maximum = b.maximum.as_ref();
    let badge_level = maximum.and_then(Level::forecast_badge);
    let level = badge_level.as_ref();
    let label = level.or(maximum).map_or("不明", short_intensity_label);
    let background = level
        .and_then(Level::index)
        .map(|index| PALETTE[(map::STATION + index) as usize]);
    let facts = overview_facts(b, inner);
    let facts_width = if b.plum_assumed_hypocenter {
        PLUM_HYPOCENTER.width()
    } else {
        13
    };
    let side_by_side = inner >= BADGE_TEXT_OFFSET + facts_width;
    let badge_rows = if b.plum_assumed_hypocenter && !side_by_side {
        8
    } else {
        6
    };
    let mut content = Vec::new();
    if b.plum_assumed_hypocenter && capacity == 1 {
        content.push(color(&fit(plum_hypocenter_label(inner), inner), INK, ansi));
    } else if capacity >= badge_rows
        && inner >= BADGE_WIDTH
        && let Some(badge) = level.and_then(|level| intensity_badge_rows(level, ansi))
    {
        let heading = maximum.filter(|max| max.index().is_none()).map_or_else(
            || "推定最大".into(),
            |max| format!("推定最大  {}", max.label()),
        );
        content.push(color(&fit(&heading, inner), MUTED, ansi));
        for (row, badge) in badge.into_iter().enumerate() {
            if side_by_side && let Some(fact) = facts.get(row) {
                content.push(format!(
                    "{badge}  {}",
                    color(&fit(fact, inner - BADGE_TEXT_OFFSET), INK, ansi),
                ));
            } else {
                content.push(badge);
            }
        }
        if !side_by_side {
            content.extend(facts.iter().map(|fact| color(&fit(fact, inner), INK, ansi)));
        }
    } else {
        let heading = if inner >= "推定最大".width() + 1 + label.width() {
            "推定最大"
        } else {
            "予測"
        };
        let value = fit(label, inner.saturating_sub(heading.width() + 1));
        let qualifier = maximum.filter(|max| max.label().ends_with("以上") && level.is_some());
        content.push(format!(
            "{} {}{}",
            color(heading, MUTED, ansi),
            eew_badge(&value, background, ansi),
            qualifier.map_or_else(String::new, |_| color(
                &fit(
                    " 以上",
                    inner.saturating_sub(heading.width() + 1 + value.width())
                ),
                MUTED,
                ansi,
            )),
        ));
        let compact_facts = if b.plum_assumed_hypocenter && capacity < 3 {
            &facts[1..]
        } else {
            &facts
        };
        content.extend(
            compact_facts
                .iter()
                .map(|fact| color(&fit(fact, inner), INK, ansi)),
        );
    }

    // Show publication time even when the origin time needs a separate line.
    let stamps = times(b, inner);
    let available = capacity.saturating_sub(content.len());
    content.extend(
        stamps
            .iter()
            .skip(stamps.len().saturating_sub(available))
            .map(|line| color(&fit(line, inner), MUTED, ansi)),
    );
    let used = content.len().min(capacity) + 2;
    let title = if let Some(source) = source {
        if "速報概要 · ".width() + source.width() + 6 <= width {
            format!("速報概要 · {source}")
        } else {
            source.to_owned()
        }
    } else {
        "速報概要".into()
    };
    Border::notice(width, ansi, b.has_eew_warning()).text(content, &title, used)
}

pub(super) fn eew_area_entries(b: &Bulletin) -> Option<(String, Vec<(String, Rgb)>)> {
    let warning = b.has_eew_warning();
    if !warning && b.forecast_areas.is_empty() {
        return None;
    }
    let title = if warning {
        let mut title = "警報対象地域".to_owned();
        if !b.warning_areas.is_empty() {
            title.push_str(&format!(" {}", b.warning_areas.len()));
        }
        if !b.forecast_areas.is_empty() {
            title.push_str(" · 予想震度");
        }
        title
    } else {
        format!("地域別の予想震度 {}", b.forecast_areas.len())
    };
    let mut forecasts: Vec<_> = b.forecast_areas.iter().collect();
    forecasts.sort_by_key(|area| {
        use std::cmp::Reverse;
        let lower = area.minimum.as_ref().and_then(Level::index);
        let upper = area.maximum.as_ref().and_then(Level::index);
        let exact = lower.is_some() && lower == upper;
        (Reverse(area.display_level()), !exact, Reverse(lower))
    });
    let mut rows = Vec::new();
    for area in &forecasts {
        if b.warning_areas.contains(&area.name) {
            rows.push(eew_prediction_row(area, false));
        }
    }
    for name in &b.warning_areas {
        if forecasts.iter().all(|area| area.name != *name) {
            let row = if forecasts.is_empty() {
                name.clone()
            } else {
                format!("{}  {name}", pad("—", 7))
            };
            rows.push((row, INK));
        }
    }
    rows.extend(
        forecasts
            .into_iter()
            .filter(|area| !b.warning_areas.contains(&area.name))
            .map(|area| eew_prediction_row(area, warning)),
    );
    Some((title, rows))
}

fn eew_prediction_row(area: &ForecastArea, forecast_only: bool) -> (String, Rgb) {
    let lower = area.minimum.as_ref().map(short_intensity_label);
    let upper = area.maximum.as_ref().map(short_intensity_label);
    let range = match (lower, upper) {
        (Some(low), Some(high)) if low == high => low.to_owned(),
        (Some(low), Some(high)) => format!("{low}〜{high}"),
        (Some(low), None) => format!("下限 {low}"),
        (None, Some(high)) => format!("上限 {high}"),
        (None, None) => "不明".into(),
    };
    let rgb = area
        .display_level()
        .map_or(INK, |level| PALETTE[(map::STATION + level) as usize]);
    let flag = if forecast_only { "予報  " } else { "" };
    (
        format!("{}  {flag}{}", pad(&range, range.width().max(7)), area.name),
        rgb,
    )
}

pub(super) fn eew_area_panel(
    title: &str,
    areas: &[(String, Rgb)],
    warning: bool,
    missing: usize,
    width: usize,
    height: usize,
    ansi: bool,
) -> Vec<String> {
    let inner = width - TEXT_FRAME_MARGIN;
    let capacity = height - 2;
    let shown = if areas.len() > capacity && capacity > 1 {
        capacity - 1
    } else {
        capacity
    };
    let mut content: Vec<_> = areas
        .iter()
        .take(shown)
        .map(|(line, rgb)| color(&fit(line, inner), *rgb, ansi))
        .collect();
    if areas.is_empty() {
        content.push(color(&fit("対象地域の情報なし", inner), MUTED, ansi));
    } else if areas.len() > shown && content.len() < capacity {
        content.push(color(
            &fit(
                &format!("ほか {} 地域 · I 詳細", areas.len() - shown),
                inner,
            ),
            MUTED,
            ansi,
        ));
    } else if missing > 0 && content.len() < capacity {
        content.push(color(
            &fit(&format!("地図にない地域 {missing}件"), inner),
            MUTED,
            ansi,
        ));
    }
    Border::notice(width, ansi, warning).text(content, title, height)
}

pub fn detail(
    b: &Bulletin,
    banner: &str,
    layer: Layer,
    grouping: StationGrouping,
    display: Display,
    scroll: &mut usize,
    menu: &[String],
) -> Frame {
    let width = display.width();
    let inner = width - TEXT_FRAME_MARGIN;
    let mut header = menu.to_vec();
    let mut content = event_facts(b, inner, display.colors);
    let mut rows = Vec::new();
    let mut intensity_rows_start = None;
    let mut comment = b.comment.split_whitespace().collect::<Vec<_>>().join(" ");
    comment.retain(|c| !c.is_control());
    while !comment.is_empty() {
        let line = fit(&comment, inner);
        comment.drain(..line.len());
        rows.push(ReadingLine::Text(line, INK));
    }
    if !rows.is_empty() {
        rows.push(ReadingLine::Text(String::new(), INK));
    }
    if let Some((title, areas)) = eew_area_entries(b) {
        rows.push(ReadingLine::Text(
            title,
            if b.has_eew_warning() { ALERT } else { ACCENT },
        ));
        rows.extend(areas.into_iter().map(ReadingLine::from));
    } else if b.has_observations() {
        let count = match layer {
            Layer::Regions => b.regions.len(),
            Layer::Stations => b.stations.len(),
        };
        rows.push(ReadingLine::Text(
            format!("{}  {count} 件", observation_label(layer)),
            MUTED,
        ));
        if layer == Layer::Regions || grouping == StationGrouping::Intensity {
            intensity_rows_start = Some(rows.len());
        }
        rows.extend(readings(b, layer, grouping, inner));
    }
    let mut capacity = display
        .rows
        .saturating_sub(header.len() + content.len() + 4);
    let separator = capacity > 1 && !rows.is_empty();
    capacity -= usize::from(separator);
    *scroll = (*scroll).min(rows.len().saturating_sub(capacity));
    if separator {
        let continuation = intensity_rows_start
            .filter(|start| {
                *scroll > *start && !matches!(rows[*scroll], ReadingLine::Intensity { .. })
            })
            .and_then(|start| {
                rows[start..*scroll]
                    .iter()
                    .rfind(|line| matches!(line, ReadingLine::Intensity { .. }))
            });
        content
            .push(continuation.map_or_else(String::new, |line| line.render(inner, display.colors)));
    }
    content.extend(
        rows.iter()
            .skip(*scroll)
            .take(capacity)
            .map(|line| line.render(inner, display.colors)),
    );
    let height = content.len() + 2;
    let border = Border::notice(width, display.colors, b.has_eew_warning());
    header.extend(border.text(content, &format!("文字詳細 · {banner}"), height));
    if capacity > 0 && rows.len() > capacity {
        header.push(color(
            &fit(
                &format!("表示 {}–{}/{}", *scroll + 1, *scroll + capacity, rows.len()),
                width,
            ),
            MUTED,
            display.colors,
        ));
    }
    header.push(footer(&["↑↓ スクロール", "I 地図"], display));
    Frame {
        text: header.join("\n"),
        ..Frame::default()
    }
}
