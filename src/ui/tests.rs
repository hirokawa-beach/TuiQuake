use super::*;
use crate::data::Client;

#[test]
fn manual_refresh_cooldown_covers_both_live_tabs() {
    let now = Instant::now();
    let mut app = App::new(Client::new(), Duration::from_secs(2), false);
    let (send, requests) = mpsc::channel();
    app.queries = Some(send);
    app.details.requested = false;

    assert!(app.select(KeyCode::Char('r'), 80, now));
    assert_eq!(requests.try_recv().unwrap(), LiveQuery::Quakes);
    assert!(!app.details.requested);

    app.change_tab(Tab::Tsunami);
    assert!(!app.select(KeyCode::Char('r'), 80, now + Duration::from_secs(1)));
    assert!(requests.try_recv().is_err());
    assert!(app.select(
        KeyCode::Char('r'),
        80,
        now + data::shared::MANUAL_REFRESH_INTERVAL
    ));
    assert_eq!(requests.try_recv().unwrap(), LiveQuery::Tsunami);
}

#[test]
fn expired_tsunami_reports_show_no_current_announcement_while_wolfx_is_current() {
    let now = Instant::now();
    let mut app = App::new(Client::new(), Duration::from_secs(2), false);
    let utc = chrono::Utc::now();
    app.connected = Some(true);
    app.provider = Provider::Wolfx;
    app.tsunami.received = true;
    app.tsunami
        .state
        .sync_wolfx(data::ServerClock { utc, received: now }, now);
    app.tsunami.state.receive(
        data::wolfx_tsunami_fixture(&serde_json::json!({
            "status": "expired",
            "trusted": true,
            "validUntil": (utc + chrono::Duration::minutes(2)).to_rfc3339(),
            "report": {"time": (utc - chrono::Duration::days(1)).to_rfc3339()},
        })),
        now,
    );
    app.tsunami.state.update(now);

    assert_eq!(app.feed_status().tsunami.0, "津波 なし");
    assert_eq!(app.tsunami_display().0, "津波の発表なし");
    assert!(app.confirmed_tsunami().is_none());
    assert!(app.tsunami_map_areas().is_empty());

    app.connected = Some(false);
    assert_eq!(app.feed_status().tsunami.0, "津波 未確認");
    app.connected = Some(true);
    app.provider = Provider::P2p;
    assert_eq!(app.feed_status().tsunami.0, "津波 未確認");
    app.provider = Provider::Wolfx;
    app.tsunami.state.update(now + Duration::from_secs(120));
    assert_eq!(app.feed_status().tsunami.0, "津波 未確認");
}

#[test]
fn update_notification_only_marks_the_about_tab() {
    let now = Instant::now();
    let mut app = App::new(Client::new(), Duration::from_secs(2), false);
    app.details.next = now + Duration::from_secs(60);
    app.change_tab(Tab::Eew);
    assert_eq!(app.menu_items()[Tab::About.index()].label, "アプリ情報");
    let release = Release::newer("v1.2.3".into(), "0.1.0").unwrap();
    app.send.send(Reply::UpdateAvailable(release)).ok().unwrap();

    assert!(app.update(now));
    let items = app.menu_items();
    let about = &items[Tab::About.index()];
    assert_eq!(about.label, "アプリ情報 ↑更新");
    assert!(about.notice.is_none());
    assert!(items[Tab::Eew.index()].active);
    assert!(app.take_eew_sound().is_none());
}

#[test]
fn demo_can_change_intensity_and_toggle_forecast_without_losing_warning_areas() {
    let now = Instant::now();
    let mut app = App::new(Client::new(), Duration::from_secs(2), false);
    app.change_tab(Tab::Demo);
    let original = app.current().unwrap().0.into_owned();
    assert!(app.demo.next.is_none());

    assert!(app.select(KeyCode::Char(' '), 80, now));
    assert!(app.demo.next.is_some());
    assert!(app.select(KeyCode::Right, 80, now));
    assert!(app.demo.next.is_none());
    assert_eq!(
        app.current().unwrap().0.maximum.as_ref().unwrap().label(),
        "5強"
    );
    for _ in 0..4 {
        assert!(app.select(KeyCode::Right, 80, now));
    }
    assert_eq!(
        app.current().unwrap().0.maximum.as_ref().unwrap().label(),
        "1"
    );

    assert!(app.select(KeyCode::Char('f'), 80, now));
    assert!(!app.current().unwrap().0.warning);
    assert!(app.current().unwrap().0.label.contains("予報"));
    assert!(app.current().unwrap().0.warning_areas.is_empty());
    assert!(app.select(KeyCode::Char('f'), 80, now));
    assert_eq!(
        app.current().unwrap().0.warning_areas,
        original.warning_areas
    );
    assert_eq!(app.current().unwrap().0.label, original.label);

    assert!(app.select(KeyCode::Char('r'), 80, now));
    assert_eq!(
        app.current().unwrap().0.maximum.as_ref().unwrap().label(),
        "5弱"
    );
    assert!(app.demo.next.is_none());
}

#[test]
fn demo_uses_forecast_and_warning_sounds() {
    let now = Instant::now();
    let delay = Duration::from_secs(2);
    let mut app = App::new(Client::new(), delay, false);
    app.details.next = now + Duration::from_secs(60);
    app.change_tab(Tab::Demo);
    assert!(app.take_eew_sound().is_none());
    assert!(app.select(KeyCode::Char(' '), 80, now));
    assert_eq!(app.take_eew_sound(), Some(Cue::Warning));
    assert!(app.update(now + delay));
    assert!(app.take_eew_sound().is_none());
    let final_report = app.current().unwrap().0.into_owned();
    assert!(final_report.eew_final);
    let start = app.demo.wave_seconds(&final_report).unwrap();
    assert!(app.update(now + delay + Duration::from_millis(500)));
    assert_eq!(app.demo.wave_seconds(&final_report), Some(start + 0.5));
    let later = now + delay * 3;
    assert!(app.update(later));
    assert_eq!(app.demo.wave_seconds(&final_report), Some(start + 4.0));
    assert!(app.current().unwrap().0.eew_final);
    assert!(app.take_eew_sound().is_none());
    assert!(app.select(KeyCode::Char(' '), 80, later));
    assert!(app.demo.next.is_none());
    app.update(later + delay);
    assert_eq!(app.demo.wave_seconds(&final_report), Some(start + 4.0));

    app.select(KeyCode::Char('r'), 80, now);
    app.select(KeyCode::Char('f'), 80, now);
    assert!(app.take_eew_sound().is_none());
    app.select(KeyCode::Char(' '), 80, now);
    assert_eq!(app.take_eew_sound(), Some(Cue::Forecast));
    assert!(app.update(now + delay));
    assert_eq!(app.take_eew_sound(), Some(Cue::Warning));
    app.select(KeyCode::Char('f'), 80, now);
    assert!(app.take_eew_sound().is_none());
    app.select(KeyCode::Char('f'), 80, now);
    assert_eq!(app.take_eew_sound(), Some(Cue::Warning));
}

#[test]
fn help_scroll_and_close_preserve_the_underlying_view() {
    let now = Instant::now();
    let mut app = App::new(Client::new(), Duration::from_secs(2), false);
    app.page = Page::Text;
    app.scroll = 4;
    app.selection[0] = 2;
    app.view.zoom_by(2);
    let zoom = app.view.zoom_factor();

    assert!(app.select(KeyCode::Char('h'), 80, now));
    assert!(app.select(KeyCode::Down, 80, now));
    assert_eq!(app.help_scroll, Some(1));
    assert!(!app.select(KeyCode::Char('2'), 80, now));
    assert!(app.select(KeyCode::Esc, 80, now));
    assert!(app.help_scroll.is_none());
    assert!(app.tab == Tab::Quake && app.page == Page::Text);
    assert_eq!(app.scroll, 4);
    assert_eq!(app.selection[0], 2);
    assert_eq!(app.view.zoom_factor(), zoom);

    app.change_tab(Tab::Settings);
    assert!(app.select(KeyCode::Char('h'), 80, now));
    assert!(app.select(KeyCode::Char('H'), 80, now));
    assert!(app.help_scroll.is_none() && app.tab == Tab::Settings);
}

#[test]
fn live_wavefront_tracks_wolfx_time_and_disappears_on_disconnect_or_cancellation() {
    let now = Instant::now();
    let utc = chrono::Utc::now();
    let mut app = App::new(Client::new(), Duration::from_secs(2), false);
    app.change_tab(Tab::Eew);
    let report = Bulletin {
        provider: Provider::Wolfx,
        eew: true,
        eew_event_id: Some("wave-test".into()),
        origin: Some((utc - chrono::TimeDelta::seconds(20)).fixed_offset()),
        issued: Some((utc - chrono::TimeDelta::seconds(4)).fixed_offset()),
        epicenter: data::Location::new(142.5, 38.2),
        depth: Some(34),
        ..Bulletin::default()
    };
    for update in [
        LiveUpdate::Connection(Provider::Wolfx, None),
        LiveUpdate::Eew(Box::new(report.clone())),
    ] {
        app.send.send(Reply::Live(update)).unwrap();
    }
    app.update(now);
    assert!(!app.refresh_live_wavefront(now));
    app.send
        .send(Reply::Live(LiveUpdate::Clock(
            Provider::Wolfx,
            ServerClock { utc, received: now },
        )))
        .unwrap();
    app.update(now);
    assert!(app.refresh_live_wavefront(now));
    assert!(app.live_wavefront.is_some());
    app.send
        .send(Reply::Live(LiveUpdate::Clock(
            Provider::P2p,
            ServerClock {
                utc: utc + chrono::TimeDelta::seconds(60),
                received: now,
            },
        )))
        .unwrap();
    app.update(now);
    assert!(!app.refresh_live_wavefront(now + Duration::from_millis(250)));
    assert!(app.refresh_live_wavefront(now + Duration::from_millis(500)));

    let mut scene = Scene::single(&report, false, "");
    scene.view.wavefront = app.live_wavefront;
    let mut renderer = Renderer::new().unwrap();
    let frame = renderer.render(
        scene,
        Display {
            columns: 100,
            rows: 34,
            colors: true,
            map: Map::Image(Image::Sixel((10, 20))),
        },
    );
    assert!(frame.text.contains("P波面（推定）") && frame.text.contains("S波面（推定）"));
    assert!(frame.graphic.starts_with("\x1bP"));

    let mut cancelled = report.clone();
    cancelled.eew_cancelled = true;
    assert!(app.eew.wavefront(&cancelled, now).is_none());
    let mut assumed = report;
    assumed.plum_assumed_hypocenter = true;
    assert!(app.eew.wavefront(&assumed, now).is_none());
    app.send
        .send(Reply::Live(LiveUpdate::Connection(
            Provider::Wolfx,
            Some("offline".into()),
        )))
        .unwrap();
    app.update(now + Duration::from_secs(1));
    assert!(app.refresh_live_wavefront(now + Duration::from_secs(1)));
    assert!(app.live_wavefront.is_none());
}

#[test]
fn live_eew_opens_tab_on_first_report_and_first_warning() {
    let now = Instant::now();
    let utc = chrono::Utc::now();
    let mut app = App::new(Client::new(), Duration::from_secs(2), false);
    app.details.next = now + Duration::from_secs(60);
    app.auto_select_eew = true;
    app.change_tab(Tab::Settings);
    app.examples.open();
    let mut report = Bulletin {
        eew: true,
        eew_event_id: Some("live".into()),
        eew_serial: Some(1),
        issued: Some(utc.fixed_offset()),
        ..Bulletin::default()
    };
    let send_report = |app: &App, report: &Bulletin| {
        app.send
            .send(Reply::Live(LiveUpdate::Eew(Box::new(report.clone()))))
            .unwrap();
    };
    send_report(&app, &report);
    app.update(now);
    assert!(app.tab == Tab::Settings);

    app.send
        .send(Reply::Live(LiveUpdate::Clock(
            Provider::Wolfx,
            ServerClock { utc, received: now },
        )))
        .unwrap();
    assert!(app.update(now));
    assert!(app.tab == Tab::Eew);
    assert!(!app.examples.open);
    assert_eq!(app.take_eew_sound(), None);

    app.change_tab(Tab::Tsunami);
    report.eew_serial = Some(2);
    send_report(&app, &report);
    app.update(now);
    assert!(app.tab == Tab::Tsunami);

    app.help_scroll = Some(0);
    report.eew_serial = Some(3);
    report.warning = true;
    send_report(&app, &report);
    assert!(app.update(now));
    assert!(app.tab == Tab::Eew && app.help_scroll.is_none());
    assert!(app.selected_eew().unwrap().warning);
}

#[test]
fn cached_expired_and_cancelled_eew_leave_current_tab_open() {
    let now = Instant::now();
    let utc = chrono::Utc::now();
    let mut app = App::new(Client::new(), Duration::from_secs(2), false);
    app.details.next = now + Duration::from_secs(60);
    app.auto_select_eew = true;
    let report = |id: &str, age: i64, cancelled| Bulletin {
        eew: true,
        eew_event_id: Some(id.into()),
        issued: Some((utc - chrono::TimeDelta::seconds(age)).fixed_offset()),
        eew_cancelled: cancelled,
        ..Bulletin::default()
    };
    for update in [
        LiveUpdate::Snapshot(vec![
            LiveUpdate::Clock(Provider::Wolfx, ServerClock { utc, received: now }),
            LiveUpdate::Eew(Box::new(report("cached", 1, false))),
        ]),
        LiveUpdate::Eew(Box::new(report("expired", 120, false))),
        LiveUpdate::Eew(Box::new(report("cancelled", 1, true))),
    ] {
        app.send.send(Reply::Live(update)).unwrap();
        app.update(now);
        assert!(app.tab == Tab::Quake);
    }
}

#[test]
fn live_eew_alert_changes_refresh_the_quake_menu_and_match_by_id() {
    let now = Instant::now();
    let mut app = App::new(Client::new(), Duration::from_secs(2), false);
    app.details.next = now + Duration::from_secs(60);
    app.reports = vec![Report {
        id: "demo-event".into(),
        bulletin: Bulletin::default(),
    }]
    .into();
    let mut eew = Bulletin {
        eew: true,
        eew_event_id: Some("demo-event".into()),
        issued: Some(chrono::Utc::now().fixed_offset()),
        ..Bulletin::default()
    };
    app.send
        .send(Reply::Live(LiveUpdate::Clock(
            Provider::Wolfx,
            data::ServerClock {
                utc: eew.issued.unwrap().to_utc(),
                received: now,
            },
        )))
        .unwrap();
    app.send
        .send(Reply::Live(LiveUpdate::Eew(Box::new(eew.clone()))))
        .unwrap();
    assert!(app.update(now));
    assert_eq!(app.quake_notices().eew, Some(true));

    eew.warning = true;
    app.send
        .send(Reply::Live(LiveUpdate::Eew(Box::new(eew))))
        .unwrap();
    assert!(app.update(now));
    assert!(app.eew.active().unwrap().warning);
    assert!(app.select(KeyCode::Char('2'), 100, now));
    assert_eq!(app.eew_layer, EewLayer::Warning);
    assert!(app.select(KeyCode::Char('v'), 100, now));
    assert_eq!(app.eew_layer, EewLayer::Forecast);
    assert!(app.select(KeyCode::Char('v'), 100, now));
    assert_eq!(app.eew_layer, EewLayer::Warning);
}

#[test]
fn concurrent_eew_keeps_the_warning_visible_and_the_reports_selectable() {
    let now = Instant::now();
    let utc = chrono::Utc::now();
    let mut app = App::new(Client::new(), Duration::from_secs(2), false);
    app.details.next = now + Duration::from_secs(600);
    app.change_tab(Tab::Eew);
    let send = |update| app.send.send(Reply::Live(update)).unwrap();
    send(LiveUpdate::Clock(
        Provider::Wolfx,
        ServerClock { utc, received: now },
    ));
    for (id, name, age, warning) in [
        ("one", "熊本県熊本地方", 20, true),
        ("two", "宮城県沖", 5, false),
    ] {
        send(LiveUpdate::Eew(Box::new(Bulletin {
            eew: true,
            eew_event_id: Some(id.into()),
            name: name.into(),
            issued: Some((utc - chrono::TimeDelta::seconds(age)).fixed_offset()),
            warning,
            warning_areas: if warning {
                vec!["熊本県熊本".into()]
            } else {
                vec![]
            },
            ..Bulletin::default()
        })));
    }
    assert!(app.update(now));
    assert_eq!(app.current().unwrap().0.name, "宮城県沖");
    assert_eq!(app.menu_items()[Tab::Eew.index()].label, "EEW 警報");
    assert_eq!(app.feed_status().eew.0, "EEW 警報");
    assert_eq!(app.warning_seconds, None);

    let events: Vec<_> = app.eew.reports().collect();
    let mut rows = vec![];
    screen::append_eew_events(
        &mut rows,
        &events,
        app.eew_index(),
        Display {
            columns: 82,
            rows: 24,
            colors: true,
            map: Map::Text,
        },
    );
    assert_eq!(rows.len(), 2);
    assert!(rows[0].contains("\x1b[38;2;255;97;98m") && rows[0].contains("対象 熊本県熊本"));
    assert!(rows[1].contains("▸ 予報  宮城県沖"));

    let mut renderer = Renderer::new().unwrap();
    let focused = app.current().unwrap().0;
    for columns in [48, 82] {
        let display = Display {
            columns,
            rows: 24,
            colors: false,
            map: Map::Text,
        };
        let mut menu = screen::menu_lines(&app.menu_items(), display);
        screen::append_feed_status(&mut menu, app.feed_status(), display);
        screen::append_eew_events(&mut menu, &events, app.eew_index(), display);
        let mut scene = Scene::single(&focused, false, "");
        scene.menu = &menu;
        let text = &renderer.render(scene, display).text;
        let older = text.find("警報  熊本県熊本地方").unwrap();
        let newer = text.find("▸ 予報  宮城県沖").unwrap();
        let banner = text.find("緊急地震速報（予報）").unwrap();
        assert!(older < newer && newer < banner);
        assert!(text.lines().count() <= display.rows);
    }

    assert!(app.select(KeyCode::Up, 82, now));
    assert_eq!(app.current().unwrap().0.name, "熊本県熊本地方");
    assert_eq!(app.warning_seconds, Some(20));
    assert!(app.select(KeyCode::Down, 82, now));
    assert_eq!(app.current().unwrap().0.name, "宮城県沖");
    assert!(app.select(KeyCode::Up, 82, now));
    assert!(app.update(now + Duration::from_secs(100)));
    assert_eq!(app.current().unwrap().0.name, "宮城県沖");
    assert_eq!(app.menu_items()[Tab::Eew.index()].label, "EEW 予報");
}

#[test]
fn sixel_waits_for_the_end_of_a_resize_burst() {
    let mut resize = ResizeRedraw::default();
    let sixel = Map::Image(Image::Sixel((10, 20)));
    let now = Instant::now();
    let mut draw = |columns, millis, map| {
        let mut view = Display {
            columns,
            rows: 30,
            colors: true,
            map,
        };
        let redraw = resize.update(&mut view, now + Duration::from_millis(millis));
        (redraw, view.map)
    };
    assert_eq!(draw(80, 0, sixel), (true, sixel));
    assert_eq!(draw(120, 10, sixel), (true, Map::Braille));
    assert_eq!(draw(80, 260, sixel), (true, Map::Braille));
    assert_eq!(draw(80, 1259, sixel), (false, Map::Braille));
    assert_eq!(draw(80, 1260, sixel), (true, sixel));
    assert_eq!(draw(80, 1290, sixel), (false, sixel));
    let larger_cells = Map::Image(Image::Sixel((12, 24)));
    assert_eq!(draw(80, 1300, larger_cells), (true, Map::Braille));
    assert_eq!(draw(80, 2300, larger_cells), (true, larger_cells));
}

#[test]
fn inline_graphic_uses_relative_position_and_leaves_the_cursor_after_the_frame() {
    let frame = Frame {
        text: "title\nevent\ntime\n\n  list\n\nlegend".into(),
        graphic: "\x1bP7;1q~\x1b\\".into(),
        map_row: 5,
        map_col: 1,
        ..Frame::default()
    };
    let mut bytes = Vec::new();
    write_inline(&mut bytes, &frame).unwrap();
    let output = std::str::from_utf8(&bytes).unwrap();
    assert!(output.contains("legend\r\n\x1b7\x1b[3A\r\x1b[?80l\x1bP7;1q~\x1b\\\x1b8"));
}

#[test]
fn quit_confirmation_uses_y_and_n_and_blocks_other_keys() {
    let mut dialog = QuitConfirmation::default();
    let key = |code| KeyEvent::new(code, KeyModifiers::NONE);

    assert_eq!(dialog.handle(key(KeyCode::Char('q'))), QuitAction::Redraw);
    assert_eq!(dialog.handle(key(KeyCode::Char('q'))), QuitAction::Block);
    assert_eq!(dialog.handle(key(KeyCode::Char('4'))), QuitAction::Block);
    assert_eq!(dialog.handle(key(KeyCode::Char('N'))), QuitAction::Redraw);
    assert_eq!(dialog.handle(key(KeyCode::Enter)), QuitAction::Pass);
    assert_eq!(dialog.handle(key(KeyCode::Char('Q'))), QuitAction::Redraw);
    assert_eq!(dialog.handle(key(KeyCode::Enter)), QuitAction::Block);
    assert_eq!(dialog.handle(key(KeyCode::Esc)), QuitAction::Redraw);
    assert_eq!(dialog.handle(key(KeyCode::Char('q'))), QuitAction::Redraw);
    assert_eq!(dialog.handle(key(KeyCode::Char('y'))), QuitAction::Exit);
}

#[test]
fn sixel_updates_only_changed_text_outside_the_image() {
    let mut frame = Frame {
        text: "before\n│    │ old\n│    │\nfooter".into(),
        graphic: "\x1bP7;1q~\x1b\\".into(),
        map_row: 2,
        map_col: 2,
        sixel_size: Some((4, 2)),
        ..Frame::default()
    };
    let mut last = SixelFrame::default();
    last.remember(&frame);
    frame.text = "after\n│    │ new\n│    │\nfooter".into();
    let mut out = String::new();
    assert!(last.text_update(&frame, &mut out));
    assert_eq!(out, "\x1b[1;1Hafter\x1b[K\x1b[2;6H│ new\x1b[K");
    last.remember(&frame);
    out.clear();
    assert!(last.text_update(&frame, &mut out));
    assert!(out.is_empty());
    frame.map_row += 1;
    assert!(!last.text_update(&frame, &mut out));
    frame.map_row -= 1;
    frame.graphic.push('!');
    assert!(!last.text_update(&frame, &mut out));
    frame.graphic.pop();
    frame.text.push('\n');
    assert!(!last.text_update(&frame, &mut out));
}

#[test]
fn sixel_sidebar_update_preserves_colored_map_border() {
    let mut renderer = Renderer::new().unwrap();
    let b = data::demo().remove(0);
    let display = Display {
        columns: 120,
        rows: 36,
        colors: true,
        map: Map::Image(Image::Sixel((10, 20))),
    };
    let menu = [String::from("DEMO")];
    let mut scene = Scene::single(&b, false, "DEMO");
    scene.menu = &menu;
    let frame = renderer.render(scene, display);
    assert_eq!(frame.map_col, 2);
    let mut last = SixelFrame::default();
    last.remember(frame);
    let mut changed = Frame {
        text: frame.text.clone(),
        graphic: frame.graphic.clone(),
        map_row: frame.map_row,
        map_col: frame.map_col,
        sixel_size: frame.sixel_size,
        ..Frame::default()
    };
    let mut rows: Vec<_> = frame.text.split('\n').map(str::to_owned).collect();
    rows[frame.map_row - 1].push('!');
    changed.text = rows.join("\n");
    let mut out = String::new();
    assert!(last.text_update(&changed, &mut out));
    assert!(out.starts_with(&format!(
        "\x1b[{};{}H",
        frame.map_row,
        frame.map_col + frame.sixel_size.unwrap().0
    )));
    assert!(out.ends_with("!\x1b[K"));
}

#[test]
fn sixel_repaints_after_layout_change_or_leaving_map() {
    // Avoid opening or resetting the developer's terminal in a unit test.
    let mut console = std::mem::ManuallyDrop::new(Console {
        output: String::new(),
        quit_confirmation: Default::default(),
        sixel: None,
        kitty_visible: false,
        #[cfg(windows)]
        previous_title: None,
    });
    let mut frame = Frame {
        text: "initial\n    \n".into(),
        graphic: "\x1bP7;1q~\x1b\\".into(),
        map_row: 2,
        map_col: 1,
        sixel_size: Some((4, 1)),
        ..Frame::default()
    };
    console.compose(&frame, None);
    assert!(console.output.contains(&frame.graphic));
    frame.text = "updated\n    \n".into();
    console.compose(&frame, None);
    assert_eq!(
        console.output,
        "\x1b[?2026h\x1b[1;1Hupdated\x1b[K\x1b[?2026l"
    );
    frame.text = "changed\n    ".into();
    console.compose(&frame, None);
    assert!(console.output.contains(&frame.graphic));
    assert_eq!(console.output.matches("changed").count(), 1);
    console.compose(&Frame::default(), None);
    assert!(console.output.contains("\x1b[2J"));
    console.compose(&frame, None);
    assert!(console.output.contains(&frame.graphic));
}

#[test]
fn sixel_wave_patch_requires_the_displayed_base() {
    let mut renderer = Renderer::new().unwrap();
    let b = data::demo().remove(0);
    let display = Display {
        columns: 120,
        rows: 36,
        colors: true,
        map: Map::Image(Image::Sixel((10, 20))),
    };
    let menu = [String::from("DEMO")];
    let scene = |seconds| {
        let mut scene = Scene::single(&b, false, "demo");
        scene.menu = &menu;
        scene.demo = true;
        scene.view.wavefront = map::Wavefront::live(45, seconds);
        scene
    };
    let mut console = std::mem::ManuallyDrop::new(Console {
        output: String::new(),
        quit_confirmation: Default::default(),
        sixel: None,
        kitty_visible: false,
        #[cfg(windows)]
        previous_title: None,
    });
    let first = renderer.render(scene(10.0), display);
    assert!(first.sixel_patch.is_none());
    console.compose(first, None);
    let next = renderer.render(scene(10.5), display);
    let patch = next.sixel_patch.as_ref().unwrap();
    console.compose(next, None);
    assert!(!console.output.contains("\x1b[2J"));
    assert!(console.output.contains(&format!(
        "\x1b[{};{}H\x1b[?80l{}",
        next.map_row + patch.row,
        next.map_col + patch.col,
        patch.graphic
    )));
    // A frame was generated but never displayed. Its successor cannot
    // safely be applied to the older image still on the terminal.
    renderer.render(scene(11.0), display);
    let skipped = renderer.render(scene(11.5), display);
    assert!(skipped.sixel_patch.is_some());
    console.compose(skipped, None);
    assert!(console.output.contains("\x1b[2J"));
    assert!(console.output.contains(&skipped.graphic));
    renderer.clear_wave_cache();
    assert!(renderer.render(scene(12.0), display).sixel_patch.is_none());
}
