use std::{
    borrow::Cow,
    fmt::Write as _,
    io::{self, IsTerminal, Write},
    sync::{
        Arc,
        mpsc::{self, Receiver, Sender},
    },
    thread,
    time::{Duration, Instant},
};

use crossterm::{
    event::{self, Event, KeyCode, KeyEvent, KeyEventKind, KeyModifiers},
    terminal,
};

use crate::{
    data::{
        self, Bulletin, INTENSITIES, Level, LiveQuery, LiveUpdate, Provider, Report, Result,
        ServerClock, Source, TsunamiStatus,
    },
    eew,
    graphics::{self, Capabilities, Image, KITTY_COMMAND, Map, MapMode},
    map::{self, EewLayer, Layer, View},
    release::{self, Browser, Release},
    screen::{
        self, AboutInfo, Display, FeedStatus, Frame, HelpTopic, History, MIN_SPLIT_WIDTH,
        MenuNotice, Overlay, QuakeNotices, Renderer, Scene,
    },
    settings::{DEFAULT_HISTORY_ROWS, EewSound, ForecastMinimum, Settings, StationGrouping},
    sound::{Cue, Player},
};

mod demo;
mod examples;
mod settings_menu;
mod tsunami_tab;

use demo::DemoState;
use settings_menu::SettingsMenu;
use tsunami_tab::TsunamiTab;

pub fn tty() -> bool {
    io::stdout().is_terminal() && std::env::var("TERM").as_deref() != Ok("dumb")
}

pub fn ansi() -> bool {
    #[cfg(windows)]
    {
        tty() && crossterm::ansi_support::supports_ansi()
    }
    #[cfg(not(windows))]
    {
        tty()
    }
}

pub fn display(colors: bool, map: Map) -> Display {
    let (columns, rows) = terminal::size().unwrap_or((88, 29));
    // Windows Terminal uses virtual Sixel pixels. Other terminals can change
    // their pixel size per cell when the font size changes.
    #[cfg(unix)]
    let map = match map {
        Map::Image(Image::Sixel(cell)) => {
            Map::Image(Image::Sixel(graphics::terminal_cell().unwrap_or(cell)))
        }
        _ => map,
    };
    Display {
        columns: usize::from(columns),
        rows: usize::from(rows),
        colors,
        map,
    }
}

// Keep the exact bytes last sent to this terminal. Never erase a Sixel
// placeholder when updating a sidebar on the same row.
#[derive(Default)]
struct SixelFrame {
    row: usize,
    col: usize,
    size: Option<(usize, usize)>,
    graphic: String,
    text: String,
}

impl SixelFrame {
    fn remember(&mut self, frame: &Frame) {
        self.row = frame.map_row;
        self.col = frame.map_col;
        self.size = frame.sixel_size;
        self.graphic.clone_from(&frame.graphic);
        self.text.clone_from(&frame.text);
    }

    fn text_update(&self, frame: &Frame, out: &mut String) -> bool {
        let Some((width, height)) = self.size else {
            return false;
        };
        if self.size != frame.sixel_size
            || self.row != frame.map_row
            || self.col != frame.map_col
            || (self.graphic != frame.graphic
                && !frame.sixel_patch.as_ref().is_some_and(|patch| {
                    patch.base == self.graphic && patch.graphic.len() < frame.graphic.len()
                }))
        {
            return false;
        }
        let mut old = self.text.split('\n');
        for (index, line) in frame.text.split('\n').enumerate() {
            let Some(previous) = old.next() else {
                return false;
            };
            if line == previous {
                continue;
            }
            let row = index + 1;
            let (col, suffix) = if (self.row..self.row + height).contains(&row) {
                // Both renderers emit an optional left border, then one
                // ASCII space per map column. The border may contain SGR.
                let Some(start) = line.find(' ') else {
                    return false;
                };
                let end = start + width;
                let Some(prefix) = line.get(..end) else {
                    return false;
                };
                if !prefix.as_bytes()[start..].iter().all(|&b| b == b' ')
                    || !previous.starts_with(prefix)
                {
                    return false;
                }
                (self.col + width, &line[end..])
            } else {
                (1, line)
            };
            write!(out, "\x1b[{row};{col}H{suffix}\x1b[K").unwrap();
        }
        old.next().is_none()
    }
}

pub struct Console {
    output: String,
    quit_confirmation: QuitConfirmation,
    sixel: Option<SixelFrame>,
    kitty_visible: bool,
    #[cfg(windows)]
    previous_title: Option<Vec<u16>>,
}

impl Console {
    pub fn enter() -> Result<Self> {
        if !io::stdin().is_terminal() || !ansi() {
            return Err(
                "TUI は対話端末で起動してください。出力だけなら latest、eew、replay が使えます。"
                    .into(),
            );
        }
        terminal::enable_raw_mode()?;
        let console = Self {
            output: String::with_capacity(32768),
            quit_confirmation: QuitConfirmation::default(),
            sixel: None,
            kitty_visible: false,
            #[cfg(windows)]
            previous_title: set_console_title(),
        };
        let mut out = io::stdout().lock();
        // The alternate buffer otherwise turns the wheel into arrow-key presses.
        out.write_all(b"\x1b[?1049h\x1b[?1007l\x1b[?25l\x1b[2J")?;
        out.flush()?;
        Ok(console)
    }

    pub fn paint(&mut self, frame: &Frame) -> io::Result<()> {
        self.paint_layers(frame, None)
    }

    pub fn sound_settings(
        &mut self,
        colors: bool,
        player: &mut Player,
    ) -> Result<Option<Settings>> {
        choose_sound(self, colors, &mut SettingsMenu::load(), player)
    }

    fn paint_layers(&mut self, frame: &Frame, overlay: Option<&Overlay>) -> io::Result<()> {
        self.compose(frame, overlay);
        let mut output = io::stdout().lock();
        output.write_all(self.output.as_bytes())?;
        output.flush()
    }

    fn compose(&mut self, frame: &Frame, overlay: Option<&Overlay>) {
        self.output.clear();
        self.output.push_str("\x1b[?2026h");
        let start = self.output.len();
        if overlay.is_none()
            && let Some(last) = &mut self.sixel
        {
            if last.text_update(frame, &mut self.output) {
                if last.graphic != frame.graphic
                    && let Some(patch) = &frame.sixel_patch
                {
                    write!(
                        self.output,
                        "\x1b[{};{}H\x1b[?80l{}",
                        frame.map_row + patch.row,
                        frame.map_col + patch.col,
                        patch.graphic
                    )
                    .unwrap();
                    last.graphic.clone_from(&frame.graphic);
                }
                last.text.clone_from(&frame.text);
                self.output.push_str("\x1b[?2026l");
                return;
            }
            // A layout change can be detected partway through the diff.
            self.output.truncate(start);
        }
        let id = std::process::id();
        if self.kitty_visible {
            write!(self.output, "{KITTY_COMMAND}a=d,d=I,i={id},q=2\x1b\\").unwrap();
            self.kitty_visible = false;
        }
        let sixel = !frame.graphic.is_empty() && !frame.graphic.starts_with(KITTY_COMMAND);
        if self.sixel.is_some() || sixel {
            self.output.push_str("\x1b[2J");
        }
        if sixel {
            let last = self.sixel.get_or_insert_with(SixelFrame::default);
            last.remember(frame);
            if overlay.is_some() {
                last.size = None;
            }
        } else {
            self.sixel = None;
        }
        self.output.push_str("\x1b[H");
        if let Some(overlay) = overlay {
            if overlay.colors {
                map::rgb(&mut self.output, (102, 115, 122), false);
            } else {
                self.output.push_str("\x1b[2m");
            }
        }
        for (i, line) in frame.text.split('\n').enumerate() {
            if i > 0 {
                self.output.push_str("\x1b[K\r\n");
            }
            self.output.push_str(line);
        }
        self.output.push_str("\x1b[K\x1b[J");
        if overlay.is_some() {
            self.output.push_str("\x1b[0m");
        }
        if !frame.graphic.is_empty() {
            write!(self.output, "\x1b[{};{}H", frame.map_row, frame.map_col).unwrap();
            if let Some(command) = frame.graphic.strip_prefix(KITTY_COMMAND) {
                write!(self.output, "{KITTY_COMMAND}i={id},{command}").unwrap();
                self.kitty_visible = true;
            } else {
                self.output.push_str("\x1b[?80l");
                self.output.push_str(&frame.graphic);
            }
        }
        if let Some(overlay) = overlay {
            for (index, line) in overlay.lines.iter().enumerate() {
                let row = overlay.row + index;
                write!(self.output, "\x1b[{row};{}H{line}", overlay.column).unwrap();
            }
        }
        self.output.push_str("\x1b[?2026l");
    }
}

fn choose_map(
    console: &mut Console,
    colors: bool,
    capabilities: &Capabilities,
) -> Result<Option<Map>> {
    let options: Vec<_> = capabilities
        .images()
        .map(Map::Image)
        .chain([Map::Braille])
        .collect();
    let mut selected = 0;
    loop {
        let view = display(colors, Map::Braille);
        let overlay = console
            .quit_confirmation
            .open
            .then(|| screen::quit_confirmation(view));
        let mut background = view;
        if overlay.is_some() {
            background.colors = false;
        }
        let frame = screen::map_picker(&options, selected, background);
        console.paint_layers(&frame, overlay.as_ref())?;

        match event::read()? {
            Event::Key(key) if key.kind != KeyEventKind::Release => {
                match console.quit_confirmation.handle(key) {
                    QuitAction::Exit => return Ok(None),
                    QuitAction::Redraw | QuitAction::Block => continue,
                    QuitAction::Pass => {}
                }
                if key.code == KeyCode::Esc {
                    return Ok(None);
                }
                match key.code {
                    KeyCode::Up => selected = selected.saturating_sub(1),
                    KeyCode::Down => selected = (selected + 1).min(options.len() - 1),
                    KeyCode::Enter => return Ok(Some(options[selected])),
                    KeyCode::Char(digit @ '1'..='3') => {
                        if let Some(&map) = options.get((digit as u8 - b'1') as usize) {
                            return Ok(Some(map));
                        }
                    }
                    _ => {}
                }
            }
            _ => {}
        }
    }
}

fn choose_sound(
    console: &mut Console,
    colors: bool,
    settings: &mut SettingsMenu,
    player: &mut Player,
) -> Result<Option<Settings>> {
    if settings.saved.eew_sound.is_some() {
        return Ok(Some(settings.saved));
    }
    let modes: Vec<_> = EewSound::ALL
        .into_iter()
        .filter(|mode| mode.supported(settings.embedded_sound_available))
        .collect();
    let mut selected = 0usize;
    let mut minimum = 0usize;
    let mut save_failed = false;
    loop {
        let mode = modes[selected];
        let bell = mode.uses_bell() || !settings.embedded_sound_available;
        let mut view = display(colors, Map::Braille);
        let overlay = console
            .quit_confirmation
            .open
            .then(|| screen::quit_confirmation(view));
        if overlay.is_some() {
            view.colors = false;
        }
        console.paint_layers(
            &screen::sound_picker(
                &modes,
                selected,
                ForecastMinimum::ALL[minimum],
                save_failed,
                bell,
                view,
            ),
            overlay.as_ref(),
        )?;

        let Event::Key(key) = event::read()? else {
            continue;
        };
        if key.kind == KeyEventKind::Release {
            continue;
        }
        match console.quit_confirmation.handle(key) {
            QuitAction::Exit => return Ok(None),
            QuitAction::Redraw | QuitAction::Block => continue,
            QuitAction::Pass => {}
        }
        match key.code {
            KeyCode::Up => selected = selected.saturating_sub(1),
            KeyCode::Down => selected = (selected + 1).min(modes.len() - 1),
            KeyCode::Char(digit @ '1'..='5') if (digit as usize - '1' as usize) < modes.len() => {
                selected = digit as usize - '1' as usize;
            }
            KeyCode::Left if mode.plays(Cue::Forecast) => {
                minimum = minimum.saturating_sub(1);
            }
            KeyCode::Right if mode.plays(Cue::Forecast) => {
                minimum = (minimum + 1).min(ForecastMinimum::ALL.len() - 1);
            }
            KeyCode::Char('f' | 'F') => player.preview(Cue::Forecast, bell),
            KeyCode::Char('t' | 'T') => player.preview(Cue::Warning, bell),
            KeyCode::Enter => {
                if settings.save_sound(mode, ForecastMinimum::ALL[minimum]) {
                    return Ok(Some(settings.saved));
                }
                save_failed = true;
            }
            KeyCode::Esc if save_failed => {
                settings.notice = Some((
                    "通知音の設定を保存できなかったため、今回はオフで開始しました",
                    true,
                ));
                return Ok(Some(settings.saved));
            }
            _ => {}
        }
    }
}

pub fn write_inline(out: &mut impl Write, frame: &Frame) -> io::Result<()> {
    if frame.graphic.is_empty() {
        return writeln!(out, "{}", frame.text);
    }

    // Print the rows first so the frame can start anywhere in the scrollback.
    // Paint its map over the placeholder and restore the prompt's position.
    let back = frame.text.split('\n').count() - (frame.map_row - 1);
    out.write_all(b"\x1b[?2026h")?;
    for line in frame.text.split('\n') {
        write!(out, "{line}\r\n")?;
    }
    let sixel_mode = if frame.graphic.starts_with(KITTY_COMMAND) {
        ""
    } else {
        "\x1b[?80l"
    };
    write!(out, "\x1b7\x1b[{back}A\r")?;
    if frame.map_col > 1 {
        write!(out, "\x1b[{}C", frame.map_col - 1)?;
    }
    write!(out, "{sixel_mode}{}\x1b8\x1b[?2026l", frame.graphic)
}

#[cfg(test)]
mod tests;

#[cfg(windows)]
fn set_console_title() -> Option<Vec<u16>> {
    use windows_sys::Win32::{
        Foundation::{GetLastError, SetLastError},
        System::Console::{GetConsoleTitleW, SetConsoleTitleW},
    };

    let mut previous = vec![0; 32768];
    let title: Vec<_> = screen::APP_NAME.encode_utf16().chain([0]).collect();
    // Both buffers are writable or null-terminated as required by the console APIs.
    unsafe {
        SetLastError(0);
        let len = GetConsoleTitleW(previous.as_mut_ptr(), previous.len() as u32) as usize;
        if len >= previous.len() || (len == 0 && GetLastError() != 0) {
            return None;
        }
        previous.truncate(len + 1);
        previous[len] = 0;
        (SetConsoleTitleW(title.as_ptr()) != 0).then_some(previous)
    }
}

impl Drop for Console {
    fn drop(&mut self) {
        let mut out = io::stdout().lock();
        if self.kitty_visible {
            let id = std::process::id();
            let _ = write!(out, "{KITTY_COMMAND}a=d,d=I,i={id},q=2\x1b\\");
        }
        let _ = out.write_all(b"\x1b[0m\x1b[?2026l\x1b[?25h\x1b[?1049l\x1b[?1007h");
        let _ = out.flush();
        let _ = terminal::disable_raw_mode();
        #[cfg(windows)]
        if let Some(title) = &self.previous_title {
            // The saved title includes a trailing null.
            unsafe { windows_sys::Win32::System::Console::SetConsoleTitleW(title.as_ptr()) };
        }
    }
}

fn ctrl_c(key: KeyEvent) -> bool {
    matches!(key.code, KeyCode::Char('c' | 'C')) && key.modifiers.contains(KeyModifiers::CONTROL)
}

fn quit_key(key: KeyEvent) -> bool {
    matches!(key.code, KeyCode::Char('q' | 'Q'))
}

#[derive(Debug, PartialEq, Eq)]
enum QuitAction {
    Pass,
    Block,
    Redraw,
    Exit,
}

#[derive(Default)]
struct QuitConfirmation {
    open: bool,
}

impl QuitConfirmation {
    fn handle(&mut self, key: KeyEvent) -> QuitAction {
        if ctrl_c(key) {
            return QuitAction::Exit;
        }
        if self.open {
            return match key.code {
                KeyCode::Char('y' | 'Y') if key.kind == KeyEventKind::Press => QuitAction::Exit,
                KeyCode::Char('n' | 'N') | KeyCode::Esc => {
                    self.open = false;
                    QuitAction::Redraw
                }
                _ => QuitAction::Block,
            };
        }
        if quit_key(key) {
            self.open = true;
            QuitAction::Redraw
        } else {
            QuitAction::Pass
        }
    }
}

pub fn wait_or_quit(delay: Duration) -> Result<bool> {
    let deadline = Instant::now() + delay;
    loop {
        let left = deadline.saturating_duration_since(Instant::now());
        if left.is_zero() || !event::poll(left)? {
            return Ok(false);
        }
        if let Event::Key(key) = event::read()?
            && key.kind != KeyEventKind::Release
            && (quit_key(key) || ctrl_c(key))
        {
            return Ok(true);
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Tab {
    Quake,
    Eew,
    Tsunami,
    Settings,
    About,
    Demo,
}

impl Tab {
    const MENU: [Self; 5] = [
        Self::Quake,
        Self::Eew,
        Self::Tsunami,
        Self::Settings,
        Self::About,
    ];
    const COUNT: usize = Self::Demo as usize + 1;

    fn menu_tab(self) -> Self {
        if self == Self::Demo {
            Self::Settings
        } else {
            self
        }
    }

    fn cycle(self, backwards: bool) -> Self {
        let step = if backwards { Self::MENU.len() - 1 } else { 1 };
        Self::MENU[(self.menu_tab().index() + step) % Self::MENU.len()]
    }
    fn index(self) -> usize {
        self as usize
    }
    fn label(self) -> &'static str {
        match self {
            Self::Quake => "地震",
            Self::Eew => "EEW",
            Self::Tsunami => "津波",
            Self::Demo => "デモ",
            Self::About => "アプリ情報",
            Self::Settings => "設定",
        }
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Page {
    Map,
    Text,
    List,
}

enum Reply {
    Details(Result<Arc<[Report]>>),
    Live(LiveUpdate),
    SnapshotComplete,
    UpdateAvailable(Release),
    ReleasePageOpened(bool),
}

struct DetailsState {
    reports: Arc<[Report]>,
    next: Instant,
    requested: bool,
    pending: bool,
    error: Option<String>,
}

impl DetailsState {
    fn new(now: Instant) -> Self {
        Self {
            reports: Arc::default(),
            next: now,
            requested: true,
            pending: false,
            error: None,
        }
    }
}

pub struct App {
    client: Arc<dyn Source>,
    send: Sender<Reply>,
    incoming: Receiver<Reply>,
    tab: Tab,
    page: Page,
    help_scroll: Option<usize>,
    selection: [usize; Tab::COUNT],
    scroll: usize,
    reading_start: usize,
    reading_limit: usize,
    pub view: View,
    eew_layer: EewLayer,
    layer: Layer,
    station_grouping: StationGrouping,
    history_rows: usize,
    reports: Arc<[Report]>,
    list: Arc<[Report]>,
    details: DetailsState,
    queries: Option<Sender<LiveQuery>>,
    manual_refresh_at: Option<Instant>,
    provider: Provider,
    connected: Option<bool>,
    last_feed_update: Option<ServerClock>,
    warning_seconds: Option<u64>,
    live_wavefront: Option<map::Wavefront>,
    connection_error: Option<String>,
    history_error: Option<String>,
    eew: eew::State,
    eew_selection: Option<String>,
    auto_select_eew: bool,
    tsunami: TsunamiTab,
    demo: DemoState,
    examples: examples::Examples,
    release: Option<Release>,
}

impl App {
    fn new(client: impl Source + 'static, delay: Duration, national: bool) -> Self {
        let (send, incoming) = mpsc::channel();
        let now = Instant::now();
        Self {
            client: Arc::new(client),
            send,
            incoming,
            tab: Tab::Quake,
            page: Page::Map,
            help_scroll: None,
            selection: [0; Tab::COUNT],
            scroll: 0,
            reading_start: 0,
            reading_limit: 0,
            view: View::new(national),
            eew_layer: EewLayer::default(),
            layer: Layer::default(),
            station_grouping: StationGrouping::default(),
            history_rows: DEFAULT_HISTORY_ROWS,
            reports: Arc::default(),
            list: Arc::default(),
            details: DetailsState::new(now),
            queries: None,
            manual_refresh_at: None,
            provider: Provider::Wolfx,
            connected: None,
            last_feed_update: None,
            warning_seconds: None,
            live_wavefront: None,
            connection_error: None,
            history_error: None,
            eew: eew::State::default(),
            eew_selection: None,
            auto_select_eew: false,
            tsunami: TsunamiTab::default(),
            demo: DemoState::new(delay),
            examples: examples::Examples::default(),
            release: None,
        }
    }

    pub fn start(client: impl Source + 'static, delay: Duration, national: bool) -> Self {
        let mut app = Self::new(client, delay, national);
        let (send_queries, queries) = mpsc::channel();
        app.queries = Some(send_queries);
        let send = app.send.clone();
        let client = Arc::clone(&app.client);
        thread::spawn(move || {
            client.stream(queries, &mut |update| {
                send.send(Reply::Live(update)).is_ok()
            });
        });
        app
    }

    fn check_for_update(&self) {
        let send = self.send.clone();
        let _ = thread::Builder::new().spawn(move || {
            if let Some(release) = Release::check() {
                let _ = send.send(Reply::UpdateAvailable(release));
            }
        });
    }

    fn open_release_page(&mut self) -> bool {
        let Some(release) = &mut self.release else {
            return false;
        };
        if release.browser == Browser::Opening {
            return false;
        }
        let url = release.url();
        let send = self.send.clone();
        release.browser = if thread::Builder::new()
            .spawn(move || {
                let _ = send.send(Reply::ReleasePageOpened(release::open_in_browser(&url)));
            })
            .is_ok()
        {
            Browser::Opening
        } else {
            Browser::Failed
        };
        true
    }

    pub fn newest(&self) -> Option<&Bulletin> {
        self.eew
            .latest_report()
            .or_else(|| self.reports.first().map(|report| &report.bulletin))
    }

    pub fn live_status(&self) -> &str {
        match self.connected {
            Some(false) => self.connection_error.as_deref().unwrap_or("再接続中…"),
            None => "Wolfx 接続中…",
            _ if self.eew.active().is_none() && self.eew.notice().is_some() => {
                self.eew.notice().unwrap()
            }
            _ if self.provider == Provider::P2p => self
                .history_error
                .as_deref()
                .unwrap_or("P2P地震情報（予備）"),
            _ => self.details.error.as_deref().unwrap_or("Wolfx"),
        }
    }

    pub fn take_eew_sound(&mut self) -> Option<Cue> {
        self.eew.take_sound().max(self.demo.sound.take())
    }

    pub fn set_forecast_minimum(&mut self, minimum: ForecastMinimum) {
        self.eew.forecast_minimum = minimum;
    }

    fn len(&self) -> usize {
        match self.tab {
            Tab::Quake => self.reports.len(),
            Tab::Eew => self.eew.reports().count(),
            Tab::Tsunami | Tab::About | Tab::Settings => 0,
            Tab::Demo => self.demo.frames.len(),
        }
    }

    fn eew_index(&self) -> usize {
        self.eew_selection
            .as_deref()
            .and_then(|id| {
                self.eew
                    .reports()
                    .position(|report| report.eew_event_id.as_deref() == Some(id))
            })
            .unwrap_or_else(|| self.eew.reports().count().saturating_sub(1))
    }

    fn selected_eew(&self) -> Option<&Bulletin> {
        match self.eew_selection.as_deref() {
            Some(id) => self
                .eew
                .reports()
                .find(|report| report.eew_event_id.as_deref() == Some(id))
                .or_else(|| self.eew.active()),
            None => self.eew.active(),
        }
    }

    fn eew_warning_seconds(&self, now: Instant) -> Option<u64> {
        let id = self.selected_eew()?.eew_event_id.as_deref()?;
        self.eew.warning_seconds(id, now)
    }

    fn change_tab(&mut self, next: Tab) {
        if self.tab != next {
            self.view.reset();
            if self.tab == Tab::Demo || next == Tab::Demo {
                self.demo.next = None;
            }
            if next == Tab::Demo {
                self.selection[next.index()] = 0;
            }
        }
        self.tab = next;
        self.page = Page::Map;
        self.scroll = 0;
    }

    fn map_view_mut(&mut self) -> &mut View {
        if self.tab == Tab::Tsunami {
            &mut self.tsunami.view
        } else {
            &mut self.view
        }
    }

    fn select(&mut self, key: KeyCode, width: usize, now: Instant) -> bool {
        let help_key = matches!(key, KeyCode::Char('h' | 'H' | 'ｈ' | 'Ｈ' | '?' | '？'));
        if let Some(scroll) = &mut self.help_scroll {
            match key {
                _ if help_key || key == KeyCode::Esc => self.help_scroll = None,
                KeyCode::Up => *scroll = scroll.saturating_sub(1),
                KeyCode::Down => *scroll = scroll.saturating_add(1),
                KeyCode::Home => *scroll = 0,
                KeyCode::End => *scroll = usize::MAX,
                _ => return false,
            }
            return true;
        }
        if help_key {
            self.help_scroll = Some(0);
            return true;
        }
        // Windows IMEs may commit a full-width plus. Numpad plus arrives as '+'.
        let key = match key {
            KeyCode::Char('＋') => KeyCode::Char('+'),
            KeyCode::Char('－' | '−') => KeyCode::Char('-'),
            KeyCode::Char(c) => KeyCode::Char(c.to_ascii_lowercase()),
            other => other,
        };
        if self.examples.open {
            return match self.examples.handle(key) {
                examples::Action::None => false,
                examples::Action::Redraw => true,
                examples::Action::Replay => {
                    self.change_tab(Tab::Demo);
                    true
                }
            };
        }
        match key {
            KeyCode::Char(digit @ '1'..='5') => {
                self.change_tab(Tab::MENU[(digit as u8 - b'1') as usize]);
            }
            KeyCode::Tab | KeyCode::BackTab => {
                self.change_tab(self.tab.cycle(key == KeyCode::BackTab));
            }
            KeyCode::Esc if self.tab == Tab::Demo && self.page == Page::Map => {
                self.change_tab(Tab::Settings);
                self.examples.open();
            }
            KeyCode::Enter if self.tab == Tab::About => return self.open_release_page(),
            KeyCode::Esc if self.tab == Tab::About => self.change_tab(Tab::Quake),
            KeyCode::Up if self.tab == Tab::About => self.scroll = self.scroll.saturating_sub(1),
            KeyCode::Down if self.tab == Tab::About => self.scroll = self.scroll.saturating_add(1),
            KeyCode::Home if self.tab == Tab::About => self.scroll = 0,
            KeyCode::End if self.tab == Tab::About => self.scroll = usize::MAX,
            _ if matches!(self.tab, Tab::About | Tab::Settings) => return false,
            KeyCode::Char('b') | KeyCode::Esc | KeyCode::Backspace => {
                self.page = if self.tab == Tab::Quake
                    && width < MIN_SPLIT_WIDTH
                    && self.page == Page::Map
                {
                    Page::List
                } else {
                    Page::Map
                };
            }
            KeyCode::Enter if self.tab == Tab::Quake && self.len() > 0 => {
                self.page = Page::Map;
                self.view = View::new(false);
            }
            KeyCode::Char('i') if self.len() > 0 => {
                self.page = if self.page == Page::Text {
                    Page::Map
                } else {
                    Page::Text
                };
                self.scroll = 0;
            }
            KeyCode::Char('v')
                if self.page == Page::Map
                    && matches!(self.tab, Tab::Eew | Tab::Demo)
                    && self
                        .current()
                        .is_some_and(|(report, _)| report.eew && !report.eew_cancelled) =>
            {
                self.eew_layer = self.eew_layer.other();
            }
            KeyCode::Char('v')
                if self.page != Page::List
                    && self
                        .current()
                        .is_some_and(|(report, _)| report.has_observations()) =>
            {
                self.layer = self.layer.other();
                self.scroll = 0;
                self.reading_start = 0;
            }
            KeyCode::Left | KeyCode::Right
                if self.tab == Tab::Quake && self.page == Page::Map && width >= MIN_SPLIT_WIDTH =>
            {
                let direction = if key == KeyCode::Left { -1 } else { 1 };
                let next = self
                    .reading_start
                    .saturating_add_signed(direction)
                    .min(self.reading_limit);
                if next == self.reading_start {
                    return false;
                }
                self.reading_start = next;
            }
            KeyCode::Up | KeyCode::Down => {
                let direction = if key == KeyCode::Up { -1 } else { 1 };
                if self.page == Page::Text
                    || self.tab == Tab::Tsunami
                    || (self.tab == Tab::Eew && self.len() == 0)
                {
                    self.scroll = self.scroll.saturating_add_signed(direction);
                } else if self.tab == Tab::Eew {
                    let limit = self.len().saturating_sub(1);
                    let current = self.eew_index();
                    let next = current.saturating_add_signed(direction).min(limit);
                    if next == current {
                        return false;
                    }
                    self.eew_selection = if next == limit {
                        None
                    } else {
                        self.eew
                            .reports()
                            .nth(next)
                            .and_then(|report| report.eew_event_id.clone())
                    };
                    self.view.reset();
                    self.scroll = 0;
                    self.warning_seconds = self.eew_warning_seconds(now);
                } else {
                    let limit = self.len().saturating_sub(1);
                    let selected = &mut self.selection[self.tab.index()];
                    let next = selected.saturating_add_signed(direction).min(limit);
                    if *selected != next {
                        if self.tab == Tab::Demo {
                            self.demo
                                .announce(Some(*selected), next, self.eew.forecast_minimum);
                        }
                        *selected = next;
                        self.reading_start = 0;
                        if !self.view.national {
                            self.view.reset();
                        }
                    }
                    self.demo.next = None;
                }
            }
            KeyCode::Char(' ') if self.tab == Tab::Demo => {
                self.page = Page::Map;
                if self.demo.next.take().is_none() {
                    let selected = &mut self.selection[self.tab.index()];
                    if *selected + 1 == self.demo.frames.len() {
                        *selected = 0;
                    }
                    self.demo
                        .announce(None, *selected, self.eew.forecast_minimum);
                    self.demo.next = Some(now + self.demo.delay);
                }
            }
            KeyCode::Char('r') if self.tab == Tab::Demo => {
                self.demo = DemoState::new(self.demo.delay);
                self.selection[self.tab.index()] = 0;
                self.page = Page::Map;
                self.scroll = 0;
                self.view.reset();
            }
            KeyCode::Left | KeyCode::Right | KeyCode::Char('f') if self.tab == Tab::Demo => {
                let index = self.selection[self.tab.index()];
                let bulletin = &mut self.demo.frames[index];
                if !bulletin.eew || self.page != Page::Map {
                    return false;
                }
                self.demo.next = None;
                if key == KeyCode::Char('f') {
                    let previous = if bulletin.warning { "警報" } else { "予報" };
                    let next = if bulletin.warning { "予報" } else { "警報" };
                    bulletin.label = bulletin.label.replacen(previous, next, 1);
                    bulletin.warning = !bulletin.warning;
                    if bulletin.warning && !bulletin.eew_cancelled {
                        self.demo.sound = Some(Cue::Warning);
                    }
                    std::mem::swap(
                        &mut bulletin.warning_areas,
                        &mut self.demo.hidden_areas[index],
                    );
                } else {
                    let current = bulletin
                        .maximum
                        .as_ref()
                        .and_then(Level::index)
                        .unwrap_or(0);
                    let direction = if key == KeyCode::Left { -1 } else { 1 };
                    let next =
                        (i16::from(current) + direction).rem_euclid(INTENSITIES.len() as i16);
                    data::set_demo_intensity(bulletin, next as u8);
                }
            }
            KeyCode::Char('r') if matches!(self.tab, Tab::Quake | Tab::Tsunami) => {
                if self.manual_refresh_at.is_some_and(|at| {
                    now.saturating_duration_since(at) < data::shared::MANUAL_REFRESH_INTERVAL
                }) {
                    return false;
                }
                let query = match self.tab {
                    Tab::Tsunami => LiveQuery::Tsunami,
                    _ => LiveQuery::Quakes,
                };
                if self
                    .queries
                    .as_ref()
                    .is_some_and(|sender| sender.send(query).is_ok())
                {
                    self.manual_refresh_at = Some(now);
                }
            }
            _ => return map_key(self.map_view_mut(), key),
        }
        true
    }

    fn set_reports(&mut self, reports: Arc<[Report]>) {
        let previous = self.reports.get(self.selection[0]);
        self.selection[0] =
            keep_selection(&self.reports, &reports, self.selection[0], |item| &item.id);
        let next = reports.get(self.selection[0]);
        if previous.map(|item| &item.id) != next.map(|item| &item.id) {
            self.reading_start = 0;
            if self.tab == Tab::Quake {
                self.scroll = 0;
                if !self.view.national {
                    self.view.reset();
                }
            }
        }
        self.reports = reports;
    }

    pub fn update(&mut self, now: Instant) -> bool {
        let mut changed = self.examples.poll();
        let mut reports_changed = false;
        let mut eew_changed = false;
        let previous_eew = if self.tab == Tab::Eew {
            self.selected_eew()
                .and_then(|report| report.eew_event_id.clone())
        } else {
            None
        };
        let mut snapshot = std::collections::VecDeque::new();
        while let Some(message) = snapshot
            .pop_front()
            .or_else(|| self.incoming.try_recv().ok())
        {
            match message {
                Reply::UpdateAvailable(release) => {
                    self.release = Some(release);
                    changed = true;
                }
                Reply::ReleasePageOpened(opened) => {
                    if let Some(release) = &mut self.release {
                        release.browser = if opened {
                            Browser::Ready
                        } else {
                            Browser::Failed
                        };
                        changed |= self.tab == Tab::About;
                    }
                }
                Reply::Details(result) => {
                    self.details.pending = false;
                    let result = result.map_err(|error| error.to_string());
                    let error = result.as_ref().err();
                    changed |= self.details.error.as_ref() != error;
                    self.details.error = error.cloned();
                    if let Ok(details) = result
                        && !Arc::ptr_eq(&self.details.reports, &details)
                    {
                        self.details.reports = details;
                        reports_changed = true;
                    }
                }
                Reply::Live(LiveUpdate::Connection(provider, error)) => {
                    let connected = error.is_none();
                    if self.provider != provider || self.connected != Some(connected) {
                        self.tsunami.received = false;
                    }
                    if self.provider != provider {
                        self.provider = provider;
                        self.last_feed_update = None;
                        self.list = Arc::default();
                        self.eew.switch_source();
                        self.history_error = None;
                        self.tsunami.error = None;
                        self.details.requested = provider == Provider::Wolfx;
                        self.details.next = now;
                        if provider == Provider::P2p {
                            self.tsunami.state.reference = None;
                        }
                        changed = true;
                    } else if !connected {
                        self.eew.disconnect();
                    }
                    changed |= self.connected != Some(connected) || self.connection_error != error;
                    self.connected = Some(connected);
                    self.connection_error = error;
                }
                Reply::Live(LiveUpdate::Clock(provider, clock)) => {
                    if provider == self.provider {
                        let minute = |sample: ServerClock| sample.utc.timestamp().div_euclid(60);
                        changed |= self.last_feed_update.map(minute) != Some(minute(clock));
                        self.last_feed_update = Some(clock);
                        eew_changed |= self.eew.sync(clock, now);
                    }
                    if provider == Provider::Wolfx {
                        self.tsunami.state.sync_wolfx(clock, now);
                    }
                }
                Reply::Live(LiveUpdate::Eew(report)) => {
                    eew_changed |= self.eew.receive(report, now)
                }
                Reply::Live(LiveUpdate::EewInvalid(reason)) => changed |= self.eew.invalid(&reason),
                Reply::Live(LiveUpdate::Snapshot(updates)) => {
                    snapshot.extend(updates.into_iter().map(Reply::Live));
                    snapshot.push_back(Reply::SnapshotComplete);
                }
                Reply::SnapshotComplete => {
                    self.eew.take_sound();
                    self.eew.take_focus();
                }
                Reply::Live(LiveUpdate::ManualQuakeRefresh) => {
                    self.details.next = now;
                    self.details.requested = true;
                }
                Reply::Live(LiveUpdate::Quakes(list)) => {
                    self.list = list;
                    self.history_error = None;
                    reports_changed = true;
                    if self.provider == Provider::Wolfx {
                        self.details.requested = true;
                        self.details.next = self.details.next.min(now + Duration::from_secs(1));
                    }
                }
                Reply::Live(LiveUpdate::HistoryInvalid(error)) => {
                    self.history_error = Some(format!("P2P 履歴取得失敗 · {error}"));
                    changed |= self.tab == Tab::Quake;
                }
                Reply::Live(LiveUpdate::Tsunami(report)) => {
                    self.tsunami.received |= report.provider == self.provider;
                    self.tsunami.state.receive(report, now);
                    self.tsunami.error = None;
                    if self.tab == Tab::Tsunami {
                        self.scroll = 0;
                    }
                    changed = true;
                }
                Reply::Live(LiveUpdate::TsunamiInvalid(error)) => {
                    self.tsunami.error = Some(error);
                    changed = true;
                }
            }
        }
        if reports_changed {
            let reports = if self.provider == Provider::Wolfx {
                data::merge_reports(&self.list, &self.details.reports)
            } else {
                Arc::clone(&self.list)
            };
            if !reports.is_empty() {
                self.set_reports(reports);
            }
            changed |= self.tab == Tab::Quake;
        }
        let expired = self.eew.expire(now);
        if expired
            && let Some(id) = self.eew_selection.as_deref()
            && !self
                .eew
                .reports()
                .any(|report| report.eew_event_id.as_deref() == Some(id))
        {
            self.eew_selection = None;
        }
        if let Some(id) = self.eew.take_focus()
            && self.auto_select_eew
        {
            self.help_scroll = None;
            self.examples.open = false;
            self.eew_selection = Some(id);
            if self.tab != Tab::Eew {
                self.change_tab(Tab::Eew);
            }
            changed = true;
        }
        if self.tab == Tab::Eew && (eew_changed || expired) {
            let selected = self
                .selected_eew()
                .and_then(|report| report.eew_event_id.as_deref());
            if previous_eew.as_deref() != selected {
                self.scroll = 0;
                self.page = Page::Map;
                self.view.reset();
            }
        }
        changed |= eew_changed || expired;
        changed |= self.tsunami.state.update(now);
        let warning_seconds = self.eew_warning_seconds(now);
        changed |= self.tab == Tab::Eew && self.warning_seconds != warning_seconds;
        self.warning_seconds = warning_seconds;

        if self.provider == Provider::Wolfx
            && !self.details.pending
            && (self.details.requested || self.tab == Tab::Quake)
            && now >= self.details.next
        {
            self.details.pending = true;
            self.details.requested = false;
            self.details.next = now + Duration::from_secs(60);
            let client = self.client.clone();
            let send = self.send.clone();
            thread::spawn(move || {
                let _ = send.send(Reply::Details(client.details()));
            });
        }
        if self.tab == Tab::Demo && self.demo.next.is_some_and(|at| now >= at) {
            let i = &mut self.selection[Tab::Demo.index()];
            let next = *i + 1;
            if next < self.demo.frames.len() {
                self.demo
                    .announce(Some(*i), next, self.eew.forecast_minimum);
                *i = next;
                self.demo.next = Some(now + self.demo.delay);
                changed = true;
            }
        }
        if self.tab == Tab::Demo && self.page == Page::Map {
            changed |= self.demo.tick_wave(now, self.selection[Tab::Demo.index()]);
        }
        changed
    }

    fn refresh_live_wavefront(&mut self, now: Instant) -> bool {
        let next = if self.tab == Tab::Eew
            && self.page == Page::Map
            && self.provider == Provider::Wolfx
            && self.connected == Some(true)
        {
            self.selected_eew()
                .and_then(|bulletin| self.eew.wavefront(bulletin, now))
        } else {
            None
        };
        let changed = self.live_wavefront != next;
        self.live_wavefront = next;
        changed
    }

    fn current(&self) -> Option<(Cow<'_, Bulletin>, String)> {
        let i = self.tab.index();
        let selected = self.selection[i];
        let (bulletin, banner) = match self.tab {
            Tab::Quake => self.reports.get(selected).map(|report| {
                (
                    Cow::Borrowed(&report.bulletin),
                    format!(
                        "地震 {}/{} · {}",
                        selected + 1,
                        self.reports.len(),
                        report.bulletin.provider.label()
                    ),
                )
            }),
            Tab::Eew => self.selected_eew().map(|bulletin| {
                (
                    Cow::Borrowed(bulletin),
                    format!("{} · {}", bulletin.label, bulletin.provider.label()),
                )
            }),
            Tab::Tsunami | Tab::About | Tab::Settings => return None,
            Tab::Demo => self.demo.frames.get(selected).map(|frame| {
                let progress = format!("{}/{}", selected + 1, self.demo.frames.len());
                let banner = if self.page == Page::Text || !frame.eew {
                    format!("【デモ・架空】 {progress}  {}", frame.label)
                } else {
                    progress
                };
                (Cow::Borrowed(frame), banner)
            }),
        }
        .unwrap_or_else(|| {
            let label = match (self.tab, self.connected) {
                (_, Some(false)) => "地震情報に再接続中…",
                _ if self.details.error.is_some() => "地震詳細を取得できませんでした",
                _ => "地震情報を取得中…",
            };
            (
                Cow::Owned(Bulletin {
                    label: label.into(),
                    ..Bulletin::default()
                }),
                self.tab.label().into(),
            )
        });
        let banner = if self.tab == Tab::Eew && self.connected == Some(false) {
            banner + "  再接続中…"
        } else {
            banner
        };
        Some((bulletin, banner))
    }

    fn help_topic(&self, width: usize) -> HelpTopic {
        if self.examples.open {
            return HelpTopic::Examples;
        }
        if self.page == Page::Text {
            let observations = self
                .current()
                .is_some_and(|(bulletin, _)| bulletin.has_observations());
            return HelpTopic::Details {
                tab: self.tab.label(),
                observations,
            };
        }
        match self.tab {
            Tab::Quake if self.page == Page::List => HelpTopic::QuakeList,
            Tab::Quake => HelpTopic::QuakeMap {
                narrow: width < MIN_SPLIT_WIDTH,
            },
            Tab::Eew => HelpTopic::Eew {
                active: self.eew.active().is_some(),
                overlapping: self.eew.reports().nth(1).is_some(),
            },
            Tab::Tsunami => HelpTopic::Tsunami,
            Tab::Demo => HelpTopic::Demo {
                eew: self.demo.frames[self.selection[Tab::Demo.index()]].eew,
            },
            Tab::Settings => HelpTopic::Settings,
            Tab::About => HelpTopic::About {
                update_available: self.release.is_some(),
            },
        }
    }

    fn menu_items(&self) -> [screen::MenuItem<'static>; Tab::MENU.len()] {
        Tab::MENU.map(|tab| {
            let bulletin = match tab {
                Tab::Eew => self.eew.alert(),
                _ => None,
            };
            let (label, notice) = match (tab, bulletin.filter(|bulletin| bulletin.eew)) {
                (Tab::Eew, Some(bulletin)) if bulletin.eew_cancelled => ("EEW 取消", None),
                (Tab::Eew, Some(bulletin)) if bulletin.warning => {
                    ("EEW 警報", Some(MenuNotice::Warning))
                }
                (Tab::Eew, Some(bulletin)) if bulletin.has_eew_warning() => {
                    ("EEW 警報あり", Some(MenuNotice::Warning))
                }
                (Tab::Eew, Some(_)) => ("EEW 予報", Some(MenuNotice::Forecast)),
                (Tab::About, _) if self.release.is_some() => ("アプリ情報 ↑更新", None),
                _ => (tab.label(), None),
            };
            screen::MenuItem {
                key: (b'1' + tab.index() as u8) as char,
                label,
                active: tab == self.tab.menu_tab(),
                notice,
            }
        })
    }

    fn paint(
        &mut self,
        renderer: &mut Renderer,
        console: &mut Console,
        mut display: Display,
        settings: &SettingsMenu,
        active_map: Map,
        capabilities: &Capabilities,
    ) -> Result<()> {
        if self.tab != Tab::Demo && self.live_wavefront.is_none() {
            renderer.clear_wave_cache();
        }
        if self.page == Page::List && display.width() >= MIN_SPLIT_WIDTH {
            self.page = Page::Map;
        }
        let overlay = if console.quit_confirmation.open {
            Some(screen::quit_confirmation(display))
        } else {
            self.help_scroll.map(|mut scroll| {
                let layer = screen::help(self.help_topic(display.width()), display, &mut scroll);
                self.help_scroll = Some(scroll);
                layer
            })
        };
        if overlay.is_some() {
            display.colors = false;
            // Image protocols cannot reliably place terminal text over an image.
            if matches!(display.map, Map::Image(_)) {
                display.map = Map::Braille;
            }
        }
        let mut draw = |frame: &Frame| console.paint_layers(frame, overlay.as_ref());
        if self.examples.open {
            return Ok(self.examples.draw(
                renderer,
                display,
                self.station_grouping,
                overlay.is_none(),
                draw,
            )?);
        }
        let items = self.menu_items();
        let mut menu = screen::menu_lines(&items, display);
        let feed_status = self.feed_status();
        let connection = feed_status.connection;
        screen::append_feed_status(&mut menu, feed_status, display);
        if self.tab == Tab::Settings {
            return Ok(draw(&screen::settings(
                &menu,
                &settings.rows(capabilities),
                settings.selected,
                active_map.label(),
                settings.notice,
                display,
            ))?);
        }
        if self.tab == Tab::About {
            return Ok(draw(&screen::about(
                &menu,
                display,
                &mut self.scroll,
                AboutInfo {
                    rendering: active_map,
                    capabilities,
                    connection,
                    release: self.release.as_ref(),
                },
            ))?);
        }
        if self.tab == Tab::Tsunami {
            let (status, alert, lines, notes) = self.tsunami_display();
            let mut scroll = self.scroll;
            let frame = renderer.tsunami(
                &menu,
                screen::NoticePanel {
                    title: "津波情報",
                    status,
                    alert,
                    lines: &lines,
                    notes: &notes,
                },
                self.tsunami_map_areas(),
                display,
                self.tsunami.view,
                &mut scroll,
            );
            self.scroll = scroll;
            if overlay.is_none()
                && let Some(view) = frame.map_view
            {
                self.tsunami.view = view;
            }
            return Ok(draw(frame)?);
        }
        if self.tab == Tab::Eew && self.eew.active().is_none() {
            let (status, notes) = self.idle_eew_display();
            let frame = screen::panel(
                &menu,
                screen::NoticePanel {
                    title: "緊急地震速報",
                    status,
                    alert: false,
                    lines: &[],
                    notes: &notes,
                },
                display,
                &mut self.scroll,
            );
            return Ok(draw(&frame)?);
        }
        if self.tab == Tab::Eew && self.len() > 1 {
            let reports: Vec<_> = self.eew.reports().collect();
            screen::append_eew_events(&mut menu, &reports, self.eew_index(), display);
        }
        let Some((bulletin, banner)) = self.current() else {
            return Ok(());
        };
        let cached_history = self
            .reports
            .first()
            .filter(|report| report.bulletin.provider != self.provider)
            .map(|report| format!("前回の履歴 · {}", report.bulletin.provider.label()));
        let status = if let Some(cached) = cached_history.as_deref() {
            cached
        } else if self.provider == Provider::P2p {
            self.history_error
                .as_deref()
                .unwrap_or(if self.connected == Some(true) {
                    "P2P地震情報（予備）"
                } else {
                    "P2P地震情報（予備）に接続中…"
                })
        } else if self.connected == Some(false) {
            "Wolfx 再接続中…"
        } else if let Some(error) = &self.details.error {
            error.as_str()
        } else {
            ""
        };
        let history = (self.tab == Tab::Quake).then_some(History {
            reports: &self.reports,
            selected: self.selection[0],
            status,
            row_limit: self.history_rows,
        });
        if self.page == Page::List {
            return Ok(draw(&screen::compact(
                history.expect("earthquake list"),
                display,
                &menu,
            ))?);
        }
        if self.page == Page::Text {
            let mut scroll = self.scroll;
            let frame = screen::detail(
                &bulletin,
                &banner,
                self.layer,
                self.station_grouping,
                display,
                &mut scroll,
                &menu,
            );
            self.scroll = scroll;
            return Ok(draw(&frame)?);
        }
        let actions: &[&str] = match self.tab {
            Tab::Quake if display.width() < MIN_SPLIT_WIDTH => {
                &["B 履歴", "↑↓ 選択", "V 地域別/観測点"]
            }
            Tab::Quake => &["↑↓ 選択", "←→ 震度一覧", "V 地域別/観測点"],
            Tab::Eew if self.len() > 1 && !bulletin.eew_cancelled => {
                &["↑↓ 速報を選択", "V 地図表示"]
            }
            Tab::Eew if self.len() > 1 => &["↑↓ 速報を選択"],
            Tab::Eew if !bulletin.eew_cancelled => &["V 地図表示"],
            Tab::Demo => {
                let playback = if self.demo.next.is_some() {
                    "Space 停止"
                } else {
                    "Space 再生"
                };
                &["↑↓ 選択", playback, "Esc 一覧へ"]
            }
            _ => &[],
        };
        let controls = [screen::footer(actions, display)];
        let series = if self.tab == Tab::Demo {
            &self.demo.frames
        } else {
            &[] as &[Bulletin]
        };
        let live_eew = self.tab == Tab::Eew;
        let eew_source = live_eew.then(|| format!("気象庁発表 · {}", bulletin.provider.label()));
        let mut view = self.view;
        view.wavefront = match self.tab {
            Tab::Demo => self
                .demo
                .wave_seconds(&bulletin)
                .zip(bulletin.depth)
                .map(|(seconds, depth)| map::Wavefront::demo(depth, seconds)),
            Tab::Eew => self.live_wavefront,
            _ => None,
        };
        view.eew_layer = if bulletin.eew {
            self.eew_layer
        } else {
            EewLayer::Warning
        };
        let scene = Scene {
            bulletin: &bulletin,
            banner: if live_eew {
                if self.connected == Some(false) {
                    "再接続中…"
                } else {
                    self.eew.notice().unwrap_or_default()
                }
            } else {
                &banner
            },
            eew_source: eew_source.as_deref(),
            warning_seconds: if live_eew { self.warning_seconds } else { None },
            demo: self.tab == Tab::Demo,
            series,
            view,
            layer: self.layer,
            station_grouping: self.station_grouping,
            controls: &controls,
            history,
            menu: &menu,
            reading_start: self.reading_start,
            quake_notices: if self.tab == Tab::Quake {
                self.quake_notices()
            } else {
                QuakeNotices::default()
            },
        };
        let frame = renderer.render(scene, display);
        if self.tab == Tab::Quake {
            self.reading_limit = frame.reading_limit;
            self.reading_start = self.reading_start.min(self.reading_limit);
        }
        if overlay.is_none()
            && let Some(view) = frame.map_view
        {
            self.view = view;
        }
        Ok(draw(frame)?)
    }

    fn quake_notices(&self) -> QuakeNotices<'_> {
        let Some(report) = self.reports.get(self.selection[Tab::Quake.index()]) else {
            return QuakeNotices::default();
        };
        let received = self.eew.matches(&report.id);
        let eew = received.then_some(true).or(report.bulletin.eew_notice);
        let tsunami = self
            .tsunami
            .state
            .verified(self.provider)
            .and_then(|tsunami| tsunami.notice_for(&report.id))
            .or(report.bulletin.tsunami_notice.as_deref());
        QuakeNotices { eew, tsunami }
    }

    fn feed_status(&self) -> FeedStatus {
        let backup = self.provider == Provider::P2p;
        let connection = match (self.connected, backup) {
            (Some(true), false) => "● Wolfx",
            (Some(true), true) => "● P2P（予備）",
            (Some(false), false) => "○ 再接続中",
            (Some(false), true) => "○ 再接続中",
            (None, _) => "○ 接続中",
        };
        let quiet = self.connected == Some(true) && self.eew.can_confirm_idle();
        let eew = match self.eew.alert() {
            Some(report) if report.eew_cancelled => ("EEW 取消", None),
            Some(report) if report.warning => ("EEW 警報", Some(MenuNotice::Warning)),
            Some(report) if report.has_eew_warning() => ("EEW 警報あり", Some(MenuNotice::Warning)),
            Some(_) => ("EEW 予報", Some(MenuNotice::Forecast)),
            None if quiet && backup => ("EEW 警報なし", None),
            None if quiet => ("EEW なし", None),
            None => ("EEW 未確認", None),
        };
        let tsunami = match self.confirmed_tsunami().map(|report| report.status) {
            Some(TsunamiStatus::Alert) => ("津波 警報等", Some(MenuNotice::Warning)),
            Some(TsunamiStatus::Forecast) => ("津波 予報", Some(MenuNotice::Forecast)),
            Some(TsunamiStatus::Clear) => ("津波 なし", None),
            _ if self.tsunami_report_expired() => ("津波 なし", None),
            _ => ("津波 未確認", None),
        };
        FeedStatus {
            connection,
            online: self.connected == Some(true),
            updated: self.last_feed_update.map(|clock| {
                clock
                    .utc
                    .with_timezone(&chrono::FixedOffset::east_opt(9 * 3600).unwrap())
            }),
            eew,
            tsunami,
        }
    }

    fn idle_eew_display(&self) -> (&'static str, Vec<String>) {
        let status = match self.connected {
            None => "EEWに接続中…",
            Some(false) => "EEWの発表状況を確認できません",
            Some(true) if !self.eew.can_confirm_idle() => "EEWの発表状況を確認中…",
            Some(true) if self.provider == Provider::P2p => "現在受信中のEEW警報はありません",
            Some(true) => "現在表示中のEEWはありません",
        };
        let mut notes = Vec::new();
        if let Some((issued, expired)) = self.eew.latest() {
            let reason = if expired {
                " · 120秒を過ぎたため非表示"
            } else {
                ""
            };
            notes.push(format!("直近 {} JST{reason}", issued.format("%H:%M:%S")));
        }
        if !self.eew.can_confirm_idle()
            && let Some(notice) = self.eew.notice()
        {
            notes.push(notice.into());
        }
        if let Some(error) = &self.connection_error {
            notes.push(format!("再接続中 · {error}"));
        }
        (status, notes)
    }
}

fn keep_selection<T>(old: &[T], next: &[T], selected: usize, key: impl Fn(&T) -> &str) -> usize {
    if selected == 0 || next.is_empty() {
        return 0;
    }
    old.get(selected)
        .and_then(|item| next.iter().position(|other| key(other) == key(item)))
        .unwrap_or(selected.min(next.len() - 1))
}

const SIXEL_RESIZE_QUIET: Duration = Duration::from_secs(1);

#[derive(Default)]
pub struct ResizeRedraw {
    dimensions: Option<(usize, usize)>,
    sixel_cell: Option<(usize, usize)>,
    sixel_at: Option<Instant>,
}

impl ResizeRedraw {
    pub fn update(&mut self, view: &mut Display, now: Instant) -> bool {
        let dimensions = (view.columns, view.rows);
        let previous = self.dimensions.replace(dimensions);
        let changed = previous != Some(dimensions);
        let Map::Image(Image::Sixel(cell)) = view.map else {
            self.sixel_cell = None;
            self.sixel_at = None;
            return changed;
        };
        let cell_changed = self.sixel_cell.replace(cell).is_some_and(|old| old != cell);
        if (changed && previous.is_some()) || cell_changed {
            self.sixel_at = Some(now + SIXEL_RESIZE_QUIET);
        }
        if self.sixel_at.is_some_and(|deadline| now >= deadline) {
            self.sixel_at = None;
            return true;
        }
        if self.sixel_at.is_some() {
            view.map = Map::Braille;
        }
        changed || cell_changed
    }
}

fn map_key(view: &mut View, key: KeyCode) -> bool {
    match key {
        KeyCode::Char('z') => *view = View::new(!view.national),
        KeyCode::Char('+' | '=' | ';') => return view.zoom_by(1),
        KeyCode::Char('-') => return view.zoom_by(-1),
        KeyCode::Char('w') => return view.pan(0.0, 0.18),
        KeyCode::Char('a') => return view.pan(-0.18, 0.0),
        KeyCode::Char('s') => return view.pan(0.0, -0.18),
        KeyCode::Char('d') => return view.pan(0.18, 0.0),
        KeyCode::Char('0') => view.reset(),
        _ => return false,
    }
    true
}

pub fn run(
    client: impl Source + 'static,
    renderer: &mut Renderer,
    colors: bool,
    map_override: Option<MapMode>,
    delay: Duration,
    national: bool,
) -> Result<()> {
    let mut console = Console::enter()?;
    let capabilities = graphics::detect();
    let mut settings = SettingsMenu::load();
    let mut sound = Player::default();
    let mode = map_override.unwrap_or(settings.saved.map);
    let mut map = if mode == MapMode::Auto {
        let Some(map) = choose_map(&mut console, colors, &capabilities)? else {
            return Ok(());
        };
        map
    } else if map_override.is_some() {
        mode.resolve(true, || capabilities)
    } else {
        mode.supported(&capabilities).unwrap_or(Map::Braille)
    };
    if choose_sound(&mut console, colors, &mut settings, &mut sound)?.is_none() {
        return Ok(());
    }
    let mut app = App::start(client, delay, national || settings.saved.national);
    app.auto_select_eew = true;
    app.set_forecast_minimum(settings.saved.eew_forecast_minimum);
    app.check_for_update();
    app.layer = settings.saved.layer;
    app.station_grouping = settings.saved.station_grouping;
    app.history_rows = settings.saved.history_rows;
    let mut resize = ResizeRedraw::default();
    loop {
        let mut changed = app.update(Instant::now());
        if event::poll(Duration::from_millis(35))? {
            match event::read()? {
                Event::Key(key) if key.kind != KeyEventKind::Release => {
                    match console.quit_confirmation.handle(key) {
                        QuitAction::Exit => return Ok(()),
                        QuitAction::Redraw => changed = true,
                        QuitAction::Block => {}
                        QuitAction::Pass => {
                            let code = if key.code == KeyCode::Tab
                                && key.modifiers.contains(KeyModifiers::SHIFT)
                            {
                                KeyCode::BackTab
                            } else {
                                key.code
                            };
                            let in_settings = app.help_scroll.is_none()
                                && app.tab == Tab::Settings
                                && !app.examples.open;
                            changed |=
                                if in_settings && let Some(cue) = settings.preview_sound(code) {
                                    let bell = settings.preview_uses_bell();
                                    sound.preview(cue, bell);
                                    let notice = match (bell, cue) {
                                        (true, _) => "端末ベルを試聴",
                                        (false, Cue::Forecast) => "予報音を試聴",
                                        (false, Cue::Warning) => "警報音を試聴",
                                    };
                                    settings.notice = Some((notice, false));
                                    true
                                } else if in_settings
                                    && settings.handle(code, &mut app, &mut map, &capabilities)
                                {
                                    true
                                } else {
                                    app.select(code, display(colors, map).width(), Instant::now())
                                };
                        }
                    }
                }
                _ => {}
            }
        }
        if let Some(cue) = app.take_eew_sound() {
            sound.play(settings.saved.eew_sound.unwrap_or_default(), cue);
        }
        changed |= app.refresh_live_wavefront(Instant::now());
        let mut view = display(colors, map);
        changed |= resize.update(&mut view, Instant::now());
        if changed {
            app.paint(renderer, &mut console, view, &settings, map, &capabilities)?;
        }
    }
}
