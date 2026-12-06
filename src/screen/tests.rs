use super::{panels::*, raster::*, *};

#[test]
fn tsunami_map_draws_confirmed_coasts_and_keeps_details_on_a_narrow_screen() {
    use crate::data::{TsunamiArea, TsunamiLevel};

    let mut renderer = Renderer::new().unwrap();
    let areas = [
        TsunamiArea {
            code: "210".into(),
            name: "岩手県".into(),
            level: TsunamiLevel::Warning,
            details: "  3m  第1波 到達と推定".into(),
        },
        TsunamiArea {
            code: "220".into(),
            name: "宮城県".into(),
            level: TsunamiLevel::Advisory,
            details: "  1m".into(),
        },
    ];
    let lines: Vec<_> = areas.iter().map(TsunamiArea::line).collect();
    let menu = ["TuiQuake · 津波".into()];
    let badge = "\x1b[48;2;255;74;83m";
    let name = "\x1b[38;2;255;74;83m岩手県";
    for (columns, map) in [(105, Map::Image(Image::Kitty)), (42, Map::Braille)] {
        let display = Display {
            columns,
            rows: 24,
            colors: true,
            map,
        };
        let notice = NoticePanel {
            title: "津波情報",
            status: "津波警報・注意報 発表中",
            alert: true,
            lines: &lines,
            notes: &[],
        };
        let frame = renderer.tsunami(&menu, notice, &areas, display, View::new(false), &mut 0);
        assert!(frame.text.contains("岩手県") && frame.text.contains("第1波"));
        assert!(frame.text.contains("宮城県"));
        assert!(frame.text.contains(badge) && frame.text.contains(name));
        assert!(frame.text.lines().count() <= display.rows);
        assert!(
            frame
                .text
                .lines()
                .all(|line| styled_width(line) <= display.width())
        );
        let raster = if map.image().is_some() {
            &renderer.image_raster
        } else {
            &renderer.raster
        };
        assert!(
            raster
                .pixels
                .contains(&map::tsunami_color(TsunamiLevel::Warning).unwrap())
        );
        assert!(
            raster
                .pixels
                .contains(&map::tsunami_color(TsunamiLevel::Advisory).unwrap())
        );
        assert!(raster.pixels.contains(&map::LAND));

        let reference = NoticePanel {
            title: "津波情報",
            status: "現在の津波の発表状況は未確認",
            alert: false,
            lines: &lines,
            notes: &[],
        };
        let frame = renderer.tsunami(&menu, reference, &[], display, View::new(true), &mut 0);
        assert!(frame.text.contains("未確認") && frame.text.contains("岩手県"));
        assert!(!frame.text.contains(badge) && !frame.text.contains(name));
        let raster = if map.image().is_some() {
            &renderer.image_raster
        } else {
            &renderer.raster
        };
        assert!(
            !raster
                .pixels
                .iter()
                .any(|&pixel| pixel >= map::TSUNAMI_FORECAST)
        );
    }

    for colors in [true, false] {
        let display = Display {
            columns: 42,
            rows: 8,
            colors,
            map: Map::Braille,
        };
        let notice = NoticePanel {
            title: "津波情報",
            status: "津波警報・注意報 発表中",
            alert: true,
            lines: &lines,
            notes: &[],
        };
        let frame = renderer.tsunami(&menu, notice, &areas, display, View::new(true), &mut 0);
        assert!(frame.map_view.is_none() && frame.graphic.is_empty());
        assert!(frame.text.contains("岩手県"));
        assert_eq!(
            frame.text.contains(badge) && frame.text.contains(name),
            colors
        );
        assert_eq!(frame.text.contains('\x1b'), colors);
    }
}
use crate::graphics::{self, Image};

#[test]
fn reading_names_start_in_the_same_column_at_every_intensity() {
    let mut bulletin = crate::data::demo().pop().unwrap();
    bulletin.regions[0].level = Level::Known(4);
    bulletin.regions[1].level = Level::Known(3);
    bulletin.regions[2].level = Level::Other("5弱以上・未入電".into());
    let lines: Vec<_> = bulletin
        .regions
        .iter()
        .map(|region| reading_row(region).0)
        .collect();
    assert!(lines[0].starts_with("5-  "));
    assert!(lines[1].starts_with(" 4  "));
    assert!(lines[2].starts_with(" —  "));
    assert!(lines[2].ends_with("（5弱以上・未入電）"));
}

#[test]
fn station_lists_group_by_prefecture_and_keep_the_heading_when_scrolling() {
    let bulletin = crate::data::demo().pop().unwrap();
    let rows = readings(&bulletin, Layer::Stations, StationGrouping::Prefecture, 70);
    let headings: Vec<_> = rows
        .iter()
        .map(|line| line.render(70, false))
        .filter(|line| line.starts_with("── "))
        .collect();
    assert_eq!(
        headings,
        [
            "── 宮城県",
            "── 岩手県",
            "── 福島県",
            "── 山形県",
            "── 秋田県"
        ]
    );
    let (title, rows, _) =
        station_readings_window(&bulletin, StationGrouping::Prefecture, 4, 2, 70);
    assert_eq!(title, "各地の震度 · 観測点  5–5/14");
    assert_eq!(rows[0].render(70, false), "── 岩手県");
    assert!(rows[1].render(70, false).contains("大船渡"));
    let (title, rows, _) =
        station_readings_window(&bulletin, StationGrouping::Prefecture, 3, 4, 70);
    assert_eq!(title, "各地の震度 · 観測点  4–5/14");
    assert_eq!(rows[0].render(70, false), "── 宮城県");
    assert!(rows[1].render(70, false).contains("仙台"));
    assert_eq!(rows[2].render(70, false), "── 岩手県");
    assert!(rows[3].render(70, false).contains("大船渡"));
}

#[test]
fn station_lists_pack_municipalities_by_intensity_and_color_only_the_badge() {
    let mut bulletin = crate::data::demo().pop().unwrap();
    bulletin.stations = [
        (3, "芦北町", "芦北町芦北"),
        (2, "津奈木町", "津奈木町小津奈木＊"),
        (1, "芦北町", "芦北町田浦町＊"),
        (1, "水俣市", "水俣市牧ノ内*"),
        (1, "上天草市", "上天草市大矢野町"),
        (1, "水俣市", "水俣市陣内＊"),
        (1, "上天草市", "上天草市龍ヶ岳町＊"),
        (1, "上天草市", "上天草市松島町＊"),
        (1, "上天草市", "上天草市姫戸町＊"),
    ]
    .map(|(level, city, name)| Observation {
        name: name.into(),
        level: Level::Known(level),
        location: None,
        area_code: String::new(),
        prefecture: Some("熊本県".into()),
        municipality: Some(city.into()),
    })
    .into();
    let width = 56;
    let rows = readings(
        &bulletin,
        Layer::Stations,
        StationGrouping::Intensity,
        width,
    );
    let text: Vec<_> = rows.iter().map(|line| line.render(width, false)).collect();
    assert!(text[0].contains("震度 4") && text[0].contains("1地点"));
    assert!(text[1].trim().starts_with("芦北町") && !text[1].contains("芦北町芦北"));
    assert!(text[2].contains("震度 3") && text[3].contains("小津奈木＊"));
    assert!(text[4].contains("震度 2") && text[4].contains("7地点"));
    assert!(text[6].contains("水俣市") && text[6].contains("牧ノ内＊  陣内＊"));
    assert!(text[7].contains("上天草市") && text[7].contains("松島町＊  姫戸町＊"));
    assert_eq!(text.last().unwrap(), "＊ 気象庁以外の観測点");
    let badge = rows[0].render(width, true);
    assert!(badge.contains("\x1b[48;2;255;166;72m"));
    assert!(badge.contains("震度 4 \x1b[0m") && !badge.ends_with("震度 4"));
    assert!(!rows[1].render(width, true).contains("\x1b[48;"));
    let marked = rows[6].render(width, true);
    assert_eq!(marked.matches("\x1b[38;2;148;148;148m＊\x1b[0m").count(), 2);
    assert!(marked.contains("牧ノ内\x1b[0m") && marked.contains("陣内\x1b[0m"));
    assert_eq!(styled_width(&marked), text[6].width());

    let (title, narrow, _) =
        station_readings_window(&bulletin, StationGrouping::Intensity, 5, 4, 29);
    assert!(title.contains("7–") && title.ends_with("/9"), "{title}");

    let window = |start| {
        let (_, rows, limit) =
            station_readings_window(&bulletin, StationGrouping::Intensity, start, 4, width);
        let rows: Vec<_> = rows.iter().map(|line| line.render(width, false)).collect();
        (rows, limit)
    };
    let (before, _) = window(2);
    let (last, limit) = window(3);
    assert_eq!(limit, 3);
    assert!(before[1].contains("田浦町"));
    assert_eq!(last[1], before[2]);
    assert!(last[1].contains("牧ノ内＊  陣内＊"));
    assert!(last[2].contains("姫戸町＊"));
    assert_eq!(window(usize::MAX), (last, limit));
    assert_eq!(intensity_readings(&bulletin, width, usize::MAX, 24).3, 0);
    let narrow: Vec<_> = narrow.iter().map(|line| line.render(29, false)).collect();
    assert!(narrow[0].contains("震度 2"));
    assert!(narrow[1].contains("上天草市"));
    assert!(narrow.iter().all(|line| styled_width(line) <= 29));
}

#[test]
fn startup_picker_fits_and_keeps_the_selected_renderer_visible() {
    let options = [
        Map::Image(Image::Sixel((10, 20))),
        Map::Image(Image::Kitty),
        Map::Braille,
    ];
    let mut display = Display {
        columns: 120,
        rows: 30,
        colors: false,
        map: Map::Braille,
    };
    let wide = map_picker(&options, 1, display);
    assert!(wide.text.contains(LOGO[0]));
    assert!(wide.text.contains("▸ [2] Kitty"));
    assert!(wide.text.contains("Unicode Braille  非推奨/表示調節中"));
    let border = wide.text.lines().find(|line| line.contains("╭")).unwrap();
    assert_eq!(border.find('╭'), Some((display.columns - 1 - 60) / 2));

    for (columns, rows) in [
        (120, 30),
        (70, 14),
        (36, 8),
        (25, 5),
        (19, 4),
        (14, 2),
        (7, 1),
    ] {
        display.columns = columns;
        display.rows = rows;
        display.colors = true;
        let frame = map_picker(&options, 2, display);
        assert!(frame.text.contains("▸ [3]"), "{columns} × {rows}");
        if columns >= 25 {
            assert!(frame.text.contains("非推奨"), "{columns} × {rows}");
        }
        assert!(frame.text.lines().count() <= rows);
        assert!(frame.text.lines().all(|line| styled_width(line) < columns));
    }
}

#[test]
fn about_shows_an_available_update_next_to_the_current_version() {
    use crate::release::{Browser, Release};

    let display = Display {
        columns: 82,
        rows: 24,
        colors: false,
        map: Map::Braille,
    };
    let menu = [
        "TuiQuake".into(),
        "Wolfx".into(),
        "─".repeat(display.width()),
    ];
    let capabilities = graphics::Capabilities::default();
    let mut release = Release::newer("v1.2.3".into(), "0.1.0").unwrap();
    let render = |release| {
        about(
            &menu,
            display,
            &mut 0,
            AboutInfo {
                rendering: Map::Braille,
                capabilities: &capabilities,
                connection: "Wolfx",
                release,
            },
        )
    };
    let up_to_date = render(None);
    assert!(!up_to_date.text.contains("Enter リリースページ"));
    let frame = render(Some(&release));
    let lines: Vec<_> = frame.text.lines().collect();
    let current = lines
        .iter()
        .position(|line| line.contains("バージョン"))
        .unwrap();
    assert!(lines[current + 1].contains("v1.2.3 が利用できます"));
    assert!(frame.text.contains("Enter リリースページ"));

    release.browser = Browser::Failed;
    let frame = about(
        &menu,
        display,
        &mut 0,
        AboutInfo {
            rendering: Map::Braille,
            capabilities: &capabilities,
            connection: "Wolfx",
            release: Some(&release),
        },
    );
    assert!(frame.text.contains("ブラウザーを開けませんでした"));
    assert!(frame.text.contains(&release.url()));
}

#[test]
fn about_keeps_the_disclaimer_visible_while_scrolling() {
    let menu = ["TuiQuake".into()];
    let display = Display {
        columns: 42,
        rows: 12,
        colors: true,
        map: Map::Braille,
    };
    let capabilities = graphics::Capabilities {
        sixel: Some((10, 20)),
        windows_terminal: true,
        ..Default::default()
    };
    let info = || AboutInfo {
        rendering: Map::Braille,
        capabilities: &capabilities,
        connection: "● P2P（予備）",
        release: None,
    };
    let mut scroll = 0;
    let first = about(&menu, display, &mut scroll, info());
    assert!(first.text.contains("アプリ情報"));
    assert!(first.text.contains("一個人が作った非公式の"));
    assert!(!first.text.contains("Glenn Chappell"));
    assert!(first.text.lines().count() <= display.rows);
    assert!(
        first
            .text
            .lines()
            .all(|line| styled_width(line) <= display.width())
    );

    scroll = usize::MAX;
    let last = about(&menu, display, &mut scroll, info());
    assert!(last.text.contains("一個人が作った非公式の"));
    assert!(last.text.contains("Glenn Chappell"));
    assert!(scroll > 0 && scroll < usize::MAX);
    assert!(last.text.lines().count() <= display.rows);

    let wide = Display {
        columns: 112,
        rows: 52,
        colors: false,
        ..display
    };
    let diagnostics = about(&menu, wide, &mut 0, info());
    assert!(
        diagnostics
            .text
            .contains("https://github.com/hirokawa-beach/TuiQuake/issues")
    );
    assert!(diagnostics.text.contains("コミット"));
    assert!(diagnostics.text.contains(env!("TUIQUAKE_BUILD_COMMIT")));
    assert!(diagnostics.text.contains("ビルド日時"));
    assert!(diagnostics.text.contains("Windows Terminal"));
    assert!(diagnostics.text.contains("制作者"));
    assert!(diagnostics.text.contains("hirokawa-beach"));
    let logo = diagnostics.text.find(LOGO[0]).unwrap();
    let intro = diagnostics
        .text
        .find("一個人が作った非公式の地震情報閲覧用アプリです。")
        .unwrap();
    let notice = diagnostics
        .text
        .find("災害発生時は気象庁・自治体の公式情報も確認してください。")
        .unwrap();
    assert!(logo < intro && intro < notice);
    assert!(diagnostics.text.contains("GPL-3.0-only"));
    assert!(diagnostics.text.contains("Sixel 対応  Kitty 未検出"));
    assert!(diagnostics.text.contains("● P2P（予備）"));
}

#[test]
fn control_rows_wrap_whole_key_action_pairs() {
    let display = Display {
        columns: 28,
        rows: 24,
        colors: true,
        map: Map::Braille,
    };
    let lines = control_lines(
        "地図",
        &[
            ("WASD", "地図を移動"),
            ("+/-", "拡大/縮小"),
            ("Z", "全国/周辺"),
        ],
        display,
    );
    assert!(
        lines
            .iter()
            .all(|line| styled_width(line) <= display.width())
    );
    assert!(
        lines
            .iter()
            .any(|line| line.contains("[+/-]") && line.contains("拡大/縮小"))
    );
    assert!(
        lines
            .iter()
            .any(|line| line.contains("[Z]") && line.contains("全国/周辺"))
    );
    assert!(lines[0].contains("\x1b[38;2;136;173;182m地図  [WASD]"));
}

#[test]
fn interactive_eew_keeps_overview_and_warning_regions_separate() {
    let mut renderer = Renderer::new().unwrap();
    let mut bulletin = crate::data::demo().remove(1);
    let menu = ["TuiQuake".into()];
    for columns in [80, 48] {
        let display = Display {
            columns,
            rows: 28,
            colors: true,
            map: Map::Image(Image::Sixel((10, 20))),
        };
        let scene = || Scene {
            menu: &menu,
            eew_source: Some("Wolfx"),
            warning_seconds: Some(12),
            ..Scene::single(&bulletin, false, "")
        };
        let frame = renderer.render(scene(), display);
        let headline = frame.text.lines().nth(1).unwrap();
        assert!(headline.contains("緊急地震速報（警報） 第2報（最終報）"));
        assert!(headline.contains("\x1b[48;2;255;97;98m"));
        assert!(!headline.contains("Wolfx"));
        assert!(frame.text.contains("発表から 12秒"));
        assert_eq!(styled_width(headline), columns - 1);
        let overview = frame.text.find("速報概要 · Wolfx").unwrap();
        let intensity = frame.text.find("推定最大").unwrap();
        let warning_areas = frame.text.find("警報対象地域").unwrap();
        assert!(overview < intensity && intensity < warning_areas);
        assert!(frame.text[intensity..warning_areas].contains(" ▄▄▄▄  ▄  "));
        assert!(frame.text[intensity..warning_areas].contains(" █    ▀█▀ "));
        assert!(frame.text[intensity..warning_areas].contains(" ▀▀▀█     "));
        assert!(frame.text[intensity..warning_areas].contains("\x1b[48;2;255;82;90m"));
        assert!(frame.text[intensity..warning_areas].contains("宮城県沖"));
        assert!(!frame.text[intensity..warning_areas].contains("震源 宮城県沖"));
        assert!(frame.text[intensity..warning_areas].contains("M6.1"));
        assert!(frame.text.lines().all(|line| styled_width(line) < columns));
        assert!(
            frame
                .text
                .lines()
                .nth(frame.map_row - 2)
                .unwrap()
                .contains("地図")
        );
    }

    bulletin.maximum = Some(Level::Known(4));
    bulletin.warning = false;
    bulletin.warning_areas.clear();
    let frame = renderer.render(
        Scene {
            menu: &menu,
            demo: true,
            ..Scene::single(&bulletin, false, "2/3")
        },
        Display {
            columns: 88,
            rows: 24,
            colors: false,
            map: Map::Braille,
        },
    );
    let headline = frame.text.lines().nth(1).unwrap();
    assert_eq!(
        headline.trim(),
        "【デモ・架空】緊急地震速報（予報） 第2報（最終報）"
    );
    let indent = headline.len() - headline.trim_start().len();
    assert_eq!(indent, (87 - headline.trim().width()) / 2);
    assert!(frame.text.contains("2/3"));
    assert!(frame.text.contains("速報概要"));
    assert!(!frame.text.contains("警報対象地域"));
    assert!(frame.text.contains("地域別の予想震度"));
    assert!(frame.text.contains("5-〜5+"));
    assert!(frame.text.contains(" █    ▀▀▀ "));
    assert!(!frame.text.contains(" █    ▀█▀ "));
}

#[test]
fn eew_forecast_renders_previous_warning_areas_and_uses_the_upper_badge() {
    let mut renderer = Renderer::new().unwrap();
    let mut bulletin = crate::data::demo().remove(1);
    bulletin.warning = false;
    bulletin.maximum = Some(Level::Other("震度6弱から6強程度".into()));
    bulletin.forecast_areas.clear();
    let menu = ["TuiQuake".into()];
    let display = Display {
        columns: 100,
        rows: 30,
        colors: true,
        map: Map::Image(Image::Kitty),
    };
    let frame = renderer.render(
        Scene {
            menu: &menu,
            ..Scene::single(&bulletin, false, "")
        },
        display,
    );
    assert!(frame.text.contains("緊急地震速報（予報）"));
    assert!(
        frame
            .text
            .lines()
            .nth(1)
            .unwrap()
            .contains("\x1b[48;2;255;97;98m")
    );
    assert!(frame.text.contains("警報対象地域 7"));
    assert!(frame.text.contains("宮城県北部"));
    assert!(frame.text.contains("震度6弱から6強程度"));
    let upper_badge = super::panels::intensity_badge_rows(&Level::Known(7), true).unwrap();
    assert!(upper_badge.iter().all(|row| frame.text.contains(row)));
    assert!(renderer.image_raster.pixels.contains(&map::WARNING));
    for label in ["4程度以上", "震度４以上", "４程度"] {
        assert_eq!(
            Level::Other(label.into()).forecast_badge().unwrap().label(),
            "4"
        );
    }
    assert_eq!(
        Level::Other("震度０〜震度４程度".into())
            .forecast_badge()
            .unwrap()
            .label(),
        "4"
    );
}

#[test]
fn eew_banner_wraps_narrow_forecasts_and_does_not_color_cancellations() {
    let mut bulletin = crate::data::demo().remove(1);
    bulletin.warning = false;
    bulletin.warning_areas.clear();
    let rows = eew_banner(&bulletin, 20, true, false);
    assert_eq!(rows.len(), 2);
    assert!(rows[0].contains("緊急地震速報（予報）"));
    assert!(rows[1].contains("第2報（最終報）"));
    assert!(
        rows.iter()
            .all(|row| row.contains("\x1b[48;2;255;222;94m") && styled_width(row) == 20)
    );
    bulletin.eew_cancelled = true;
    let rows = eew_banner(&bulletin, 48, true, false);
    assert_eq!(rows[0].trim(), "緊急地震速報（取消） 第2報");
}

#[test]
fn eew_predictions_sort_by_upper_tier_then_prefer_single_values() {
    use crate::data::ForecastArea;

    let bulletin = crate::data::Bulletin {
        forecast_areas: [(3, 4, "A"), (4, 5, "B"), (4, 4, "C"), (5, 5, "D")]
            .into_iter()
            .map(|(low, high, name)| ForecastArea {
                name: name.into(),
                minimum: Some(Level::Known(low)),
                maximum: Some(Level::Known(high)),
            })
            .collect(),
        ..crate::data::Bulletin::default()
    };
    let (_, rows) = super::panels::eew_area_entries(&bulletin).unwrap();
    for ((row, _), (value, name)) in
        rows.iter()
            .zip([("5+", "D"), ("5-〜5+", "B"), ("5-", "C"), ("4〜5-", "A")])
    {
        assert!(row.starts_with(value) && row.ends_with(name), "{row}");
    }
}

#[test]
fn eew_assumed_hypocenter_replaces_magnitude_and_depth_in_each_view() {
    let mut bulletin = crate::data::demo().remove(1);
    bulletin.plum_assumed_hypocenter = true;
    bulletin.magnitude = "1.0".into();
    bulletin.depth = Some(10);
    for (width, height) in [(48, 10), (34, 8), (20, 3)] {
        let overview = eew_overview(&bulletin, width, height, false, None).join("\n");
        assert!(
            overview.contains(plum_hypocenter_label(width - TEXT_FRAME_MARGIN)),
            "{overview}"
        );
        assert!(
            !overview.contains("M1.0") && !overview.contains("深さ"),
            "{overview}"
        );
    }
    let details = event_facts(&bulletin, 60, false).join("\n");
    assert!(details.contains(PLUM_HYPOCENTER));
    assert!(!details.contains("M1.0") && !details.contains("深さ"));
    bulletin.plum_assumed_hypocenter = false;
    assert!(
        event_facts(&bulletin, 60, false)
            .join("\n")
            .contains("M1.0")
    );
}

#[test]
fn plum_epicenter_is_a_hollow_circle_in_every_map_mode() {
    let mut renderer = Renderer::new().unwrap();
    let mut bulletin = crate::data::demo().remove(1);
    bulletin.plum_assumed_hypocenter = true;
    for map in [
        Map::Braille,
        Map::Text,
        Map::Image(Image::Sixel((10, 20))),
        Map::Image(Image::Kitty),
    ] {
        let frame = renderer.render(
            Scene::single(&bulletin, false, "TEST"),
            Display {
                columns: 100,
                rows: 30,
                colors: false,
                map,
            },
        );
        assert!(frame.text.contains("○ 仮定震源"), "{map:?}");
        assert!(!frame.text.contains("+ 仮定震源"), "{map:?}");
        if !matches!(map, Map::Image(Image::Sixel(_))) {
            assert_eq!(frame.text.matches('○').count(), 2, "{map:?}");
        }
        if map.image().is_some() {
            let raster = &renderer.image_raster;
            let top = raster
                .pixels
                .iter()
                .position(|&pixel| pixel == map::ASSUMED_EPICENTER)
                .unwrap();
            let center = top + 5 * raster.width;
            assert_ne!(raster.pixels[center], map::ASSUMED_EPICENTER);
            assert_eq!(raster.pixels[center - 5], map::ASSUMED_EPICENTER);
            assert_eq!(raster.pixels[center + 5], map::ASSUMED_EPICENTER);
            assert_eq!(
                raster.pixels[center + 5 * raster.width],
                map::ASSUMED_EPICENTER
            );
        }
    }
}

#[test]
fn eew_forecast_map_uses_published_intensity_colors_and_keeps_warning_list() {
    let mut renderer = Renderer::new().unwrap();
    let bulletin = crate::data::demo().remove(1);
    let mut view = View::new(false);
    view.eew_layer = map::EewLayer::Forecast;
    let menu = ["TuiQuake".into()];
    let display = Display {
        columns: 100,
        rows: 30,
        colors: true,
        map: Map::Image(Image::Kitty),
    };
    let frame = renderer.render(
        Scene {
            menu: &menu,
            view,
            ..Scene::single(&bulletin, false, "")
        },
        display,
    );
    assert!(frame.text.contains("震源周辺") && frame.text.contains("範囲は上限色"));
    assert!(frame.text.contains("警報対象地域 7"));
    assert!(renderer.image_raster.pixels.contains(&(map::REGION + 5)));
    assert!(!renderer.image_raster.pixels.contains(&map::WARNING));
}

#[test]
fn earthquake_overview_displays_the_badge_facts_and_event_notices() {
    let mut bulletin = crate::data::demo().pop().unwrap();
    bulletin.maximum = Some(Level::Known(0));
    let lines = earthquake_summary(
        &bulletin,
        QuakeNotices {
            eew: Some(true),
            tsunami: Some("心配なし"),
        },
        38,
        6,
        true,
    );
    assert!(lines[0].contains("最大震度"));
    assert!(lines[1].contains("\x1b[48;2;119;213;255m"));
    assert!(lines[1].contains("宮城県沖"));
    assert!(lines[2].contains("M6.1"));
    assert!(lines[3].contains("深さ 45 km"));
    assert!(lines[4].contains("EEW あり"));
    assert!(lines[5].contains("津波 心配なし"));
    assert!(lines.iter().all(|line| styled_width(line) <= 38));
}

#[test]
fn menu_colors_forecasts_yellow_and_warnings_red() {
    let display = Display {
        columns: 80,
        rows: 24,
        colors: true,
        map: Map::Braille,
    };
    let mut item = MenuItem {
        key: '2',
        label: "EEW 予報",
        active: false,
        notice: Some(MenuNotice::Forecast),
    };
    assert!(
        menu_lines(std::slice::from_ref(&item), display)
            .join("\n")
            .contains("\x1b[38;2;255;222;94m")
    );
    let active_tab = MenuItem {
        key: '1',
        label: "地震",
        active: true,
        notice: None,
    };
    let narrow = Display {
        columns: 19,
        colors: false,
        ..display
    };
    let menu = menu_lines(&[active_tab, item], narrow);
    assert!(menu.iter().all(|line| styled_width(line) <= narrow.width()));
    assert!(menu.join(" ").contains("[1 地震]"));
    assert!(menu.iter().all(|line| !line.contains(['│', '╭', '▸'])));
    item = MenuItem {
        key: '2',
        label: "EEW 警報",
        active: true,
        notice: Some(MenuNotice::Warning),
    };
    let warning = menu_lines(std::slice::from_ref(&item), display).join("\n");
    assert!(warning.contains("\x1b[38;2;255;97;98m● EEW 警報 \x1b[0m"));
    assert!(warning.contains("\x1b[48;2;37;70;87m \x1b[38;2;111;143;151m2 "));
    assert!(warning.contains("\x1b[38;2;87;210;224mTui"));
    assert!(warning.contains("\x1b[38;2;251;199;124mQuake"));
}

#[test]
fn eew_centers_unsigned_digits_in_a_fixed_width_badge() {
    let mut bulletin = crate::data::demo().remove(1);
    bulletin.maximum = Some(Level::Known(2));
    let three = eew_overview(&bulletin, 44, 16, true, None);
    assert!(three[2].contains("   ▄▄▄▄   \x1b[0m"));
    assert!(three[4].contains("   ▀▀▀█   \x1b[0m"));
    assert!(three[5].contains("   ▄▄▄█   \x1b[0m"));
    assert!(three[6].contains("\x1b[38;2;244;232;113m▀▀▀▀▀▀▀▀▀▀\x1b[0m"));
    assert!(!three[6].contains("\x1b[48;"));

    bulletin.maximum = Some(Level::Known(3));
    let four = eew_overview(&bulletin, 44, 16, true, None);
    assert!(four[4].contains("  ▀▀▀█▀▀  \x1b[0m"));
    assert!(four[6].contains("\x1b[38;2;255;166;72m▀▀▀▀▀▀▀▀▀▀\x1b[0m"));

    bulletin.maximum = Some(Level::Known(0));
    let one = eew_overview(&bulletin, 44, 16, true, None);
    assert!(one[5].contains("   ▄▄█▄   \x1b[0m"));

    bulletin.maximum = Some(Level::Known(5));
    let five_plus = eew_overview(&bulletin, 44, 16, true, None);
    assert!(five_plus[6].contains("\x1b[38;2;255;82;90m▀▀▀▀▀▀▀▀▀▀\x1b[0m"));
}

#[test]
fn monochrome_text_can_have_a_sixel_map() {
    let mut renderer = Renderer::new().unwrap();
    let bulletin = crate::data::demo().remove(0);
    let frame = renderer.render(
        Scene::single(&bulletin, false, "DEMO"),
        Display {
            columns: 80,
            rows: 24,
            colors: false,
            map: Map::Image(Image::Sixel((10, 20))),
        },
    );
    assert!(frame.graphic.starts_with("\x1bP7;1q\"1;1;440;"));
    assert!(frame.text.contains("警報対象地域"));
}

#[test]
fn kitty_keeps_a_text_map_when_the_image_is_filtered() {
    let mut renderer = Renderer::new().unwrap();
    let bulletin = crate::data::demo().remove(0);
    let frame = renderer.render(
        Scene::single(&bulletin, true, "DEMO"),
        Display {
            columns: 80,
            rows: 24,
            colors: true,
            map: Map::Image(Image::Kitty),
        },
    );
    assert!(frame.graphic.starts_with(graphics::KITTY_COMMAND));
    assert!(frame.text.contains(|glyph| QUADRANTS[1..].contains(&glyph)));
}

#[test]
fn quadrant_map_represents_both_sides_of_a_cell() {
    let [land, sea] = [map::LAND, map::SEA].map(|color| [color; SAMPLES_PER_QUADRANT as usize]);
    assert_eq!(text_cell([land, sea, land, sea], None, false).0, '▌');
    assert_eq!(text_cell([sea, land, sea, land], None, false).0, '▐');
    let (glyph, ink, paper) = text_cell([land, sea, land, sea], None, true);
    assert_eq!(
        (glyph, ink, paper),
        ('▌', map_ink(map::LAND), map_ink(map::SEA))
    );
    assert_eq!(glyph.width(), Some(1));
}

#[test]
fn braille_places_dots_in_one_terminal_cell() {
    let [land, sea] = [map::LAND, map::SEA].map(|color| [color; 4]);
    let waves = [map::SEA; 8];
    assert_eq!(
        braille_cell(
            [land, sea, land, sea, land, sea, land, sea],
            waves,
            None,
            true
        )
        .0,
        '⡇'
    );
    let right = braille_cell(
        [sea, land, sea, land, sea, land, sea, land],
        waves,
        None,
        false,
    )
    .0;
    assert_eq!(right, '⢸');
    assert_eq!(right.width(), Some(1));
}

#[test]
fn braille_region_colors_keep_the_land_shape_and_sea_background() {
    let [land, sea] = [map::LAND, map::SEA].map(|color| [color; 4]);
    let mut dots = [land, sea, land, sea, land, sea, land, sea];
    let waves = [map::SEA; 8];
    dots[0][0] = map::WARNING;
    assert_eq!(
        braille_cell(dots, waves, None, true),
        ('⡇', map_ink(map::WARNING), map_ink(map::SEA))
    );
    assert_eq!(
        braille_cell(dots, waves, None, false).0,
        map::plain(map::WARNING)
    );

    let weak = [map::REGION; 4];
    let strong = [map::REGION + 4; 4];
    let forecast = [weak, sea, weak, sea, strong, sea, land, sea];
    assert_eq!(
        braille_cell(forecast, waves, None, true),
        ('⡇', map_ink(map::REGION), map_ink(map::SEA))
    );
    let boundary = [land, land, land, land, land, land, land, strong];
    assert_eq!(
        braille_cell(boundary, waves, None, true),
        ('⣿', map_ink(map::LAND), map_ink(map::SEA))
    );
}

#[test]
fn braille_tsunami_keeps_only_the_highlighted_coast_dots() {
    let mut coast = [[map::SEA; 4]; 8];
    let waves = [map::SEA; 8];
    coast[7][3] = map::TSUNAMI_FORECAST;
    assert_eq!(
        braille_cell(coast, waves, None, true),
        ('⢀', map_ink(map::TSUNAMI_FORECAST), map_ink(map::SEA))
    );
    coast[7][3] = map::LAND;
    assert_eq!(braille_cell(coast, waves, None, true).0, '⢀');
}

#[test]
fn braille_wave_preserves_coastline_dots_in_the_same_cell() {
    let [warning, sea] = [map::WARNING, map::SEA].map(|color| [color; 4]);
    let coast = [warning, sea, warning, sea, warning, sea, sea, sea];
    for (wave, letter) in [(map::P_WAVE, 'P'), (map::S_WAVE, 'S')] {
        let mut waves = [map::SEA; 8];
        waves[3] = wave;
        assert_eq!(
            braille_cell(coast, waves, None, true),
            ('⠗', map_ink(wave), map_ink(map::SEA))
        );
        assert_eq!(braille_cell(coast, waves, None, false).0, '⠗');
        assert_eq!(
            braille_cell([warning; 8], waves, None, true),
            ('⠐', map_ink(wave), PALETTE[map::LAND as usize])
        );
        assert_eq!(braille_cell([sea; 8], waves, None, false).0, letter);
    }
}

#[test]
fn braille_eew_map_fits_narrow_and_wide_terminals() {
    let mut renderer = Renderer::new().unwrap();
    let mut bulletin = crate::data::demo().remove(1);
    let menu = ["TuiQuake".into()];
    for (columns, rows, colors) in [(44, 24, false), (80, 28, true), (166, 46, true)] {
        let mut scene = Scene {
            menu: &menu,
            ..Scene::single(&bulletin, false, "")
        };
        scene.view.wavefront = Some(map::Wavefront::demo(40, 18.0));
        let frame = renderer.render(
            scene,
            Display {
                columns,
                rows,
                colors,
                map: Map::Braille,
            },
        );
        assert!(frame.graphic.is_empty());
        assert!(frame.text.contains(|c| ('⠁'..='⣿').contains(&c)));
        assert!(frame.text.contains('+'));
        assert!(frame.text.lines().count() <= rows);
        assert!(frame.text.lines().all(|line| styled_width(line) < columns));

        let mut map_text = String::new();
        for row in 0..renderer.raster.height / map::TEXT_CELL_HEIGHT {
            super::raster::text_row(&mut map_text, &renderer.raster, row, colors, true);
        }
        for wave in [map::P_WAVE, map::S_WAVE] {
            if colors {
                let mut ink = String::new();
                map::rgb(&mut ink, map_ink(wave), false);
                assert!(map_text.contains(&ink));
            } else {
                assert!(map_text.contains(map::plain(wave)));
            }
        }
    }
    bulletin.plum_assumed_hypocenter = true;
    let frame = renderer.render(
        Scene::single(&bulletin, false, ""),
        Display {
            columns: 80,
            rows: 28,
            colors: true,
            map: Map::Braille,
        },
    );
    assert!(frame.text.contains('○'));
}

#[test]
fn text_map_keeps_epicenter_and_eew_visible() {
    let land = [[map::LAND; SAMPLES_PER_QUADRANT as usize]; 4];
    assert_eq!(
        text_cell(land, Some(map::EPICENTER), true),
        ('✚', map_ink(map::EPICENTER), PALETTE[map::LAND as usize])
    );
    let mut warning = [[map::SEA; SAMPLES_PER_QUADRANT as usize]; 4];
    warning[3][7] = map::WARNING;
    assert_eq!(text_cell(warning, None, false).0, '█');
}

#[test]
fn braille_epicenter_uses_the_same_one_cell_symbol_on_land_and_sea() {
    let mut raster = map::Raster::default();
    raster.resize(map::TEXT_CELL_WIDTH * 3, map::TEXT_CELL_HEIGHT);
    raster.pixels.fill(map::REGION + 1);
    for (marker, glyph, background) in [
        (map::EPICENTER, '+', map_ink(map::EPICENTER)),
        (map::ASSUMED_EPICENTER, '○', (225, 203, 255)),
    ] {
        raster.markers = vec![None, Some(marker), None];
        let mut row = String::new();
        super::raster::text_row(&mut row, &raster, 0, true, true);
        let mut expected = String::new();
        map::rgb(&mut expected, map_ink(map::SEA), true);
        map::rgb(&mut expected, map_ink(map::REGION + 1), false);
        expected.push('⣿');
        map::rgb(&mut expected, background, true);
        map::rgb(&mut expected, map_ink(map::SEA), false);
        expected.push(glyph);
        map::rgb(&mut expected, map_ink(map::SEA), true);
        map::rgb(&mut expected, map_ink(map::REGION + 1), false);
        expected.push('⣿');
        expected.push_str(super::RESET);
        assert_eq!(row, expected);
        assert_eq!(styled_width(&row), 3);

        let land = [map::REGION + 1; 4];
        let sea = [map::SEA; 4];
        let waves = [map::SEA; 8];
        let coast = [land, sea, land, sea, land, sea, land, sea];
        let expected = (glyph, map_ink(map::SEA), background);
        assert_eq!(braille_cell(coast, waves, Some(marker), true), expected);
        assert_eq!(braille_cell([sea; 8], waves, Some(marker), true), expected);
        assert_eq!(braille_cell(coast, waves, Some(marker), false).0, glyph);
    }
}

#[test]
fn station_dots_require_an_image_but_intensity_readings_stay_visible() {
    let mut renderer = Renderer::new().unwrap();
    let bulletin = crate::data::demo().pop().unwrap();
    for map in [
        Map::Braille,
        Map::Text,
        Map::Image(Image::Sixel((10, 20))),
        Map::Image(Image::Kitty),
    ] {
        let display = Display {
            columns: 100,
            rows: 30,
            colors: true,
            map,
        };
        let mut scene = Scene::single(&bulletin, false, "TEST");
        scene.layer = Layer::Regions;
        renderer.render(scene, display);
        let raster = if map.image().is_some() {
            &renderer.image_raster
        } else {
            &renderer.raster
        };
        assert_eq!(
            raster.labels.iter().any(Option::is_some),
            map != Map::Braille
        );

        let frame = renderer.render(Scene::single(&bulletin, false, "TEST"), display);
        assert!(frame.text.contains("仙台"), "{map:?}");
        assert_eq!(frame.text.contains('●'), map.image().is_some(), "{map:?}");
        if map.image().is_some() {
            assert!(!frame.graphic.is_empty());
            assert!(renderer.image_raster.labels.is_empty());
            assert!(
                renderer
                    .image_raster
                    .pixels
                    .iter()
                    .any(|&pixel| pixel >= map::STATION)
            );
        }
        if !matches!(map, Map::Image(Image::Sixel(_))) {
            assert!(renderer.raster.labels.is_empty());
            assert!(renderer.raster.markers.contains(&Some(map::EPICENTER)));
            assert!(
                renderer
                    .raster
                    .markers
                    .iter()
                    .flatten()
                    .all(|&marker| marker == map::EPICENTER)
            );
        }
    }
}

#[test]
fn braille_keeps_regional_map_while_station_names_stay_in_text() {
    let mut renderer = Renderer::new().unwrap();
    let bulletin = crate::data::demo().pop().unwrap();
    let display = Display {
        columns: 100,
        rows: 30,
        colors: true,
        map: Map::Braille,
    };
    let mut scene = Scene::single(&bulletin, false, "TEST");
    scene.layer = Layer::Regions;
    let regional_zoom = renderer
        .render(scene, display)
        .map_view
        .unwrap()
        .zoom_factor();
    let regional_pixels = renderer.raster.pixels.clone();
    assert!(
        regional_pixels
            .iter()
            .any(|&pixel| (map::REGION..map::STATION).contains(&pixel))
    );

    let frame = renderer.render(Scene::single(&bulletin, false, "TEST"), display);
    assert!(frame.text.contains("仙台"));
    assert_eq!(frame.map_view.unwrap().zoom_factor(), regional_zoom);
    assert_eq!(renderer.raster.pixels, regional_pixels);
    assert!(renderer.raster.labels.is_empty());
    assert!(
        renderer
            .raster
            .markers
            .iter()
            .flatten()
            .all(|&marker| marker == map::EPICENTER)
    );

    let mut scroll = 0;
    let details = super::detail(
        &bulletin,
        "TEST",
        Layer::Stations,
        StationGrouping::default(),
        display,
        &mut scroll,
        &[],
    );
    assert!(details.text.contains("仙台"));
}

#[test]
fn national_region_map_includes_intensity_labels() {
    let mut renderer = Renderer::new().unwrap();
    let bulletin = crate::data::demo().pop().unwrap();
    let mut scene = Scene::single(&bulletin, true, "TEST");
    scene.layer = Layer::Regions;
    renderer.render(
        scene,
        Display {
            columns: 112,
            rows: 34,
            colors: false,
            map: Map::Text,
        },
    );
    assert!(
        renderer
            .raster
            .labels
            .iter()
            .flatten()
            .any(|label| label.glyph.is_ascii_digit())
    );
}

#[test]
fn header_groups_event_facts_and_wraps_timestamps_on_a_narrow_terminal() {
    let bulletin = crate::data::demo().pop().unwrap();
    let wide = event_header(&bulletin, "地震 1/100 · Wolfx", 79, false);
    assert_eq!(wide[0], "TuiQuake  地震 1/100 · Wolfx");
    assert!(wide[1].contains("最大震度 5弱"));
    assert!(wide[2].contains("M6.1  ·  深さ 45 km"));
    assert_eq!(wide[3], "発生 01/01 14:32:00   発表 14:34:00 JST");
    let narrow = event_header(&bulletin, "", 25, false);
    assert_eq!(
        &narrow[narrow.len() - 2..],
        ["発生 01/01 14:32:00 JST", "発表 01/01 14:34:00 JST"]
    );
}

#[test]
fn earthquake_sidebar_shows_observations_and_selected_history_in_a_standard_terminal() {
    let mut renderer = Renderer::new().unwrap();
    let report = Report {
        id: "event".into(),
        bulletin: Bulletin {
            name: "三陸沖".into(),
            maximum: Some(crate::data::Level::Known(2)),
            regions: vec![crate::data::Observation {
                level: crate::data::Level::Known(2),
                name: "宮城県北部".into(),
                location: None,
                area_code: String::new(),
                prefecture: None,
                municipality: None,
            }],
            ..Bulletin::default()
        },
    };
    let menu = ["TuiQuake  [1 地震]  2 EEW  3 津波  4 デモ".into()];
    let reports = [report];
    let mut scene = Scene::single(&reports[0].bulletin, true, "");
    scene.menu = &menu;
    scene.layer = Layer::Regions;
    scene.history = Some(History {
        reports: &reports,
        selected: 0,
        status: "",
        row_limit: crate::settings::DEFAULT_HISTORY_ROWS,
    });
    let frame = renderer.render(
        scene,
        Display {
            columns: 80,
            rows: 24,
            colors: false,
            map: Map::Braille,
        },
    );
    assert!(
        frame
            .text
            .lines()
            .any(|line| line.contains("── 地震の概要"))
    );
    assert!(frame.text.lines().any(|line| line.contains("宮城県北部")));
    assert!(
        frame
            .text
            .lines()
            .any(|line| line.contains("> ") && line.contains("三陸沖"))
    );
    assert!(frame.text.lines().all(|line| line.width() < 80));
    assert!(frame.text.lines().count() <= 24);
    let frame = renderer.render(
        Scene {
            menu: &menu,
            history: Some(History {
                reports: &reports,
                selected: 0,
                status: "",
                row_limit: crate::settings::DEFAULT_HISTORY_ROWS,
            }),
            ..Scene::single(&reports[0].bulletin, true, "")
        },
        Display {
            columns: 59,
            rows: 24,
            colors: true,
            map: Map::Braille,
        },
    );
    assert!(frame.text.lines().all(|line| styled_width(line) <= 58));
}

#[test]
fn history_stays_in_place_and_colors_each_known_intensity() {
    use crate::data::{Level, Observation};

    let quiet = Bulletin::default();
    let observed = Bulletin {
        name: "紀伊水道".into(),
        maximum: Some(Level::Known(8)),
        stations: vec![
            Observation {
                name: "観測点".into(),
                level: Level::Known(2),
                location: None,
                area_code: String::new(),
                prefecture: None,
                municipality: None,
            };
            25
        ],
        ..Bulletin::default()
    };
    let reports = [
        Report {
            id: "1".into(),
            bulletin: observed.clone(),
        },
        Report {
            id: "2".into(),
            bulletin: quiet.clone(),
        },
    ];
    let menu = ["TuiQuake".into()];
    let display = Display {
        columns: 100,
        rows: 38,
        colors: true,
        map: Map::Braille,
    };
    let mut renderer = Renderer::new().unwrap();
    let mut render = |bulletin, selected, reading_start| {
        let scene = Scene {
            menu: &menu,
            history: Some(History {
                reports: &reports,
                selected,
                status: "",
                row_limit: crate::settings::DEFAULT_HISTORY_ROWS,
            }),
            reading_start,
            ..Scene::single(bulletin, true, "")
        };
        renderer.render(scene, display).text.clone()
    };
    let with_readings = render(&observed, 0, 0);
    let at_end = render(&observed, 0, 24);
    let without_readings = render(&quiet, 1, 0);
    let history_row = |text: &str| {
        text.lines()
            .position(|line| line.contains("地震履歴"))
            .unwrap()
    };
    assert_eq!(history_row(&with_readings), history_row(&at_end));
    assert_eq!(history_row(&with_readings), history_row(&without_readings));
    let seven = with_readings
        .lines()
        .find(|line| line.contains("紀伊水道") && line.contains("\x1b[48;2;37;70;87m"))
        .unwrap();
    assert!(seven.contains("\x1b[48;2;158;95;235m\x1b[38;2;0;0;0m 7  "));
    assert!(seven.matches("\x1b[48;2;37;70;87m").count() >= 2);
    assert!(!seven.contains('>'));
    assert!(!with_readings.contains("\x1b[38;2;177;125;79m"));
    let unknown = without_readings
        .lines()
        .find(|line| line.contains("震源地不明") && line.contains("\x1b[48;2;37;70;87m"))
        .unwrap();
    assert!(!unknown.contains("\x1b[48;2;158;95;235m"));
    assert_eq!(styled_width(seven), 99);
}

#[test]
fn readings_fill_the_space_above_bottom_aligned_history() {
    let bulletin = crate::data::demo().pop().unwrap();
    let reports = [Report {
        id: "event".into(),
        bulletin: bulletin.clone(),
    }];
    let scene = Scene::single(&bulletin, false, "");
    let render = |row_limit, status| {
        earthquake_sidebar(
            &scene,
            History {
                reports: &reports,
                selected: 0,
                status,
                row_limit,
            },
            60,
            38,
            false,
        )
        .0
    };
    let normal = render(10, "");
    let short = render(4, "");
    let retrying = render(10, "Wolfx 再接続中…");
    let tall_history = render(50, "");
    let top = |rows: &[String], name: &str| {
        rows.iter()
            .position(|line| line.starts_with("── ") && line.contains(name))
            .unwrap()
    };
    let readings_bounds = |rows: &[String]| {
        let start = top(rows, "観測点");
        let end = top(rows, "地震履歴");
        (start, end)
    };
    let (normal_top, normal_bottom) = readings_bounds(&normal);
    assert_eq!(readings_bounds(&short), (normal_top, normal_bottom + 6));
    assert_eq!(readings_bounds(&retrying), (normal_top, normal_bottom));
    assert_eq!(readings_bounds(&tall_history), (normal_top, normal_top + 4));
    for rows in [normal, short, retrying, tall_history] {
        assert_eq!(rows.len(), 38);
        assert!(!rows.iter().any(|line| line.contains(['╭', '╰'])));
        let heading = top(&rows, "地震履歴");
        assert!(
            rows[heading + 1..heading + 3]
                .iter()
                .any(|line| line.contains("発生"))
        );
    }
}

#[test]
fn wide_map_and_earthquake_sidebar_use_the_available_width() {
    let mut renderer = Renderer::new().unwrap();
    let bulletin = crate::data::demo().pop().unwrap();
    let reports: Vec<_> = (0..50)
        .map(|i| Report {
            id: i.to_string(),
            bulletin: Bulletin {
                name: format!("試験地震 {i:02}"),
                ..bulletin.clone()
            },
        })
        .collect();
    let mut scene = Scene::single(&bulletin, true, "地震 1/50");
    let menu = ["TuiQuake  [1 地震]  2 EEW  3 津波  4 デモ".into()];
    scene.menu = &menu;
    scene.station_grouping = StationGrouping::Prefecture;
    scene.history = Some(History {
        reports: &reports,
        selected: 0,
        status: "",
        row_limit: crate::settings::DEFAULT_HISTORY_ROWS,
    });
    let frame = renderer.render(
        scene,
        Display {
            columns: 160,
            rows: 48,
            colors: false,
            map: Map::Image(Image::Sixel((10, 20))),
        },
    );
    assert!(frame.graphic.starts_with("\x1bP7;1q\"1;1;730;840"));
    assert_eq!(frame.map_row, 4);
    assert_eq!(frame.map_col, 2);
    assert!(frame.text.lines().next().unwrap().contains("3 津波"));
    let top = frame.text.lines().nth(frame.map_row - 2).unwrap();
    assert!(top.starts_with("╭─ 地図 · 全国"));
    assert!(top.contains("── 地震の概要"));
    assert_eq!(top.width(), 159);
    assert!(
        frame
            .text
            .lines()
            .any(|line| line.contains("── 各地の震度 · 観測点"))
    );
    assert!(frame.text.lines().any(|line| line.contains("│ ── 宮城県")));
    assert!(frame.text.lines().any(|line| line.contains("── 地震履歴")));
    assert!(
        frame
            .text
            .lines()
            .any(|line| line.starts_with('╰') && line.matches('╰').count() == 1)
    );
    let entries = frame
        .text
        .lines()
        .filter(|line| line.contains("試験地震"))
        .count();
    assert_eq!(entries, 10);
    let compact = compact(
        History {
            reports: &reports,
            selected: 20,
            status: "",
            row_limit: 4,
        },
        Display {
            columns: 50,
            rows: 25,
            colors: false,
            map: Map::Text,
        },
        &menu,
    );
    assert_eq!(
        compact
            .text
            .lines()
            .filter(|line| line.contains("試験地震"))
            .count(),
        4
    );
    assert!(
        compact
            .text
            .lines()
            .any(|line| line.starts_with("> ") && line.contains("試験地震 20"))
    );

    let automatic = super::compact(
        History {
            reports: &reports,
            selected: 20,
            status: "",
            row_limit: AUTO_HISTORY_ROWS,
        },
        Display {
            columns: 50,
            rows: 25,
            colors: false,
            map: Map::Text,
        },
        &menu,
    );
    assert_eq!(
        automatic
            .text
            .lines()
            .filter(|line| line.contains("試験地震"))
            .count(),
        21
    );
    assert_eq!(automatic.text.lines().count(), 25);
}

#[test]
fn help_is_centered_and_only_shows_actions_for_the_current_tab() {
    let display = Display {
        columns: 80,
        rows: 24,
        colors: true,
        map: Map::Image(Image::Sixel((10, 20))),
    };
    assert_eq!(
        footer(
            &QUAKE_KEYS,
            Display {
                colors: false,
                ..display
            }
        ),
        "↑↓ 選択  B 地図へ  H ヘルプ  Q 終了"
    );
    let mut scroll = 0;
    let quake = help(HelpTopic::QuakeMap { narrow: false }, display, &mut scroll);
    assert!(quake.row > 1 && quake.column > 1);
    assert!(quake.row + quake.lines.len() <= display.rows);
    assert!(quake.column + styled_width(&quake.lines[0]) <= display.columns);
    let text = quake.lines.join("\n");
    assert!(text.contains("地震の操作") && text.contains("WASD"));
    assert!(!text.contains("津波情報を更新") && !text.contains("保存欄"));

    let tsunami = help(HelpTopic::Tsunami, display, &mut scroll)
        .lines
        .join("\n");
    assert!(tsunami.contains("津波の操作") && tsunami.contains("津波情報を更新"));
    assert!(tsunami.contains("WASD") && tsunami.contains("全国・対象沿岸"));
    assert!(!tsunami.contains("地震情報を更新"));

    let narrow = Display {
        columns: 21,
        rows: 10,
        ..display
    };
    scroll = usize::MAX;
    let settings = help(HelpTopic::Settings, narrow, &mut scroll);
    assert!(scroll > 0 && scroll < usize::MAX);
    assert!(settings.lines.iter().any(|line| line.contains("H 閉じる")));
    assert!(
        settings
            .lines
            .iter()
            .all(|line| styled_width(line) <= narrow.width())
    );
    assert!(settings.row + settings.lines.len() <= narrow.rows);
}

#[test]
fn history_shows_depths_and_marks_missing_values() {
    let reports = [
        (Some(0), "三陸沖"),
        (Some(1000), "父島近海"),
        (None, "紀伊水道"),
    ]
    .map(|(depth, name)| Report {
        id: name.into(),
        bulletin: Bulletin {
            depth,
            name: name.into(),
            magnitude: "4.2".into(),
            maximum: Some(Level::Known(2)),
            ..Bulletin::default()
        },
    });
    let history = History {
        reports: &reports,
        selected: 0,
        status: "",
        row_limit: 10,
    };
    let shallow = &reports[0].bulletin;
    assert!(magnitude_and_depth(shallow).contains("深さ ごく浅い"));
    assert!(
        earthquake_summary(shallow, QuakeNotices::default(), 44, 8, false)
            .iter()
            .any(|line| line.contains("深さ ごく浅い"))
    );
    assert!(
        eew_overview(shallow, 44, 12, false, None)
            .iter()
            .any(|line| line.contains("深さ ごく浅い"))
    );

    for (width, ansi) in [(29, true), (30, false), (40, true), (56, false)] {
        let lines = history_lines(history, width, 4, ansi);
        assert!(lines[0].contains("深さ") && lines[0].contains("震源地"));
        assert!(lines[1].contains("ごく浅い") && lines[1].contains("三陸沖"));
        assert!(lines[2].contains("1000km") && lines[2].contains("父島近海"));
        assert!(lines[3].contains("—") && lines[3].contains("紀伊水道"));
        assert!(lines.iter().all(|line| styled_width(line) <= width));
    }
}

#[test]
fn feed_status_fits_and_keeps_quiet_notice_short() {
    for columns in [25, 80, 122] {
        let display = Display {
            columns,
            rows: 24,
            colors: true,
            map: Map::Text,
        };
        let mut rows = vec![fit(
            "TuiQuake  1 地震  2 EEW  3 津波  4 設定  5 アプリ情報",
            display.width(),
        )];
        append_feed_status(
            &mut rows,
            FeedStatus {
                connection: "● Wolfx",
                online: true,
                updated: Some(
                    chrono::DateTime::parse_from_rfc3339("2026-11-24T14:21:00+09:00").unwrap(),
                ),
                eew: ("EEW なし", None),
                tsunami: ("津波 なし", None),
            },
            display,
        );
        let menu = rows.join("\n");
        assert!(
            menu.contains("14:21 更新") && menu.contains("EEW なし") && menu.contains("津波 なし")
        );
        assert_eq!(rows.len() == 2, columns == 122);
        assert_eq!(styled_width(rows.last().unwrap()), display.width());
        assert!(
            rows.iter()
                .all(|line| styled_width(line) <= display.width())
        );
        let frame = panel(
            &rows,
            NoticePanel {
                title: "津波情報",
                status: "現在、津波の発表はありません",
                alert: false,
                lines: &[],
                notes: &["最後の発表 11/06 19:53 JST".into()],
            },
            display,
            &mut 0,
        );
        assert!(!frame.text.lines().last().unwrap().contains("スクロール"));
        if columns > 25 {
            assert!(frame.text.contains("\x1b[38;2;136;173;182m最後の発表"));
        }
    }
}

#[test]
fn history_shows_the_date_once_and_fills_intensity_three_or_higher() {
    let reports = [(0, "01"), (1, "01"), (2, "02")].map(|(level, day)| Report {
        id: level.to_string(),
        bulletin: Bulletin {
            origin: Some(
                chrono::DateTime::parse_from_rfc3339(&format!("2026-11-{day}T12:30:00+09:00"))
                    .unwrap(),
            ),
            maximum: Some(Level::Known(level)),
            name: "三陸沖".into(),
            ..Bulletin::default()
        },
    });
    let lines = history_lines(
        History {
            reports: &reports,
            selected: 2,
            status: "",
            row_limit: 10,
        },
        60,
        4,
        true,
    );
    assert!(lines[1].contains("11/01 12:30") && !lines[1].contains("\x1b[48;"));
    assert!(lines[1].contains("\x1b[38;2;119;213;255m 1  \x1b[0m"));
    assert!(!lines[2].contains("11/01") && !lines[2].contains("\x1b[48;"));
    assert!(lines[2].contains("\x1b[38;2;81;227;178m 2  \x1b[0m"));
    assert!(lines[3].contains("11/02 12:30") && lines[3].contains("\x1b[48;2;244;232;113m"));

    let selected = history_lines(
        History {
            reports: &reports,
            selected: 1,
            status: "",
            row_limit: 10,
        },
        60,
        4,
        true,
    );
    assert!(selected[2].starts_with("\x1b[48;2;37;70;87m"));
    assert!(selected[2].contains("\x1b[38;2;81;227;178m 2  \x1b[0m\x1b[48;2;37;70;87m"));
}
