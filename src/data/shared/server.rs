use std::{
    collections::{HashMap, HashSet, VecDeque},
    io,
    net::{SocketAddr, TcpListener, TcpStream},
    sync::{Arc, mpsc},
    thread,
    time::{Duration, Instant},
};

use super::{
    Details, Download, EewHistory, LiveQuery, LiveUpdate, MANUAL_REFRESH_INTERVAL, Provider,
    Request, Source,
    transport::{Endpoint, POLL, Wire, encode},
};

const IDLE: Duration = Duration::from_secs(3);
const MAX_PEERS: usize = 128;
const RECENT_REPORTS: usize = 128;
const DOWNLOAD_MIN_INTERVAL: Duration = Duration::from_secs(5);
const DOWNLOAD_CACHE_TTL: Duration = Duration::from_secs(60);
type Frames = mpsc::SyncSender<Arc<[u8]>>;

enum Event {
    Subscribe(SocketAddr, Frames),
    Details(mpsc::Sender<Details>),
    EewHistory(mpsc::Sender<EewHistory>),
    Refresh(SocketAddr, LiveQuery),
    Closed(SocketAddr),
    Live(LiveUpdate),
    DetailsReady(Details),
    EewHistoryReady(EewHistory),
    FeedEnded,
}

pub(super) fn run(
    listener: TcpListener,
    endpoint: Arc<Endpoint>,
    source: impl Source + 'static,
    fetch_history: impl Fn() -> super::Result<Option<super::Bulletin>> + Send + Sync + 'static,
) -> io::Result<()> {
    listener.set_nonblocking(true)?;
    let source = Arc::new(source);
    let fetch_history = Arc::new(fetch_history);
    let (send, events) = mpsc::channel();
    let mut peers = HashSet::new();
    let mut subscribers = HashMap::<SocketAddr, Frames>::new();
    let mut queries = None;
    let mut last_refresh = None;
    let mut snapshot = Snapshot::default();
    let mut details = DownloadCache::default();
    let mut eew_history = DownloadCache::default();
    let mut idle_since = Instant::now();

    loop {
        match listener.accept() {
            Ok((socket, address)) if peers.len() < MAX_PEERS => {
                let send = send.clone();
                let endpoint = Arc::clone(&endpoint);
                if thread::Builder::new()
                    .spawn(move || {
                        let _ = serve_peer(socket, address, &endpoint, &send);
                        let _ = send.send(Event::Closed(address));
                    })
                    .is_ok()
                {
                    peers.insert(address);
                }
            }
            Ok(_) => {}
            Err(error) if error.kind() == io::ErrorKind::WouldBlock => {}
            Err(error) if error.kind() == io::ErrorKind::Interrupted => continue,
            Err(error) => return Err(error),
        }

        match events.recv_timeout(POLL) {
            Ok(Event::Subscribe(address, frames)) => {
                let updates = LiveUpdate::Snapshot(snapshot.updates().cloned().collect());
                if let Ok(bytes) = encode(&updates) {
                    let _ = frames.try_send(bytes.into());
                }
                subscribers.insert(address, frames);
                if queries.is_none() {
                    let (request, pending) = mpsc::channel();
                    let source = Arc::clone(&source);
                    let send = send.clone();
                    thread::spawn(move || {
                        source.stream(pending, &mut |update| {
                            send.send(Event::Live(update)).is_ok()
                        });
                        let _ = send.send(Event::FeedEnded);
                    });
                    queries = Some(request);
                }
            }
            Ok(Event::Closed(address)) => {
                peers.remove(&address);
                if subscribers.remove(&address).is_some() {
                    idle_since = Instant::now();
                }
            }
            Ok(Event::Refresh(address, query)) => {
                let now = Instant::now();
                if last_refresh
                    .is_none_or(|then| now.duration_since(then) >= MANUAL_REFRESH_INTERVAL)
                    && queries
                        .as_ref()
                        .is_some_and(|queries| queries.send(query).is_ok())
                {
                    last_refresh = Some(now);
                    if query == LiveQuery::Quakes {
                        details.changed();
                        if let Some(peer) = subscribers.get(&address) {
                            let _ = peer.try_send(encode(&LiveUpdate::ManualQuakeRefresh)?.into());
                        }
                    }
                }
            }
            Ok(Event::Live(update)) => {
                if matches!(update, LiveUpdate::Quakes(_)) {
                    details.changed();
                }
                if let Ok(bytes) = encode(&update) {
                    let bytes: Arc<[u8]> = bytes.into();
                    subscribers.retain(|_, receiver| receiver.try_send(Arc::clone(&bytes)).is_ok());
                    snapshot.record(update);
                }
            }
            Ok(Event::Details(reply)) => details.request(reply, || {
                let source = Arc::clone(&source);
                let send = send.clone();
                thread::spawn(move || {
                    let result = source.details().map_err(|error| error.to_string());
                    let _ = send.send(Event::DetailsReady(result));
                });
            }),
            Ok(Event::DetailsReady(result)) => details.complete(result),
            Ok(Event::EewHistory(reply)) => eew_history.request(reply, || {
                let fetch = Arc::clone(&fetch_history);
                let send = send.clone();
                thread::spawn(move || {
                    let result = fetch()
                        .map(|report| report.map(Arc::new))
                        .map_err(|error| error.to_string());
                    let _ = send.send(Event::EewHistoryReady(result));
                });
            }),
            Ok(Event::EewHistoryReady(result)) => eew_history.complete(result),
            Ok(Event::FeedEnded) => return Ok(()),
            Err(mpsc::RecvTimeoutError::Timeout) => {}
            Err(mpsc::RecvTimeoutError::Disconnected) => return Ok(()),
        }
        if !peers.is_empty() || !subscribers.is_empty() {
            idle_since = Instant::now();
        } else if idle_since.elapsed() >= IDLE {
            return Ok(());
        }
    }
}

fn serve_peer(
    socket: TcpStream,
    address: SocketAddr,
    endpoint: &Endpoint,
    send: &mpsc::Sender<Event>,
) -> io::Result<()> {
    let mut wire = Wire::new(socket)?;
    endpoint.authenticate(&mut wire)?;
    match wire.required()? {
        Request::Details => reply_download(&mut wire, send, Event::Details)?,
        Request::EewHistory => reply_download(&mut wire, send, Event::EewHistory)?,
        Request::Subscribe => {
            let (frames, output) = mpsc::sync_channel(64);
            send.send(Event::Subscribe(address, frames))
                .map_err(io::Error::other)?;
            wire.read_timeout(POLL)?;
            loop {
                while let Ok(frame) = output.try_recv() {
                    wire.send(&frame)?;
                }
                match output.recv_timeout(POLL) {
                    Ok(frame) => wire.send(&frame)?,
                    Err(mpsc::RecvTimeoutError::Disconnected) => return Ok(()),
                    Err(mpsc::RecvTimeoutError::Timeout) => {}
                }
                if let Some(Request::Refresh(query)) = wire.read()? {
                    send.send(Event::Refresh(address, query))
                        .map_err(io::Error::other)?;
                }
            }
        }
        Request::Refresh(_) => return Err(io::ErrorKind::InvalidData.into()),
    }
    Ok(())
}

fn reply_download<T: serde::Serialize>(
    wire: &mut Wire,
    send: &mpsc::Sender<Event>,
    request: impl FnOnce(mpsc::Sender<Download<T>>) -> Event,
) -> io::Result<()> {
    let (reply, result) = mpsc::channel();
    send.send(request(reply)).map_err(io::Error::other)?;
    if let Ok(result) = result.recv_timeout(super::DOWNLOAD_TIMEOUT) {
        wire.write(&result)?;
    }
    Ok(())
}

struct DownloadCache<T> {
    value: Option<(Instant, u64, Download<T>)>,
    generation: u64,
    requested_generation: u64,
    waiting: Vec<mpsc::Sender<Download<T>>>,
}

impl<T> Default for DownloadCache<T> {
    fn default() -> Self {
        Self {
            value: None,
            generation: 0,
            requested_generation: 0,
            waiting: Vec::new(),
        }
    }
}

impl<T: Clone> DownloadCache<T> {
    fn changed(&mut self) {
        self.generation += 1;
    }

    fn request(&mut self, reply: mpsc::Sender<Download<T>>, start: impl FnOnce()) {
        if let Some((at, generation, details)) = &self.value
            && (at.elapsed() < DOWNLOAD_MIN_INTERVAL
                || (*generation == self.generation && at.elapsed() < DOWNLOAD_CACHE_TTL))
        {
            let _ = reply.send(details.clone());
            return;
        }
        self.waiting.push(reply);
        if self.waiting.len() == 1 {
            self.requested_generation = self.generation;
            start();
        }
    }

    fn complete(&mut self, result: Download<T>) {
        for reply in self.waiting.drain(..) {
            let _ = reply.send(result.clone());
        }
        self.value = Some((Instant::now(), self.requested_generation, result));
    }
}

#[derive(Default)]
struct Snapshot {
    provider: Option<Provider>,
    connection: Option<LiveUpdate>,
    clocks: [Option<LiveUpdate>; 2],
    quakes: Option<LiveUpdate>,
    history_error: Option<LiveUpdate>,
    eew: VecDeque<LiveUpdate>,
    tsunami: [Option<LiveUpdate>; 2],
    tsunami_error: Option<LiveUpdate>,
}

fn slot(provider: Provider) -> usize {
    match provider {
        Provider::Wolfx => 0,
        Provider::P2p => 1,
    }
}

impl Snapshot {
    fn record(&mut self, update: LiveUpdate) {
        match &update {
            LiveUpdate::Connection(provider, error) => {
                if self.provider != Some(*provider) {
                    self.provider = Some(*provider);
                    self.quakes = None;
                    self.history_error = None;
                    self.eew.clear();
                    self.tsunami[slot(Provider::P2p)] = None;
                    self.tsunami_error = None;
                    self.clocks[slot(Provider::P2p)] = None;
                }
                if error.is_some() && *provider == Provider::P2p {
                    self.clocks[slot(*provider)] = None;
                }
                self.connection = Some(update);
            }
            LiveUpdate::Clock(provider, _) => {
                let index = slot(*provider);
                self.clocks[index] = Some(update);
            }
            LiveUpdate::Quakes(_) => {
                self.quakes = Some(update);
                self.history_error = None;
            }
            LiveUpdate::HistoryInvalid(_) => self.history_error = Some(update),
            LiveUpdate::Eew(_) | LiveUpdate::EewInvalid(_) => {
                if self.eew.len() == RECENT_REPORTS {
                    self.eew.pop_front();
                }
                self.eew.push_back(update);
            }
            LiveUpdate::Tsunami(report) => {
                let index = slot(report.provider);
                self.tsunami[index] = Some(update);
                self.tsunami_error = None;
            }
            LiveUpdate::TsunamiInvalid(_) => self.tsunami_error = Some(update),
            LiveUpdate::Snapshot(_) | LiveUpdate::ManualQuakeRefresh => {}
        }
    }

    fn updates(&self) -> impl Iterator<Item = &LiveUpdate> {
        let has_clock = self
            .provider
            .is_some_and(|provider| self.clocks[slot(provider)].is_some());
        self.connection
            .iter()
            .chain(self.clocks.iter().flatten())
            .chain(self.quakes.iter())
            .chain(self.history_error.iter())
            .chain(self.eew.iter().filter(move |_| has_clock))
            .chain(self.tsunami.iter().flatten())
            .chain(self.tsunami_error.iter())
    }
}

#[cfg(test)]
mod tests {
    use std::{
        net::Ipv4Addr,
        sync::{
            Mutex,
            atomic::{AtomicUsize, Ordering},
        },
    };

    use super::*;
    use crate::data::{Bulletin, Result};

    #[derive(Clone, Default)]
    struct TestSource {
        streams: Arc<AtomicUsize>,
        downloads: Arc<AtomicUsize>,
        updates: Arc<Mutex<VecDeque<LiveUpdate>>>,
    }

    impl Source for TestSource {
        fn details(&self) -> Result<Arc<[crate::data::Report]>> {
            self.downloads.fetch_add(1, Ordering::Relaxed);
            thread::sleep(Duration::from_millis(100));
            Ok(Arc::from([]))
        }

        fn stream(
            &self,
            requests: mpsc::Receiver<LiveQuery>,
            notify: &mut dyn FnMut(LiveUpdate) -> bool,
        ) {
            self.streams.fetch_add(1, Ordering::Relaxed);
            notify(LiveUpdate::Connection(Provider::Wolfx, None));
            notify(LiveUpdate::Quakes(Arc::from([crate::data::Report {
                id: "fixture".into(),
                bulletin: Bulletin::default(),
            }])));
            while requests.recv().is_ok() {
                let update = self.updates.lock().unwrap().pop_front();
                if let Some(update) = update
                    && !notify(update)
                {
                    return;
                }
            }
        }
    }

    #[test]
    fn two_windows_share_a_feed_and_details_and_the_last_close_stops_the_server() {
        let listener = TcpListener::bind((Ipv4Addr::LOCALHOST, 0)).unwrap();
        let endpoint = Arc::new(Endpoint {
            port: listener.local_addr().unwrap().port(),
            key: [23; 32],
        });
        let source = TestSource::default();
        let history_requests = Arc::new(AtomicUsize::new(0));
        let (done, finished) = mpsc::channel();
        let server = thread::spawn({
            let endpoint = Arc::clone(&endpoint);
            let source = source.clone();
            let history_requests = Arc::clone(&history_requests);
            move || {
                done.send(run(listener, endpoint, source, move || {
                    history_requests.fetch_add(1, Ordering::Relaxed);
                    Ok(Some(Bulletin {
                        name: "history".into(),
                        ..Default::default()
                    }))
                }))
                .unwrap();
            }
        });

        let subscribe = || {
            let mut wire = endpoint.connect().unwrap();
            wire.write(&Request::Subscribe).unwrap();
            wire
        };
        let mut first = subscribe();
        assert!(
            matches!(first.required().unwrap(), LiveUpdate::Snapshot(initial) if initial.is_empty())
        );
        assert!(matches!(
            first.required().unwrap(),
            LiveUpdate::Connection(Provider::Wolfx, None)
        ));
        assert!(
            matches!(first.required().unwrap(), LiveUpdate::Quakes(reports) if reports[0].id == "fixture")
        );

        let mut second = subscribe();
        assert!(matches!(
            second.required().unwrap(),
            LiveUpdate::Snapshot(updates)
                if matches!(&updates[..], [LiveUpdate::Connection(Provider::Wolfx, None), LiveUpdate::Quakes(reports)] if reports[0].id == "fixture")
        ));
        assert_eq!(source.streams.load(Ordering::Relaxed), 1);

        thread::scope(|scope| {
            let get_details = || {
                let mut wire = endpoint.connect().unwrap();
                wire.write(&Request::Details).unwrap();
                wire.required::<Details>().unwrap().unwrap();
            };
            scope.spawn(get_details);
            scope.spawn(get_details);
        });
        assert_eq!(source.downloads.load(Ordering::Relaxed), 1);
        for _ in 0..2 {
            let mut wire = endpoint.connect().unwrap();
            wire.write(&Request::EewHistory).unwrap();
            let report = wire.required::<EewHistory>().unwrap().unwrap().unwrap();
            assert_eq!(report.name, "history");
        }
        assert_eq!(history_requests.load(Ordering::Relaxed), 1);

        first.write(&Request::Refresh(LiveQuery::Quakes)).unwrap();
        assert!(matches!(
            first.required().unwrap(),
            LiveUpdate::ManualQuakeRefresh
        ));
        let refreshed_at = Instant::now();
        source
            .updates
            .lock()
            .unwrap()
            .push_back(LiveUpdate::EewInvalid("test".into()));
        drop(first);
        second.write(&Request::Refresh(LiveQuery::Tsunami)).unwrap();
        second.read_timeout(Duration::from_millis(250)).unwrap();
        assert!(second.read::<LiveUpdate>().unwrap().is_none());
        thread::sleep(MANUAL_REFRESH_INTERVAL.saturating_sub(refreshed_at.elapsed()));
        second.read_timeout(Duration::from_secs(2)).unwrap();
        second.write(&Request::Refresh(LiveQuery::Tsunami)).unwrap();
        assert!(
            matches!(second.required().unwrap(), LiveUpdate::EewInvalid(reason) if reason == "test")
        );
        assert_eq!(source.streams.load(Ordering::Relaxed), 1);
        assert!(finished.try_recv().is_err());
        drop(second);

        finished.recv_timeout(IDLE * 2).unwrap().unwrap();
        server.join().unwrap();
    }
}
