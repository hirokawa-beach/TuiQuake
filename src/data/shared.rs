use std::{
    fs, io,
    net::{Ipv4Addr, TcpListener},
    path::Path,
    sync::{Arc, mpsc},
    thread,
    time::{Duration, Instant},
};

use serde::{Deserialize, Serialize};

use super::{Bulletin, LiveQuery, LiveUpdate, Provider, Report, Result, Source, merge_reports};
use transport::{Endpoint, POLL, Wire};

mod server;
mod transport;

pub(crate) const HELPER_ARG: &str = "--internal-shared-live-feed-v1";
pub(crate) const MANUAL_REFRESH_INTERVAL: Duration = Duration::from_secs(5);
const ENDPOINT: &str = "endpoint.json";
const START_TIMEOUT: Duration = Duration::from_secs(5);
const SNAPSHOT_TIMEOUT: Duration = Duration::from_secs(7);
const DOWNLOAD_TIMEOUT: Duration = Duration::from_secs(9);
const RECONNECT: Duration = Duration::from_secs(2);

#[derive(Deserialize, Serialize)]
enum Request {
    Subscribe,
    Details,
    EewHistory,
    Refresh(LiveQuery),
}

type Download<T> = std::result::Result<T, String>;
type Details = Download<Arc<[Report]>>;
type EewHistory = Download<Option<Arc<Bulletin>>>;

pub struct Client;

impl Client {
    pub fn new() -> Self {
        Self
    }

    pub fn reports() -> Result<Arc<[Report]>> {
        let Ok((mut wire, snapshot)) = existing_feed() else {
            return super::Client::new().reports();
        };
        let provider = snapshot.iter().find_map(connection_provider);
        let list = snapshot
            .into_iter()
            .find_map(|update| match update {
                LiveUpdate::Quakes(reports) => Some(reports),
                _ => None,
            })
            .unwrap_or_default();
        let details = if provider == Some(Provider::P2p) {
            Arc::default()
        } else {
            existing()
                .and_then(|mut wire| download::<Arc<[Report]>>(&mut wire, Request::Details))
                .ok()
                .and_then(Download::ok)
                .unwrap_or_default()
        };
        let reports = merge_reports(&list, &details);
        if !reports.is_empty() {
            return Ok(reports);
        }
        Ok(wait_for_update(&mut wire, |update| match update {
            LiveUpdate::Quakes(reports) if !reports.is_empty() => Some(reports),
            _ => None,
        })?
        .unwrap_or_default())
    }

    pub fn eew() -> Result<Option<Bulletin>> {
        let Ok((mut wire, snapshot)) = existing_feed() else {
            return super::Client::new().eew();
        };
        let provider = snapshot.iter().find_map(connection_provider);
        let invalid = snapshot
            .iter()
            .any(|update| matches!(update, LiveUpdate::EewInvalid(_)));
        if let Some(report) = snapshot
            .into_iter()
            .filter_map(eew_report)
            .max_by_key(|report| crate::eew::report_order(report))
        {
            return Ok(Some(*report));
        }
        if provider != Some(Provider::P2p)
            && !invalid
            && let Some(Some(report)) = wait_for_update(&mut wire, |update| match update {
                LiveUpdate::Eew(report) => Some(Some(report)),
                LiveUpdate::Connection(Provider::P2p, _) | LiveUpdate::EewInvalid(_) => Some(None),
                _ => None,
            })?
        {
            return Ok(Some(*report));
        }
        // The live P2P feed only pushes new EEWs. Use the helper's shared history lookup
        // when the feed has yet to receive a report.
        let mut wire = existing()?;
        download(&mut wire, Request::EewHistory)?.map_err(Into::into)
    }
}

impl Source for Client {
    fn details(&self) -> Result<Arc<[Report]>> {
        let mut wire = connect()?;
        download(&mut wire, Request::Details)?.map_err(Into::into)
    }

    fn stream(
        &self,
        requests: mpsc::Receiver<LiveQuery>,
        notify: &mut dyn FnMut(LiveUpdate) -> bool,
    ) {
        loop {
            let Err(error) = subscribe(&requests, notify) else {
                return;
            };
            let message = format!("共有受信に接続できません · {error}");
            if !notify(LiveUpdate::Connection(Provider::Wolfx, Some(message))) {
                return;
            }
            let next = Instant::now() + RECONNECT;
            while Instant::now() < next {
                if let Err(mpsc::RecvTimeoutError::Disconnected) =
                    requests.recv_timeout(next.saturating_duration_since(Instant::now()))
                {
                    return;
                }
            }
        }
    }
}

fn connection_provider(update: &LiveUpdate) -> Option<Provider> {
    match update {
        LiveUpdate::Connection(provider, _) => Some(*provider),
        _ => None,
    }
}

fn eew_report(update: LiveUpdate) -> Option<Box<Bulletin>> {
    match update {
        LiveUpdate::Eew(report) => Some(report),
        _ => None,
    }
}

fn existing() -> io::Result<Wire> {
    read_endpoint(&transport::directory()?)?.connect()
}

fn existing_feed() -> io::Result<(Wire, Vec<LiveUpdate>)> {
    let mut wire = existing()?;
    wire.write(&Request::Subscribe)?;
    match wire.required()? {
        LiveUpdate::Snapshot(updates) => Ok((wire, updates)),
        _ => Err(io::ErrorKind::InvalidData.into()),
    }
}

fn download<T: for<'de> Deserialize<'de>>(
    wire: &mut Wire,
    request: Request,
) -> io::Result<Download<T>> {
    wire.read_timeout(DOWNLOAD_TIMEOUT)?;
    wire.write(&request)?;
    wire.required()
}

fn wait_for_update<T>(
    wire: &mut Wire,
    mut select: impl FnMut(LiveUpdate) -> Option<T>,
) -> io::Result<Option<T>> {
    let until = Instant::now() + SNAPSHOT_TIMEOUT;
    while let Some(remaining) = until.checked_duration_since(Instant::now())
        && !remaining.is_zero()
    {
        wire.read_timeout(remaining)?;
        match wire.read()? {
            Some(update) => {
                if let Some(result) = select(update) {
                    return Ok(Some(result));
                }
            }
            None => break,
        }
    }
    Ok(None)
}

fn subscribe(
    requests: &mpsc::Receiver<LiveQuery>,
    notify: &mut dyn FnMut(LiveUpdate) -> bool,
) -> io::Result<()> {
    let mut wire = connect()?;
    wire.write(&Request::Subscribe)?;
    wire.read_timeout(POLL)?;
    loop {
        loop {
            match requests.try_recv() {
                Ok(query) => wire.write(&Request::Refresh(query))?,
                Err(mpsc::TryRecvError::Empty) => break,
                Err(mpsc::TryRecvError::Disconnected) => return Ok(()),
            }
        }
        if let Some(update) = wire.read()?
            && !notify(update)
        {
            return Ok(());
        }
    }
}

fn connect() -> io::Result<Wire> {
    let directory = transport::directory()?;
    let until = Instant::now() + START_TIMEOUT;
    let mut attempted = false;
    loop {
        match read_endpoint(&directory).and_then(|endpoint| endpoint.connect()) {
            Ok(wire) => return Ok(wire),
            Err(error) if Instant::now() >= until => return Err(error),
            Err(_) => {}
        }
        if !attempted && let Some(_launch) = transport::try_lock(&directory.join("launch.lock"))? {
            if let Ok(wire) = read_endpoint(&directory).and_then(|endpoint| endpoint.connect()) {
                return Ok(wire);
            }
            if transport::try_lock(&directory.join("server.lock"))?.is_some() {
                transport::spawn_helper()?;
                attempted = true;
                // Let the child take its lifetime lock before another launcher tries.
                let started_by = (Instant::now() + Duration::from_secs(1)).min(until);
                while Instant::now() < started_by {
                    if let Ok(wire) =
                        read_endpoint(&directory).and_then(|endpoint| endpoint.connect())
                    {
                        return Ok(wire);
                    }
                    thread::sleep(POLL);
                }
            }
        }
        thread::sleep(POLL);
    }
}

fn read_endpoint(directory: &Path) -> io::Result<Endpoint> {
    Ok(serde_json::from_slice(&fs::read(
        directory.join(ENDPOINT),
    )?)?)
}

pub(crate) fn serve() -> Result<()> {
    let directory = transport::directory()?;
    let Some(_server) = transport::try_lock(&directory.join("server.lock"))? else {
        return Ok(());
    };
    let listener = TcpListener::bind((Ipv4Addr::LOCALHOST, 0))?;
    listener.set_nonblocking(true)?;
    let endpoint = Endpoint {
        port: listener.local_addr()?.port(),
        key: transport::random()?,
    };
    let endpoint_path = directory.join(ENDPOINT);
    fs::write(&endpoint_path, serde_json::to_vec(&endpoint)?)?;
    let source = super::Client::new();
    let history_client = source.clone();
    let result = server::run(listener, Arc::new(endpoint), source, move || {
        super::p2p::last_eew(&history_client)
    });
    let _ = fs::remove_file(endpoint_path);
    Ok(result?)
}

pub(super) mod clock {
    use std::time::{Duration, Instant};

    use serde::{Deserialize, Deserializer, Serializer};

    // The boot clock lets all local processes preserve the age of a sample.
    fn tick() -> u64 {
        #[cfg(unix)]
        {
            let mut value: libc::timespec = unsafe { std::mem::zeroed() };
            #[cfg(target_os = "macos")]
            let clock = libc::CLOCK_UPTIME_RAW;
            #[cfg(not(target_os = "macos"))]
            let clock = libc::CLOCK_MONOTONIC;
            // SAFETY: value is writable and clock is supported by the target OS.
            if unsafe { libc::clock_gettime(clock, &mut value) } == 0 {
                (value.tv_sec as u64) * 1000 + (value.tv_nsec as u64) / 1_000_000
            } else {
                0
            }
        }
        #[cfg(windows)]
        // SAFETY: GetTickCount64 has no arguments and does not borrow any memory.
        unsafe {
            windows_sys::Win32::System::SystemInformation::GetTickCount64()
        }
    }

    pub fn serialize<S: Serializer>(instant: &Instant, serializer: S) -> Result<S::Ok, S::Error> {
        let age = instant.elapsed().as_millis() as u64;
        serializer.serialize_u64(tick().saturating_sub(age))
    }

    pub fn deserialize<'de, D: Deserializer<'de>>(deserializer: D) -> Result<Instant, D::Error> {
        let stamp = u64::deserialize(deserializer)?;
        let age = tick().saturating_sub(stamp);
        let now = Instant::now();
        Ok(now.checked_sub(Duration::from_millis(age)).unwrap_or(now))
    }
}
