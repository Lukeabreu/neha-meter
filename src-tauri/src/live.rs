//! Capture diagnostics: reassembles and frames inbound TCP flows, logs opcode statistics
//! and optionally records the raw segments. No combat event is decoded here yet.

use std::{
    collections::HashMap,
    fs::File,
    io::{BufWriter, Write},
    path::PathBuf,
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
        mpsc,
    },
    thread,
    time::Duration,
};

use neha_capture::{CaptureError, CapturedSegment, FlowKey, PacketSource, TraceSource};
use neha_protocol::{SessionDecoder, SessionEvent};

const TRACE_ENV: &str = "NEHA_TRACE";
#[cfg(windows)]
const LIVE_FILTER: &str = "inbound and tcp and !loopback";
const OPEN_TIMEOUT: Duration = Duration::from_secs(10);

const GAME_MIN_FRAMES: u64 = 5;
// Wire-order opcodes from the protocol registry. Almost any byte stream yields a few
// "frames", so a flow only counts as game traffic once one of these shows up.
const KNOWN_OPCODES: [[u8; 2]; 8] = [
    [0x04, 0x38],
    [0x05, 0x38],
    [0x33, 0x36],
    [0x44, 0x36],
    [0x45, 0x36],
    [0x41, 0x36],
    [0x04, 0x8D],
    [0x00, 0x8D],
];
const MAX_FLOWS: usize = 512;
const STALE_FLOW_MS: u64 = 60_000;
const REPORT_INTERVAL_MS: u64 = 10_000;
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

/// Starts the capture thread and reports which data source the app ended up with.
pub fn start(recording_dir: PathBuf, record: Arc<AtomicBool>) -> Mode {
    let tracker = FlowTracker::new(Recorder::new(recording_dir, record));

    if let Some(path) = std::env::var_os(TRACE_ENV).map(PathBuf::from) {
        let trace = path.clone();
        return match spawn(move || TraceSource::from_path(trace), tracker) {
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
    match spawn(open, tracker) {
        Ok(()) => Mode::Live,
        Err(error) => Mode::Demo(format!("WinDivert capture is not available: {error}")),
    }
}

#[cfg(not(windows))]
fn start_live(_tracker: FlowTracker) -> Mode {
    Mode::Demo("live capture is only available on Windows".to_owned())
}

// The source is opened inside its own thread because capture handles are not
// guaranteed to be `Send`; only the outcome crosses back.
fn spawn<S, F>(open: F, mut tracker: FlowTracker) -> Result<(), String>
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
                run(source, &mut tracker);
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

fn run(mut source: impl PacketSource, tracker: &mut FlowTracker) {
    let mut skipped_packets: u64 = 0;
    loop {
        match source.next_segment() {
            Ok(Some(segment)) => tracker.push(segment),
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
    tracker.finish();
    log::info!("capture: thread finished, skipped packets={skipped_packets}");
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum FlowStatus {
    Unknown,
    Game,
    Tls,
    Failed,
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
    gaps: u64,
    recorded_bytes: u64,
    opcodes: HashMap<[u8; 2], OpcodeStats>,
    changed: bool,
    last_seen_ms: u64,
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
            gaps: 0,
            recorded_bytes: 0,
            opcodes: HashMap::new(),
            changed: false,
            last_seen_ms: 0,
        }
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

    fn describe(&self, flow: FlowKey) -> String {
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
            "{} -> :{} status={:?} segments={} bytes={} frames={} gaps={} distinct_opcodes={} top=[{}]",
            flow.source,
            flow.destination.port(),
            self.status,
            self.segments,
            self.bytes,
            self.frames,
            self.gaps,
            self.opcodes.len(),
            listed.join(" ")
        )
    }
}

// The framer only recognises TLS handshake records. A flow joined after its handshake
// starts with another record type, which would otherwise parse as a short game frame.
fn looks_like_tls(payload: &[u8]) -> bool {
    matches!(payload, [0x14..=0x17, 0x03, 0x00..=0x04, ..])
}

struct FlowTracker {
    flows: HashMap<FlowKey, FlowState>,
    recorder: Recorder,
    last_report_ms: u64,
}

impl FlowTracker {
    fn new(recorder: Recorder) -> Self {
        Self {
            flows: HashMap::new(),
            recorder,
            last_report_ms: 0,
        }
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
        state.segments += 1;
        state.bytes += segment.payload.len() as u64;
        state.last_seen_ms = now_ms;
        state.changed = true;
        if state.is_recordable() {
            state.recorded_bytes += self.recorder.write(&segment);
        }

        let mut stop_decoding = None;
        if state.segments == 1 && looks_like_tls(&segment.payload) {
            state.status = FlowStatus::Tls;
            state.decoder = None;
        }
        if let Some(decoder) = state.decoder.as_mut() {
            match decoder.push_s2c(segment) {
                Ok(events) => {
                    for event in events {
                        match event {
                            SessionEvent::Frame { frame, .. } => {
                                state.count_frame(frame.opcode, frame.payload.len());
                            }
                            SessionEvent::Gap { .. } => state.gaps += 1,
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
        }
        if let Some(status) = stop_decoding {
            state.status = status;
            state.decoder = None;
        } else if state.status == FlowStatus::Unknown
            && state.frames >= GAME_MIN_FRAMES
            && state.known_frames > 0
        {
            state.status = FlowStatus::Game;
            state.was_game = true;
            log::info!("capture: game flow candidate: {}", state.describe(flow));
        }

        if closing
            && let Some(state) = self.flows.remove(&flow)
            && state.is_reportable()
        {
            log::info!("capture: flow closed: {}", state.describe(flow));
        }
        if now_ms.saturating_sub(self.last_report_ms) >= REPORT_INTERVAL_MS {
            self.report(now_ms);
        }
    }

    fn report(&mut self, now_ms: u64) {
        self.last_report_ms = now_ms;
        let mut counts = [0usize; 4];
        for (flow, state) in &mut self.flows {
            counts[state.status as usize] += 1;
            if state.changed && state.is_reportable() {
                log::info!("capture: {}", state.describe(*flow));
            }
            state.changed = false;
        }
        log::debug!(
            "capture: flows unknown={} game={} tls={} failed={} recording={}",
            counts[FlowStatus::Unknown as usize],
            counts[FlowStatus::Game as usize],
            counts[FlowStatus::Tls as usize],
            counts[FlowStatus::Failed as usize],
            self.recorder.is_open()
        );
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
        FlowTracker::new(Recorder::new(dir, Arc::new(AtomicBool::new(record))))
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
    fn invalid_framing_fails_the_flow_without_panicking() {
        let mut tracker = tracker(scratch_dir("failed"), false);
        let mut stream = Stream::new("203.0.113.9:9000");
        // An encoded length below four cannot be a frame.
        tracker.push(stream.segment(vec![0x02, 0xAA, 0xBB]));
        tracker.push(stream.segment(vec![0x02, 0xAA, 0xBB]));

        let state = &tracker.flows[&stream.flow];
        assert_eq!(state.status, FlowStatus::Failed);
        assert_eq!(state.segments, 2);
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
}
