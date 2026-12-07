//! Reassembles and frames inbound TCP flows, decodes the combat frames of game flows
//! into meter events, logs opcode statistics and stream losses, and optionally records
//! the raw segments.

use std::{
    collections::{BTreeMap, HashMap},
    fs::File,
    io::{BufWriter, Write},
    path::PathBuf,
    sync::{
        Arc, Mutex,
        atomic::{AtomicBool, Ordering},
        mpsc,
    },
    thread,
    time::{Duration, SystemTime, UNIX_EPOCH},
};

use neha_capture::{CaptureError, CapturedSegment, FlowKey, PacketSource, TraceSource};
use neha_protocol::{
    CombatRecord, GAP_TIMEOUT_MS, GameFrame, SessionDecoder, SessionError, SessionEvent,
    StreamStats, TunnelDecoder, TunnelEvent, TunnelSessionId, decode_frame, is_tunnel_stream,
};
use serde::Serialize;

use crate::combat::{CombatFeed, FeedMessage};

const TRACE_ENV: &str = "NEHA_TRACE";
#[cfg(windows)]
const LIVE_FILTER: &str = "inbound and tcp and !loopback";
const OPEN_TIMEOUT: Duration = Duration::from_secs(10);

const GAME_MIN_FRAMES: u64 = 5;
// Wire-order opcodes from the protocol registry. Almost any byte stream yields a few
// "frames", so a flow only counts as game traffic once one of these shows up.
const KNOWN_OPCODES: [[u8; 2]; 11] = [
    [0x04, 0x38],
    [0x05, 0x38],
    [0x33, 0x36],
    [0x44, 0x36],
    [0x45, 0x36],
    [0x41, 0x36],
    [0x04, 0x8D],
    [0x00, 0x8D],
    [0x03, 0x36],
    [0x0B, 0x61],
    [0x0C, 0x61],
];
// The opcodes the decoder has a layout for. One of these producing no record means the
// layout did not match, which is what decoder work needs to see.
const DECODED_OPCODES: [[u8; 2]; 8] = [
    [0x04, 0x38],
    [0x05, 0x38],
    [0x33, 0x36],
    [0x44, 0x36],
    [0x45, 0x36],
    [0x03, 0x36],
    [0x0B, 0x61],
    [0x0C, 0x61],
];
// Second byte of every party opcode. The frame that tells another member left has not
// been found yet, so the ones without a layout go to the log to be looked for.
const PARTY_FAMILY: u8 = 0x97;
const UNDECODED_LOGGED_PER_OPCODE: u32 = 16;
const PARTY_LOGGED_PER_OPCODE: u32 = 64;
const UNDECODED_LOGGED_BYTES: usize = 96;
const MAX_FLOWS: usize = 512;
const STALE_FLOW_MS: u64 = 60_000;
const REPORT_INTERVAL_MS: u64 = 10_000;
// How often holes are given up on flows that went quiet, on the capture clock.
const EXPIRE_INTERVAL_MS: u64 = 1_000;
const REPORTED_OPCODES: usize = 24;
// Flows that never framed as game traffic are only sampled, so a recording cannot
// turn into a dump of everything else the machine received.
const UNCLASSIFIED_RECORD_BYTES: u64 = 256 * 1024;
const MAX_RECORDING_BYTES: u64 = 256 * 1024 * 1024;

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Mode {
    Live,
    Replay(PathBuf),
    Demo(String),
}

impl Mode {
    pub fn label(&self) -> &'static str {
        match self {
            Self::Live => "Mode: live capture",
            Self::Replay(_) => "Mode: trace replay",
            Self::Demo(_) => "Mode: demo",
        }
    }
}

/// Loss counters of the game flows, closed ones included.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize)]
pub struct LossTotals {
    pub gaps: u64,
    pub gap_bytes: u64,
    pub limit_resets: u64,
    pub resyncs: u64,
    pub discarded_bytes: u64,
    pub framing_errors: u64,
    pub last_loss_ms: Option<u64>,
}

impl LossTotals {
    fn add(&mut self, stream: &StreamStats) {
        self.gaps += stream.reassembly.gaps;
        self.gap_bytes += stream.reassembly.gap_bytes;
        self.limit_resets += stream.reassembly.limit_resets;
        self.resyncs += stream.framing.resyncs;
        self.discarded_bytes += stream.framing.discarded_bytes;
        self.framing_errors += stream.framing.errors;
        self.last_loss_ms = self.last_loss_ms.max(stream.last_loss_ms);
    }

    /// What the meter tells about the capture of an encounter that started at `since_ms`.
    /// Loss times are capture times, the same clock as the hits.
    pub fn state(&self, since_ms: Option<u64>) -> CaptureState {
        CaptureState {
            lossy: self
                .last_loss_ms
                .zip(since_ms)
                .is_some_and(|(loss, since)| loss >= since),
            gaps: self.gaps,
            gap_bytes: self.gap_bytes,
            resyncs: self.resyncs,
            discarded_bytes: self.discarded_bytes,
            last_loss_ms: self.last_loss_ms,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
pub struct CaptureState {
    /// Frames of the current encounter may be missing.
    pub lossy: bool,
    pub gaps: u64,
    pub gap_bytes: u64,
    pub resyncs: u64,
    pub discarded_bytes: u64,
    pub last_loss_ms: Option<u64>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct FlowReport {
    #[serde(flatten)]
    pub flow: FlowKey,
    pub status: FlowStatus,
    /// Decoded enough frames that a framing error is recovered from instead of failing it.
    pub established: bool,
    pub resyncing: bool,
    pub segments: u64,
    pub bytes: u64,
    pub frames: u64,
    pub records: u64,
    /// The tunnel session a route carries, or the session a row stands for.
    pub tunnel_session: Option<TunnelSessionId>,
    /// How many routes a tunnel session row is carried over; 0 on any other row.
    pub routes: usize,
    #[serde(flatten)]
    pub stream: StreamStats,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize)]
pub struct CaptureDiagnostics {
    pub totals: LossTotals,
    /// The game flows still open, then the routes and the sessions of game tunnels.
    pub flows: Vec<FlowReport>,
}

/// What the capture thread last published about the game flows, for the meter to read.
#[derive(Debug, Clone, Default)]
pub struct CaptureHealth(Arc<Mutex<CaptureDiagnostics>>);

impl CaptureHealth {
    pub fn totals(&self) -> LossTotals {
        self.0
            .lock()
            .map(|diagnostics| diagnostics.totals)
            .unwrap_or_default()
    }

    pub fn diagnostics(&self) -> CaptureDiagnostics {
        self.0
            .lock()
            .map(|diagnostics| diagnostics.clone())
            .unwrap_or_default()
    }

    pub(crate) fn publish(&self, diagnostics: CaptureDiagnostics) {
        if let Ok(mut published) = self.0.lock() {
            *published = diagnostics;
        }
    }
}

/// Starts the capture thread and reports which data source the app ended up with.
pub fn start(
    recording_dir: PathBuf,
    record: Arc<AtomicBool>,
    show_others: Arc<AtomicBool>,
    events: mpsc::Sender<FeedMessage>,
    health: CaptureHealth,
) -> Mode {
    let tracker = FlowTracker::new(
        Recorder::new(recording_dir, record),
        CombatFeed::new(events, show_others),
        health,
    );

    if let Some(path) = std::env::var_os(TRACE_ENV).map(PathBuf::from) {
        let trace = path.clone();
        return match spawn(move || TraceSource::from_path(trace), tracker, false) {
            Ok(()) => Mode::Replay(path),
            Err(error) => Mode::Demo(format!("trace {} is not readable: {error}", path.display())),
        };
    }
    start_live(tracker)
}

#[cfg(windows)]
fn start_live(tracker: FlowTracker) -> Mode {
    let open = || {
        neha_capture::WinDivertSource::open(neha_capture::CaptureConfig {
            filter: LIVE_FILTER.to_owned(),
            ..Default::default()
        })
    };
    match spawn(open, tracker, true) {
        Ok(()) => Mode::Live,
        Err(error) => Mode::Demo(format!("WinDivert capture is not available: {error}")),
    }
}

#[cfg(not(windows))]
fn start_live(_tracker: FlowTracker) -> Mode {
    Mode::Demo("live capture is only available on Windows".to_owned())
}

// The source is opened inside its own thread because capture handles are not
// guaranteed to be `Send`; only the outcome crosses back. `timer` gives up holes on the
// wall clock too, which only matches capture times on a live source.
fn spawn<S, F>(open: F, mut tracker: FlowTracker, timer: bool) -> Result<(), String>
where
    S: PacketSource,
    F: FnOnce() -> Result<S, CaptureError> + Send + 'static,
{
    let (opened, outcome) = mpsc::channel();
    thread::Builder::new()
        .name("neha-capture".to_owned())
        .spawn(move || match open() {
            Ok(source) => {
                let _ = opened.send(Ok(()));
                if timer {
                    run_with_timer(source, tracker);
                } else {
                    run(source, &mut tracker);
                }
            }
            Err(error) => {
                let _ = opened.send(Err(error.to_string()));
            }
        })
        .map_err(|error| error.to_string())?;
    outcome
        .recv_timeout(OPEN_TIMEOUT)
        .map_err(|error| format!("capture source did not open: {error}"))?
}

fn run(source: impl PacketSource, tracker: &mut FlowTracker) {
    read(source, |segment| {
        tracker.push(segment);
        true
    });
    tracker.finish();
}

// A capture source blocks until a packet comes, so the flows are decoded on a thread of
// their own that can wake up without one.
fn run_with_timer(source: impl PacketSource, mut tracker: FlowTracker) {
    let (segments, incoming) = mpsc::channel::<CapturedSegment>();
    let decoding = thread::Builder::new()
        .name("neha-decode".to_owned())
        .spawn(move || {
            loop {
                match incoming.recv_timeout(Duration::from_millis(EXPIRE_INTERVAL_MS)) {
                    Ok(segment) => tracker.push(segment),
                    Err(mpsc::RecvTimeoutError::Timeout) => tracker.expire(wall_clock_ms()),
                    Err(mpsc::RecvTimeoutError::Disconnected) => break,
                }
            }
            tracker.finish();
        });
    let decoding = match decoding {
        Ok(decoding) => decoding,
        Err(error) => {
            log::error!("capture: decode thread did not start: {error}");
            return;
        }
    };
    read(source, |segment| segments.send(segment).is_ok());
    drop(segments);
    if decoding.join().is_err() {
        log::error!("capture: decode thread stopped on a panic");
    }
}

/// Hands every segment of `source` to `push` until the source ends or `push` refuses one.
fn read(mut source: impl PacketSource, mut push: impl FnMut(CapturedSegment) -> bool) {
    let mut skipped_packets: u64 = 0;
    loop {
        match source.next_segment() {
            Ok(Some(segment)) => {
                if !push(segment) {
                    log::error!("capture: stopped, the decoder is gone");
                    break;
                }
            }
            Ok(None) => {
                log::info!("capture: source ended");
                break;
            }
            Err(CaptureError::Packet(error)) => {
                if skipped_packets == 0 {
                    log::warn!("capture: skipping packets that do not parse, first: {error}");
                }
                skipped_packets += 1;
            }
            Err(error) => {
                log::error!("capture: stopped: {error}");
                break;
            }
        }
    }
    log::info!("capture: thread finished, skipped packets={skipped_packets}");
}

fn wall_clock_ms() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |duration| {
            duration.as_millis().try_into().unwrap_or(u64::MAX)
        })
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum FlowStatus {
    Unknown,
    Game,
    Tls,
    Failed,
    /// A route of a tunnel: its frames are counted on the session it carries.
    Tunnel,
}

#[derive(Debug, Clone, Copy)]
struct OpcodeStats {
    count: u64,
    min_len: usize,
    max_len: usize,
}

struct FlowState {
    decoder: Option<SessionDecoder>,
    status: FlowStatus,
    // Stays set after a framing failure so the rest of a game flow is still recorded.
    was_game: bool,
    segments: u64,
    bytes: u64,
    frames: u64,
    known_frames: u64,
    // Read after every push, so the counters outlive a decoder that is dropped.
    stream: StreamStats,
    established: bool,
    resyncing: bool,
    recorded_bytes: u64,
    opcodes: HashMap<[u8; 2], OpcodeStats>,
    records: u64,
    undecoded: HashMap<[u8; 2], u32>,
    // Records decoded before the flow counted as game traffic. A record implies a known
    // opcode, so this only ever holds the first few frames of a flow.
    pending: Vec<(u64, CombatRecord)>,
    changed: bool,
    last_seen_ms: u64,
    tunnel_session: Option<TunnelSessionId>,
    // The routes a tunnel session row is carried over.
    routes: Vec<FlowKey>,
}

impl FlowState {
    fn new() -> Self {
        Self {
            decoder: Some(SessionDecoder::new()),
            status: FlowStatus::Unknown,
            was_game: false,
            segments: 0,
            bytes: 0,
            frames: 0,
            known_frames: 0,
            stream: StreamStats::default(),
            established: false,
            resyncing: false,
            recorded_bytes: 0,
            opcodes: HashMap::new(),
            records: 0,
            undecoded: HashMap::new(),
            pending: Vec::new(),
            changed: false,
            last_seen_ms: 0,
            tunnel_session: None,
            routes: Vec::new(),
        }
    }

    fn tunnel_session(session: TunnelSessionId) -> Self {
        Self {
            decoder: None,
            tunnel_session: Some(session),
            ..Self::new()
        }
    }

    fn classify(&mut self) -> bool {
        let game = self.status == FlowStatus::Unknown
            && self.frames >= GAME_MIN_FRAMES
            && self.known_frames > 0;
        if game {
            self.status = FlowStatus::Game;
            self.was_game = true;
        }
        game
    }

    fn stop_decoding(&mut self, status: FlowStatus) {
        self.status = status;
        self.decoder = None;
        self.pending = Vec::new();
    }

    fn is_recordable(&self) -> bool {
        self.was_game
            || (self.status != FlowStatus::Tls && self.recorded_bytes < UNCLASSIFIED_RECORD_BYTES)
    }

    fn is_reportable(&self) -> bool {
        self.was_game || (self.status == FlowStatus::Unknown && self.frames >= GAME_MIN_FRAMES)
    }

    fn count_frame(&mut self, opcode: [u8; 2], payload_len: usize) {
        self.frames += 1;
        self.known_frames += u64::from(KNOWN_OPCODES.contains(&opcode));
        self.opcodes
            .entry(opcode)
            .and_modify(|stats| {
                stats.count += 1;
                stats.min_len = stats.min_len.min(payload_len);
                stats.max_len = stats.max_len.max(payload_len);
            })
            .or_insert(OpcodeStats {
                count: 1,
                min_len: payload_len,
                max_len: payload_len,
            });
    }

    fn decode(&mut self, frame: &GameFrame, timestamp_ms: u64) -> Vec<(u64, CombatRecord)> {
        let records = decode_frame(frame);
        self.records += records.len() as u64;
        let party = frame.opcode[1] == PARTY_FAMILY;
        if records.is_empty() && (party || DECODED_OPCODES.contains(&frame.opcode)) {
            let (level, logged) = if party {
                (log::Level::Info, PARTY_LOGGED_PER_OPCODE)
            } else {
                (log::Level::Debug, UNDECODED_LOGGED_PER_OPCODE)
            };
            let seen = self.undecoded.entry(frame.opcode).or_default();
            *seen += 1;
            if *seen <= logged {
                let shown = &frame.payload[..frame.payload.len().min(UNDECODED_LOGGED_BYTES)];
                let hex: String = shown.iter().map(|byte| format!("{byte:02X}")).collect();
                log::log!(
                    level,
                    "capture: undecoded {:02X}{:02X} len={} payload={hex}",
                    frame.opcode[0],
                    frame.opcode[1],
                    frame.payload.len()
                );
            }
        }
        records
            .into_iter()
            .map(|record| (timestamp_ms, record))
            .collect()
    }

    fn read_stream(&mut self, flow: &FlowKey) {
        if let Some(decoder) = &self.decoder {
            self.stream = decoder.totals();
            if let Some(diagnostics) = decoder.flow_diagnostics(flow) {
                self.established = diagnostics.established;
                self.resyncing = diagnostics.resyncing;
            }
        }
    }

    fn report(&self, flow: FlowKey) -> FlowReport {
        FlowReport {
            flow,
            status: self.status,
            established: self.established,
            resyncing: self.resyncing,
            segments: self.segments,
            bytes: self.bytes,
            frames: self.frames,
            records: self.records,
            tunnel_session: self.tunnel_session,
            routes: self.routes.len(),
            stream: self.stream,
        }
    }

    fn describe(&self, flow: FlowKey) -> String {
        self.describe_as(&format!("{} -> :{}", flow.source, flow.destination.port()))
    }

    fn describe_as(&self, label: &str) -> String {
        let mut opcodes: Vec<_> = self.opcodes.iter().collect();
        opcodes.sort_by(|left, right| right.1.count.cmp(&left.1.count).then(left.0.cmp(right.0)));
        let listed: Vec<String> = opcodes
            .iter()
            .take(REPORTED_OPCODES)
            .map(|(opcode, stats)| {
                format!(
                    "{:02X}{:02X}x{}[{}..{}]",
                    opcode[0], opcode[1], stats.count, stats.min_len, stats.max_len
                )
            })
            .collect();
        format!(
            "{label} status={:?} segments={} bytes={} frames={} {} records={} undecoded={} distinct_opcodes={} top=[{}]",
            self.status,
            self.segments,
            self.bytes,
            self.frames,
            describe_losses(&self.stream),
            self.records,
            self.undecoded.values().sum::<u32>(),
            self.opcodes.len(),
            listed.join(" ")
        )
    }
}

fn describe_losses(stream: &StreamStats) -> String {
    let mut totals = LossTotals::default();
    totals.add(stream);
    describe_totals(&totals)
}

fn describe_totals(totals: &LossTotals) -> String {
    format!(
        "gaps={} gap_bytes={} limit_resets={} resyncs={} discarded_bytes={} framing_errors={} last_loss_ms={:?}",
        totals.gaps,
        totals.gap_bytes,
        totals.limit_resets,
        totals.resyncs,
        totals.discarded_bytes,
        totals.framing_errors,
        totals.last_loss_ms
    )
}

// The framer only recognises TLS handshake records. A flow joined after its handshake
// starts with another record type, which would otherwise parse as a short game frame.
fn looks_like_tls(payload: &[u8]) -> bool {
    matches!(payload, [0x14..=0x17, 0x03, 0x00..=0x04, ..])
}

struct FlowTracker {
    flows: HashMap<FlowKey, FlowState>,
    // One for every tunnel route: a session's messages come over any of them.
    tunnel: TunnelDecoder,
    sessions: HashMap<TunnelSessionId, FlowState>,
    recorder: Recorder,
    feed: CombatFeed,
    health: CaptureHealth,
    closed_game: LossTotals,
    game_seen: bool,
    last_report_ms: u64,
    last_expire_ms: u64,
}

impl FlowTracker {
    fn new(recorder: Recorder, feed: CombatFeed, health: CaptureHealth) -> Self {
        Self {
            flows: HashMap::new(),
            tunnel: TunnelDecoder::new(),
            sessions: HashMap::new(),
            recorder,
            feed,
            health,
            closed_game: LossTotals::default(),
            game_seen: false,
            last_report_ms: 0,
            last_expire_ms: 0,
        }
    }

    // A route only carries a session's messages; what the session lost is counted there.
    fn game_totals(&self) -> LossTotals {
        let mut totals = self.closed_game;
        let streams = self
            .flows
            .values()
            .filter(|state| state.status != FlowStatus::Tunnel)
            .chain(self.sessions.values());
        for state in streams.filter(|state| state.was_game) {
            totals.add(&state.stream);
        }
        totals
    }

    fn publish(&self) {
        let mut flows: Vec<FlowReport> = self
            .flows
            .iter()
            .filter(|(_, state)| state.was_game)
            .map(|(flow, state)| state.report(*flow))
            .collect();
        flows.sort_by_key(|report| (report.flow.source, report.flow.destination));
        let mut sessions: Vec<FlowReport> = self
            .sessions
            .values()
            .filter(|state| state.was_game)
            .filter_map(|state| state.routes.first().map(|flow| state.report(*flow)))
            .collect();
        sessions.sort_by_key(|report| report.tunnel_session);
        flows.extend(sessions);
        self.health.publish(CaptureDiagnostics {
            totals: self.game_totals(),
            flows,
        });
    }

    fn push(&mut self, segment: CapturedSegment) {
        let now_ms = segment.timestamp_ms;
        let flow = segment.flow;
        if flow.source.ip().is_loopback() {
            return;
        }
        if !self.flows.contains_key(&flow) && self.flows.len() >= MAX_FLOWS {
            self.evict(now_ms);
        }
        self.recorder.sync(now_ms);

        let closing = segment.flags.fin || segment.flags.rst;
        let state = self.flows.entry(flow).or_insert_with(FlowState::new);
        let first_payload = state.bytes == 0 && !segment.payload.is_empty();
        state.segments += 1;
        state.bytes += segment.payload.len() as u64;
        state.last_seen_ms = now_ms;
        state.changed = true;
        if state.is_recordable() {
            state.recorded_bytes += self.recorder.write(&segment);
        }
        if first_payload && looks_like_tls(&segment.payload) {
            state.stop_decoding(FlowStatus::Tls);
        } else if first_payload && is_tunnel_stream(&segment.payload) {
            log::info!(
                "capture: tunnel route {} -> :{}",
                flow.source,
                flow.destination.port()
            );
            state.stop_decoding(FlowStatus::Tunnel);
        }

        let mut republish = false;
        if state.status == FlowStatus::Tunnel {
            let events = self.tunnel.push(segment);
            republish |= self.tunnel_events(events, now_ms);
        } else if let Some(decoder) = state.decoder.as_mut() {
            let decoded = decoder.push_s2c(segment);
            republish |= self.flow_events(flow, decoded, now_ms);
        }

        if closing && let Some(state) = self.flows.remove(&flow) {
            if state.is_reportable() {
                log::info!("capture: flow closed: {}", state.describe(flow));
            }
            if state.was_game {
                if state.status != FlowStatus::Tunnel {
                    self.closed_game.add(&state.stream);
                }
                republish = true;
            }
        }
        if republish {
            self.publish();
        }
        if now_ms.saturating_sub(self.last_expire_ms) >= EXPIRE_INTERVAL_MS {
            self.expire(now_ms);
        }
        if now_ms.saturating_sub(self.last_report_ms) >= REPORT_INTERVAL_MS {
            self.report(now_ms);
        }
    }

    /// Gives up the holes that waited long enough at capture time `now_ms`, on flows and
    /// tunnel sessions that went quiet, and decodes what was held behind them.
    fn expire(&mut self, now_ms: u64) {
        self.last_expire_ms = now_ms;
        let mut republish = false;
        let flows: Vec<FlowKey> = self
            .flows
            .iter()
            .filter(|(_, state)| state.decoder.is_some())
            .map(|(flow, _)| *flow)
            .collect();
        for flow in flows {
            let Some(decoder) = self
                .flows
                .get_mut(&flow)
                .and_then(|state| state.decoder.as_mut())
            else {
                continue;
            };
            let decoded = decoder.expire(now_ms);
            if decoded.as_ref().is_ok_and(Vec::is_empty) {
                continue;
            }
            republish |= self.flow_events(flow, decoded, now_ms);
        }
        if !self.sessions.is_empty() {
            let events = self.tunnel.expire(now_ms);
            if !events.is_empty() {
                republish |= self.tunnel_events(events, now_ms);
            }
        }
        if republish {
            self.publish();
        }
    }

    /// Takes what the decoder of a direct flow made of its bytes. Returns whether the
    /// published diagnostics are out of date.
    fn flow_events(
        &mut self,
        flow: FlowKey,
        decoded: Result<Vec<SessionEvent>, SessionError>,
        now_ms: u64,
    ) -> bool {
        let Some(state) = self.flows.get_mut(&flow) else {
            return false;
        };
        let mut stop_decoding = None;
        let mut records = Vec::new();
        let mut given_up = Vec::new();
        let losses_before = state.stream.last_loss_ms;
        let was_game = state.was_game;
        match decoded {
            Ok(events) => {
                for event in events {
                    match event {
                        SessionEvent::Frame { frame, .. } => {
                            state.count_frame(frame.opcode, frame.payload.len());
                            records.extend(state.decode(&frame, now_ms));
                        }
                        SessionEvent::Gap {
                            expected_sequence,
                            received_sequence,
                            ..
                        } => given_up.push(received_sequence.wrapping_sub(expected_sequence)),
                        SessionEvent::TlsRecord { .. } if state.frames == 0 => {
                            stop_decoding = Some(FlowStatus::Tls);
                        }
                        SessionEvent::TlsRecord { .. } | SessionEvent::Closed { .. } => {}
                    }
                }
            }
            Err(error) => {
                if state.was_game {
                    log::warn!("capture: game flow {} lost framing: {error}", flow.source);
                } else {
                    log::debug!("capture: flow {} is not game framing: {error}", flow.source);
                }
                stop_decoding = Some(FlowStatus::Failed);
            }
        }
        state.read_stream(&flow);
        for bytes in given_up {
            if state.was_game {
                log::info!(
                    "capture: game flow {} gave up {bytes} bytes after waiting {GAP_TIMEOUT_MS} ms for them",
                    flow.source
                );
            } else {
                log::debug!("capture: flow {} gave up {bytes} bytes", flow.source);
            }
        }
        if let Some(status) = stop_decoding {
            state.stop_decoding(status);
        } else if state.classify() {
            log::info!("capture: game flow candidate: {}", state.describe(flow));
        }
        let lost = state.was_game && state.stream.last_loss_ms != losses_before;
        if lost {
            log::info!(
                "capture: game flow {} lost data: {}",
                flow.source,
                describe_losses(&state.stream)
            );
        }
        self.game_seen |= state.was_game;
        match state.status {
            FlowStatus::Game => self.feed.apply(state.pending.drain(..).chain(records)),
            FlowStatus::Unknown => state.pending.extend(records),
            FlowStatus::Tls | FlowStatus::Failed | FlowStatus::Tunnel => {}
        }
        lost || state.was_game != was_game
    }

    /// Takes what the tunnel decoder made of the routes' bytes, one meter stream per
    /// session. Returns whether the published diagnostics are out of date.
    fn tunnel_events(&mut self, events: Vec<TunnelEvent>, now_ms: u64) -> bool {
        let mut records: BTreeMap<TunnelSessionId, Vec<(u64, CombatRecord)>> = BTreeMap::new();
        let mut given_up = Vec::new();
        for event in events {
            match event {
                TunnelEvent::Frame { session, frame } => {
                    if !self.sessions.contains_key(&session) {
                        log::info!("capture: tunnel session {session} opened");
                        if self.sessions.len() >= MAX_FLOWS {
                            self.sessions.retain(|_, state| {
                                state.was_game
                                    || now_ms.saturating_sub(state.last_seen_ms) < STALE_FLOW_MS
                            });
                        }
                    }
                    let state = self
                        .sessions
                        .entry(session)
                        .or_insert_with(|| FlowState::tunnel_session(session));
                    state.last_seen_ms = now_ms;
                    state.changed = true;
                    state.count_frame(frame.opcode, frame.payload.len());
                    let decoded = state.decode(&frame, now_ms);
                    records.entry(session).or_default().extend(decoded);
                }
                TunnelEvent::Gap {
                    session,
                    expected_sequence,
                    received_sequence,
                } => given_up.push((session, received_sequence.wrapping_sub(expected_sequence))),
                TunnelEvent::Closed { .. } => {}
            }
        }

        let diagnostics = self.tunnel.diagnostics();
        let mut republish = false;
        for diagnostics in diagnostics.sessions {
            let id = diagnostics.session;
            let Some(state) = self.sessions.get_mut(&id) else {
                continue;
            };
            let losses_before = state.stream.last_loss_ms;
            let was_game = state.was_game;
            state.stream = diagnostics.stats;
            state.segments = diagnostics.stats.reassembly.segments;
            state.bytes = diagnostics.stats.reassembly.bytes_in;
            state.established = diagnostics.established;
            state.resyncing = diagnostics.resyncing;
            state.routes = diagnostics.flows;
            for (_, messages) in given_up.iter().filter(|(session, _)| *session == id) {
                if state.was_game {
                    log::info!(
                        "capture: tunnel session {id} gave up {messages} messages after waiting {GAP_TIMEOUT_MS} ms for them"
                    );
                } else {
                    log::debug!("capture: tunnel session {id} gave up {messages} messages");
                }
            }
            if diagnostics.rejected && state.status == FlowStatus::Unknown {
                log::debug!("capture: tunnel session {id} is not game framing");
                state.stop_decoding(FlowStatus::Failed);
            } else if state.classify() {
                log::info!(
                    "capture: game tunnel session candidate: {}",
                    state.describe_as(&format!(
                        "tunnel session {id} routes={}",
                        state.routes.len()
                    ))
                );
            }
            let lost = state.was_game && state.stream.last_loss_ms != losses_before;
            if lost {
                log::info!(
                    "capture: tunnel session {id} lost data: {}",
                    describe_losses(&state.stream)
                );
            }
            republish |= lost || state.was_game != was_game;
            self.game_seen |= state.was_game;
            let decoded = records.remove(&id).unwrap_or_default();
            match state.status {
                FlowStatus::Game => self.feed.apply(state.pending.drain(..).chain(decoded)),
                FlowStatus::Unknown => state.pending.extend(decoded),
                FlowStatus::Tls | FlowStatus::Failed | FlowStatus::Tunnel => {}
            }
        }
        for route in diagnostics.flows {
            let carries_game = route
                .session
                .and_then(|session| self.sessions.get(&session))
                .is_some_and(|session| session.was_game);
            if let Some(state) = self.flows.get_mut(&route.flow) {
                republish |= carries_game && !state.was_game;
                state.was_game |= carries_game;
                state.tunnel_session = route.session;
                state.stream.reassembly = route.reassembly;
            }
        }
        republish
    }

    fn report(&mut self, now_ms: u64) {
        self.last_report_ms = now_ms;
        let mut counts = [0usize; 5];
        for (flow, state) in &mut self.flows {
            counts[state.status as usize] += 1;
            if state.changed && state.is_reportable() {
                log::info!("capture: {}", state.describe(*flow));
            }
            state.changed = false;
        }
        for (id, state) in &mut self.sessions {
            if state.changed && state.is_reportable() {
                log::info!(
                    "capture: {}",
                    state.describe_as(&format!(
                        "tunnel session {id} routes={}",
                        state.routes.len()
                    ))
                );
            }
            state.changed = false;
        }
        log::debug!(
            "capture: flows unknown={} game={} tls={} failed={} tunnel={} sessions={} recording={}",
            counts[FlowStatus::Unknown as usize],
            counts[FlowStatus::Game as usize],
            counts[FlowStatus::Tls as usize],
            counts[FlowStatus::Failed as usize],
            counts[FlowStatus::Tunnel as usize],
            self.sessions.len(),
            self.recorder.is_open()
        );
        if self.game_seen {
            log::info!(
                "capture: game flow losses {}",
                describe_totals(&self.game_totals())
            );
        }
        self.publish();
        self.recorder.flush();
    }

    fn evict(&mut self, now_ms: u64) {
        self.flows.retain(|_, state| {
            state.was_game || now_ms.saturating_sub(state.last_seen_ms) < STALE_FLOW_MS
        });
        if self.flows.len() >= MAX_FLOWS {
            self.flows.retain(|_, state| state.was_game);
        }
    }

    fn finish(&mut self) {
        for (flow, state) in &self.flows {
            if state.is_reportable() {
                log::info!("capture: final: {}", state.describe(*flow));
            }
        }
        for (id, state) in &self.sessions {
            if state.is_reportable() {
                log::info!(
                    "capture: final: {}",
                    state.describe_as(&format!(
                        "tunnel session {id} routes={}",
                        state.routes.len()
                    ))
                );
            }
        }
        log::info!(
            "capture: final game flow losses {}",
            describe_totals(&self.game_totals())
        );
        self.publish();
        self.recorder.close();
    }
}

struct Recorder {
    dir: PathBuf,
    enabled: Arc<AtomicBool>,
    file: Option<(BufWriter<File>, PathBuf)>,
    written: u64,
}

impl Recorder {
    fn new(dir: PathBuf, enabled: Arc<AtomicBool>) -> Self {
        Self {
            dir,
            enabled,
            file: None,
            written: 0,
        }
    }

    fn is_open(&self) -> bool {
        self.file.is_some()
    }

    fn sync(&mut self, now_ms: u64) {
        let enabled = self.enabled.load(Ordering::Relaxed);
        if enabled && self.file.is_none() {
            self.open(now_ms);
        } else if !enabled && self.file.is_some() {
            self.close();
        }
    }

    fn open(&mut self, now_ms: u64) {
        let path = self.dir.join(format!("capture-{now_ms}.jsonl"));
        let created = std::fs::create_dir_all(&self.dir).and_then(|()| File::create(&path));
        match created {
            Ok(file) => {
                log::info!("capture: recording to {}", path.display());
                self.written = 0;
                self.file = Some((BufWriter::new(file), path));
            }
            Err(error) => {
                log::error!("capture: recording to {} failed: {error}", path.display());
                self.enabled.store(false, Ordering::Relaxed);
            }
        }
    }

    fn write(&mut self, segment: &CapturedSegment) -> u64 {
        let Some((writer, _)) = self.file.as_mut() else {
            return 0;
        };
        let result = serde_json::to_writer(&mut *writer, segment)
            .map_err(std::io::Error::from)
            .and_then(|()| writer.write_all(b"\n"));
        if let Err(error) = result {
            log::error!("capture: recording stopped: {error}");
            self.enabled.store(false, Ordering::Relaxed);
            self.close();
            return 0;
        }
        let payload = segment.payload.len() as u64;
        self.written += payload;
        if self.written >= MAX_RECORDING_BYTES {
            log::warn!("capture: recording reached {MAX_RECORDING_BYTES} payload bytes, stopping");
            self.enabled.store(false, Ordering::Relaxed);
            self.close();
        }
        payload
    }

    fn flush(&mut self) {
        if let Some((writer, _)) = self.file.as_mut() {
            let _ = writer.flush();
        }
    }

    fn close(&mut self) {
        if let Some((mut writer, path)) = self.file.take() {
            let _ = writer.flush();
            log::info!(
                "capture: recording closed: {} ({} payload bytes)",
                path.display(),
                self.written
            );
        }
    }
}

#[cfg(test)]
mod tests {
    use std::net::SocketAddr;

    use neha_capture::TcpFlags;
    use neha_core::CombatEvent;

    use super::*;

    fn frame(opcode: [u8; 2], payload: &[u8]) -> Vec<u8> {
        let body_len = opcode.len() + payload.len();
        assert!(body_len + 4 < 0x80, "test frames use a one-byte length");
        let mut bytes = vec![(body_len + 4) as u8];
        bytes.extend_from_slice(&opcode);
        bytes.extend_from_slice(payload);
        bytes
    }

    struct Stream {
        flow: FlowKey,
        sequence: u32,
        timestamp_ms: u64,
    }

    impl Stream {
        fn new(source: &str) -> Self {
            Self {
                flow: FlowKey {
                    source: source.parse::<SocketAddr>().unwrap(),
                    destination: "192.168.0.10:50000".parse().unwrap(),
                },
                sequence: 1_000,
                timestamp_ms: 1,
            }
        }

        fn segment(&mut self, payload: Vec<u8>) -> CapturedSegment {
            let segment = CapturedSegment {
                timestamp_ms: self.timestamp_ms,
                flow: self.flow,
                sequence_number: self.sequence,
                flags: TcpFlags {
                    ack: true,
                    ..TcpFlags::default()
                },
                payload,
            };
            self.sequence = self.sequence.wrapping_add(segment.payload.len() as u32);
            self.timestamp_ms += 1;
            segment
        }
    }

    fn tracker(dir: PathBuf, record: bool) -> FlowTracker {
        tracker_with_events(dir, record).0
    }

    fn tracker_with_events(
        dir: PathBuf,
        record: bool,
    ) -> (FlowTracker, mpsc::Receiver<FeedMessage>) {
        let (sink, events) = mpsc::channel();
        let tracker = FlowTracker::new(
            Recorder::new(dir, Arc::new(AtomicBool::new(record))),
            CombatFeed::new(sink, Arc::new(AtomicBool::new(true))),
            CaptureHealth::default(),
        );
        (tracker, events)
    }

    fn game_stream(tracker: &mut FlowTracker) -> Stream {
        let mut stream = Stream::new("203.0.113.7:13328");
        for _ in 0..40 {
            tracker.push(stream.segment(hit(90, 100, 50)));
        }
        assert_eq!(tracker.flows[&stream.flow].status, FlowStatus::Game);
        stream
    }

    fn loss_on_a_game_flow(tracker: &mut FlowTracker) -> Stream {
        let mut stream = game_stream(tracker);
        stream.sequence = stream.sequence.wrapping_add(100);
        tracker.push(stream.segment(hit(90, 100, 60)));
        stream.timestamp_ms += GAP_TIMEOUT_MS;
        tracker.push(stream.segment(hit(90, 100, 70)));
        stream
    }

    fn local_player(actor: u8, name: &str, job: u8) -> Vec<u8> {
        let mut payload = vec![actor, 0, 0, 0, 0, 0, name.len() as u8];
        payload.extend(name.as_bytes());
        payload.extend([0, 0, job]);
        frame([0x33, 0x36], &payload)
    }

    // Ids and damage stay below 0x80 so each one is a single varint byte.
    fn hit(target: u8, actor: u8, damage: u8) -> Vec<u8> {
        let mut payload = vec![target, 4, 0, actor];
        payload.extend(11_020_345u32.to_le_bytes());
        payload.extend([5, 2]);
        payload.extend([0; 8]);
        payload.extend([7, damage, 0, 0]);
        frame([0x04, 0x38], &payload)
    }

    const TUNNEL_SESSION: [u8; 16] = [7; 16];

    // One data message of a tunnel route: header, then type, session, sequence and payload fields.
    fn tunnel_message(sequence: u16, payload: &[u8]) -> Vec<u8> {
        let mut body = vec![0x05, 0x01, 1, 9, 0x05, 0x03, 16];
        body.extend(TUNNEL_SESSION);
        body.extend([0x05, 0x22, 2]);
        body.extend(sequence.to_le_bytes());
        body.extend([0x09, 0x23]);
        body.extend((payload.len() as u16).to_le_bytes());
        body.extend(payload);
        let mut bytes = vec![0x01];
        bytes.extend((body.len() as u16).to_le_bytes());
        bytes.push(0);
        bytes.extend(body);
        bytes
    }

    fn hits_received(events: &mpsc::Receiver<FeedMessage>) -> Vec<u64> {
        events
            .try_iter()
            .filter_map(|message| match message {
                FeedMessage::Hits(hits) => Some(hits),
                _ => None,
            })
            .flatten()
            .filter_map(|hit| hit.event.map(|event| event.damage))
            .collect()
    }

    fn scratch_dir(name: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("neha-live-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        dir
    }

    #[test]
    fn framed_flow_becomes_game_and_counts_opcodes() {
        let mut tracker = tracker(scratch_dir("game"), false);
        let mut stream = Stream::new("203.0.113.7:13328");
        let mut payload = Vec::new();
        for index in 0..4u8 {
            payload.extend(frame([0x04, 0x38], &vec![index; usize::from(index) + 1]));
        }
        tracker.push(stream.segment(payload));
        assert_eq!(tracker.flows[&stream.flow].status, FlowStatus::Unknown);

        // A frame split across two segments still counts once.
        let split = frame([0x00, 0x8D], &[1, 2, 3, 4, 5, 6]);
        tracker.push(stream.segment(split[..3].to_vec()));
        tracker.push(stream.segment(split[3..].to_vec()));

        let state = &tracker.flows[&stream.flow];
        assert_eq!(state.status, FlowStatus::Game);
        assert_eq!(state.frames, 5);
        let damage = state.opcodes[&[0x04, 0x38]];
        assert_eq!((damage.count, damage.min_len, damage.max_len), (4, 1, 4));
        assert_eq!(state.opcodes[&[0x00, 0x8D]].count, 1);
    }

    #[test]
    fn game_flow_feeds_the_meter_including_frames_seen_before_classification() {
        let (mut tracker, events) = tracker_with_events(scratch_dir("feed"), false);
        let mut stream = Stream::new("203.0.113.7:13328");
        tracker.push(stream.segment(local_player(100, "Neha", 26)));
        tracker.push(stream.segment(hit(90, 100, 50)));
        assert!(events.try_recv().is_err(), "flow is not classified yet");

        for damage in [60, 70, 80] {
            tracker.push(stream.segment(hit(90, 100, damage)));
        }
        // A monster hitting the named player stays out.
        tracker.push(stream.segment(hit(100, 90, 99)));

        let mut received: Vec<CombatEvent> = Vec::new();
        let mut local_player = None;
        for message in events.try_iter() {
            match message {
                FeedMessage::Hits(hits) => {
                    received.extend(hits.into_iter().filter_map(|hit| hit.event));
                }
                FeedMessage::LocalPlayer(name) => local_player = Some(name),
                _ => {}
            }
        }
        assert_eq!(local_player.as_deref(), Some("Neha"));
        let damage: Vec<u64> = received.iter().map(|event| event.damage).collect();
        assert_eq!(damage, [50, 60, 70, 80]);
        assert!(received.iter().all(|event| event.source.name == "Neha"));
        assert_eq!(received[0].source.class_name, "Sorcerer");
        assert_eq!(received[0].timestamp_ms, 2);
        assert!(tracker.flows[&stream.flow].pending.is_empty());
    }

    #[test]
    fn frames_the_decoder_rejects_are_counted_apart_from_unrelated_opcodes() {
        let mut tracker = tracker(scratch_dir("undecoded"), false);
        let mut stream = Stream::new("203.0.113.7:13328");
        for _ in 0..3 {
            tracker.push(stream.segment(hit(90, 100, 50)));
        }
        // A damage frame cut short, and an opcode the decoder has no layout for.
        tracker.push(stream.segment(frame([0x04, 0x38], &[90, 4, 0])));
        tracker.push(stream.segment(frame([0x00, 0x8D], &[1, 2, 3])));

        let state = &tracker.flows[&stream.flow];
        assert_eq!(state.records, 3);
        assert_eq!(state.undecoded[&[0x04, 0x38]], 1);
        assert_eq!(state.undecoded.len(), 1);
    }

    #[test]
    fn party_frames_without_a_layout_are_counted_as_undecoded() {
        let mut tracker = tracker(scratch_dir("party"), false);
        let mut stream = Stream::new("203.0.113.7:13328");
        tracker.push(stream.segment(frame([0x1D, 0x97], &[1, 2, 3])));
        tracker.push(stream.segment(frame([0x1D, 0x96], &[1, 2, 3])));

        let state = &tracker.flows[&stream.flow];
        assert_eq!(state.undecoded[&[0x1D, 0x97]], 1);
        assert_eq!(state.undecoded.len(), 1);
    }

    #[test]
    fn frames_of_an_unclassified_flow_never_reach_the_meter() {
        let (mut tracker, events) = tracker_with_events(scratch_dir("unfed"), false);
        let mut stream = Stream::new("203.0.113.9:9000");
        tracker.push(stream.segment(hit(90, 100, 50)));
        tracker.push(stream.segment(vec![0x02, 0xAA, 0xBB]));

        let state = &tracker.flows[&stream.flow];
        assert_eq!(state.status, FlowStatus::Failed);
        assert!(state.pending.is_empty());
        assert!(events.try_recv().is_err());
    }

    #[test]
    fn tls_flow_is_dropped_from_decoding_and_recording() {
        let mut tracker = tracker(scratch_dir("tls"), false);
        let mut stream = Stream::new("203.0.113.8:443");
        let mut record = vec![0x17, 0x03, 0x03, 0x00, 0x04];
        record.extend([9, 9, 9, 9]);
        tracker.push(stream.segment(record));

        let state = &tracker.flows[&stream.flow];
        assert_eq!(state.status, FlowStatus::Tls);
        assert!(state.decoder.is_none());
        assert!(!state.is_recordable());
    }

    #[test]
    fn frames_without_a_known_opcode_do_not_make_a_game_flow() {
        let mut tracker = tracker(scratch_dir("unknown"), false);
        let mut stream = Stream::new("203.0.113.9:9000");
        for index in 0..12u8 {
            tracker.push(stream.segment(frame([0xAA, 0xBB], &[index; 4])));
        }

        let state = &tracker.flows[&stream.flow];
        assert_eq!(state.status, FlowStatus::Unknown);
        assert_eq!(state.frames, 12);
        assert!(!state.was_game);
    }

    #[test]
    fn bytes_given_up_on_a_game_flow_are_a_loss_the_meter_can_see() {
        let mut tracker = tracker(scratch_dir("gap"), false);
        let stream = loss_on_a_game_flow(&mut tracker);

        let state = &tracker.flows[&stream.flow];
        assert_eq!(state.status, FlowStatus::Game);
        let reassembly = state.stream.reassembly;
        assert_eq!((reassembly.gaps, reassembly.gap_bytes), (1, 100));
        let totals = tracker.health.totals();
        assert_eq!((totals.gaps, totals.gap_bytes), (1, 100));
        assert_eq!(totals.last_loss_ms, Some(stream.timestamp_ms - 1));
    }

    #[test]
    fn established_game_flow_resynchronises_after_a_framing_error() {
        let mut tracker = tracker(scratch_dir("resync"), false);
        let mut stream = game_stream(&mut tracker);
        tracker.push(stream.segment(vec![0x02, 0xAA, 0xBB]));
        for damage in [60, 70, 80] {
            tracker.push(stream.segment(hit(90, 100, damage)));
        }

        let state = &tracker.flows[&stream.flow];
        assert_eq!(state.status, FlowStatus::Game);
        assert!(state.decoder.is_some());
        assert_eq!(state.stream.framing.errors, 1);
        assert_eq!(state.stream.framing.resyncs, 1);
        let totals = tracker.health.totals();
        assert_eq!((totals.framing_errors, totals.resyncs), (1, 1));
        assert!(totals.last_loss_ms.is_some());
    }

    #[test]
    fn diagnostics_list_game_flows_and_keep_the_losses_of_closed_ones() {
        let mut tracker = tracker(scratch_dir("diagnostics"), false);
        let mut stream = loss_on_a_game_flow(&mut tracker);
        let mut other = Stream::new("203.0.113.9:9000");
        tracker.push(other.segment(frame([0xAA, 0xBB], &[1, 2, 3])));

        let diagnostics = tracker.health.diagnostics();
        assert_eq!(diagnostics.flows.len(), 1);
        let flow = &diagnostics.flows[0];
        assert_eq!((flow.flow, flow.status), (stream.flow, FlowStatus::Game));
        assert_eq!(flow.stream.reassembly.gaps, 1);
        assert!(flow.established);

        let mut closing = stream.segment(Vec::new());
        closing.flags.fin = true;
        tracker.push(closing);
        let diagnostics = tracker.health.diagnostics();
        assert!(diagnostics.flows.is_empty());
        assert_eq!(diagnostics.totals.gaps, 1);
    }

    #[test]
    fn encounter_is_lossy_when_the_last_loss_is_at_or_after_its_start() {
        let totals = LossTotals {
            gaps: 1,
            gap_bytes: 100,
            last_loss_ms: Some(5_000),
            ..LossTotals::default()
        };

        assert!(totals.state(Some(4_000)).lossy);
        assert!(totals.state(Some(5_000)).lossy);
        assert!(!totals.state(Some(5_001)).lossy);
        assert!(!totals.state(None).lossy, "nothing is being counted");
        assert!(!LossTotals::default().state(Some(0)).lossy);
        assert_eq!(
            totals.state(Some(4_000)),
            CaptureState {
                lossy: true,
                gaps: 1,
                gap_bytes: 100,
                resyncs: 0,
                discarded_bytes: 0,
                last_loss_ms: Some(5_000),
            }
        );
    }

    #[test]
    fn invalid_framing_fails_the_flow_without_panicking() {
        let mut tracker = tracker(scratch_dir("failed"), false);
        let mut stream = Stream::new("203.0.113.9:9000");
        // An encoded length below four cannot be a frame.
        tracker.push(stream.segment(vec![0x02, 0xAA, 0xBB]));
        tracker.push(stream.segment(vec![0x02, 0xAA, 0xBB]));

        let state = &tracker.flows[&stream.flow];
        assert_eq!(state.status, FlowStatus::Failed);
        assert_eq!(state.segments, 2);
        assert_eq!(
            state.stream.framing.errors, 1,
            "counters are read before the decoder goes"
        );
    }

    #[test]
    fn recording_replays_to_the_same_statistics() {
        let dir = scratch_dir("record");
        let mut recording = tracker(dir.clone(), true);
        let mut stream = Stream::new("203.0.113.7:13328");
        for index in 0..6u8 {
            recording.push(stream.segment(frame([0x04, 0x38], &[index; 8])));
        }
        recording.finish();

        let trace = std::fs::read_dir(&dir)
            .unwrap()
            .next()
            .unwrap()
            .unwrap()
            .path();
        let mut replayed = tracker(scratch_dir("replay"), false);
        run(TraceSource::from_path(&trace).unwrap(), &mut replayed);

        let state = &replayed.flows[&stream.flow];
        assert_eq!(state.status, FlowStatus::Game);
        assert_eq!(state.opcodes[&[0x04, 0x38]].count, 6);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn unclassified_flows_are_only_sampled_when_recording() {
        let dir = scratch_dir("sample");
        let mut tracker = tracker(dir.clone(), true);
        let mut stream = Stream::new("203.0.113.9:9000");
        tracker.push(stream.segment(vec![0x02, 0xAA, 0xBB]));
        for _ in 0..40 {
            tracker.push(stream.segment(vec![0x55; 16 * 1024]));
        }

        let state = &tracker.flows[&stream.flow];
        assert_eq!(state.status, FlowStatus::Failed);
        assert!(state.recorded_bytes >= UNCLASSIFIED_RECORD_BYTES);
        assert!(state.recorded_bytes < UNCLASSIFIED_RECORD_BYTES + 32 * 1024);
        tracker.finish();
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn tunnel_routes_feed_the_meter_as_one_session() {
        let (mut tracker, events) = tracker_with_events(scratch_dir("tunnel"), false);
        tracker.feed.apply([(0, CombatRecord::LocalActor(100))]);
        let mut first = Stream::new("198.51.100.4:20001");
        let mut second = Stream::new("198.51.100.5:20002");
        for sequence in 0..8u16 {
            let message = tunnel_message(sequence, &hit(90, 100, 10 + sequence as u8));
            tracker.push(first.segment(message.clone()));
            tracker.push(second.segment(message));
        }

        assert_eq!(tracker.flows[&first.flow].status, FlowStatus::Tunnel);
        assert_eq!(tracker.flows[&second.flow].status, FlowStatus::Tunnel);
        let session = &tracker.sessions[&TunnelSessionId(TUNNEL_SESSION)];
        assert_eq!(session.status, FlowStatus::Game);
        assert_eq!(
            session.frames, 8,
            "a message both routes carry is one frame"
        );
        assert_eq!(hits_received(&events), (10..18).collect::<Vec<u64>>());

        let diagnostics = tracker.health.diagnostics();
        let sessions: Vec<&FlowReport> = diagnostics
            .flows
            .iter()
            .filter(|report| report.routes > 0)
            .collect();
        assert_eq!(sessions.len(), 1);
        assert_eq!(sessions[0].status, FlowStatus::Game);
        assert_eq!(sessions[0].routes, 2);
        assert_eq!(
            sessions[0].tunnel_session,
            Some(TunnelSessionId(TUNNEL_SESSION))
        );
        let routes = diagnostics
            .flows
            .iter()
            .filter(|report| report.status == FlowStatus::Tunnel)
            .count();
        assert_eq!(routes, 2);
    }

    #[test]
    fn hole_on_a_quiet_game_flow_is_given_up_by_the_timer() {
        let (mut tracker, events) = tracker_with_events(scratch_dir("expire"), false);
        tracker.feed.apply([(0, CombatRecord::LocalActor(100))]);
        let mut stream = game_stream(&mut tracker);
        let _ = hits_received(&events);
        stream.sequence = stream.sequence.wrapping_add(100);
        tracker.push(stream.segment(hit(90, 100, 60)));
        assert!(hits_received(&events).is_empty(), "held behind the hole");

        tracker.expire(stream.timestamp_ms + GAP_TIMEOUT_MS);

        assert_eq!(tracker.flows[&stream.flow].stream.reassembly.gaps, 1);
        assert_eq!(tracker.health.totals().gaps, 1);
        assert_eq!(
            tracker.health.totals().last_loss_ms,
            Some(stream.timestamp_ms + GAP_TIMEOUT_MS)
        );
        tracker.push(stream.segment(hit(90, 100, 70)));
        assert_eq!(
            hits_received(&events),
            [60, 70],
            "framing resumes after the hole"
        );
    }

    #[test]
    fn hole_in_a_quiet_tunnel_session_is_given_up_by_the_timer() {
        let (mut tracker, events) = tracker_with_events(scratch_dir("tunnel-expire"), false);
        let mut route = Stream::new("198.51.100.4:20001");
        for sequence in 0..8u16 {
            tracker.push(route.segment(tunnel_message(sequence, &hit(90, 100, 10))));
        }
        let _ = hits_received(&events);
        tracker.push(route.segment(tunnel_message(9, &hit(90, 100, 60))));
        assert!(
            hits_received(&events).is_empty(),
            "held behind the missing message"
        );

        tracker.expire(route.timestamp_ms + GAP_TIMEOUT_MS);

        let session = &tracker.sessions[&TunnelSessionId(TUNNEL_SESSION)];
        assert_eq!(session.stream.reassembly.gaps, 1);
        assert_eq!(tracker.health.totals().gaps, 1);
        assert!(tracker.health.totals().last_loss_ms.is_some());
    }
}
