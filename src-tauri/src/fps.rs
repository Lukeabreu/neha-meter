#[cfg(not(windows))]
use std::sync::{Arc, Mutex};

#[cfg(not(windows))]
use crate::PlayerStatus;

#[cfg(windows)]
mod windows {
    use std::{
        collections::HashMap,
        io::{BufRead, BufReader},
        os::windows::process::CommandExt,
        process::{Child, Command, Stdio},
        sync::{
            Arc, Mutex,
            atomic::{AtomicBool, Ordering},
        },
        thread,
        time::{Duration, Instant},
    };

    use crate::PlayerStatus;

    const PROCESS: &str = "Aion2.exe";
    const NO_WINDOW: u32 = 0x0800_0000;

    #[derive(Clone)]
    pub struct FpsMonitor {
        inner: Arc<Inner>,
    }

    struct Inner {
        enabled: AtomicBool,
        status: Arc<Mutex<PlayerStatus>>,
        child: Mutex<Option<Child>>,
    }

    impl FpsMonitor {
        pub fn new(status: Arc<Mutex<PlayerStatus>>) -> Self {
            Self {
                inner: Arc::new(Inner {
                    enabled: AtomicBool::new(false),
                    status,
                    child: Mutex::new(None),
                }),
            }
        }

        pub fn set_enabled(&self, enabled: bool) {
            if self.inner.enabled.swap(enabled, Ordering::Relaxed) == enabled {
                return;
            }
            if !enabled {
                self.stop();
                return;
            }
            let inner = self.inner.clone();
            if let Err(error) = thread::Builder::new()
                .name("neha-fps".to_owned())
                .spawn(move || inner.run())
            {
                log::error!("fps: monitor could not start: {error}");
                self.inner.enabled.store(false, Ordering::Relaxed);
            }
        }

        fn stop(&self) {
            if let Ok(mut child) = self.inner.child.lock()
                && let Some(mut child) = child.take()
            {
                let _ = child.kill();
                let _ = child.wait();
            }
            if let Ok(mut status) = self.inner.status.lock() {
                status.fps = None;
            }
        }
    }

    impl Inner {
        fn run(self: Arc<Self>) {
            while self.enabled.load(Ordering::Relaxed) {
                let result = Command::new(executable())
                    .args(arguments())
                    .stdout(Stdio::piped())
                    .stderr(Stdio::null())
                    .creation_flags(NO_WINDOW)
                    .spawn();
                match result {
                    Ok(child) => self.read(child),
                    Err(error) => {
                        log::warn!("fps: PresentMon could not start: {error}");
                        thread::sleep(Duration::from_secs(30));
                    }
                }
                if self.enabled.load(Ordering::Relaxed) {
                    thread::sleep(Duration::from_secs(2));
                }
            }
            if let Ok(mut status) = self.status.lock() {
                status.fps = None;
            }
        }

        fn read(&self, mut child: Child) {
            let Some(stdout) = child.stdout.take() else {
                return;
            };
            if let Ok(mut current) = self.child.lock() {
                *current = Some(child);
            } else {
                return;
            }
            let mut reader = CsvFrames::default();
            let mut lines = BufReader::new(stdout).lines();
            let mut publish = Instant::now();
            while self.enabled.load(Ordering::Relaxed) {
                match lines.next() {
                    Some(Ok(line)) => reader.accept(&line),
                    Some(Err(error)) => {
                        log::debug!("fps: collector output failed: {error}");
                        break;
                    }
                    None => break,
                }
                if publish.elapsed() >= Duration::from_secs(1) {
                    publish = Instant::now();
                    if let Ok(mut status) = self.status.lock() {
                        status.fps = reader.fps();
                    }
                }
            }
            if let Ok(mut current) = self.child.lock()
                && let Some(mut child) = current.take()
            {
                let _ = child.wait();
            }
        }
    }

    fn arguments() -> [&'static str; 12] {
        [
            "--process_name",
            PROCESS,
            "--session_name",
            "NehaMeter",
            "--stop_existing_session",
            "--output_stdout",
            "--no_console_stats",
            "--v1_metrics",
            "--no_track_gpu",
            "--no_track_input",
            "--no_track_display",
            "--terminate_on_proc_exit",
        ]
    }

    fn executable() -> std::path::PathBuf {
        std::env::current_exe()
            .ok()
            .and_then(|path| path.parent().map(|dir| dir.join("PresentMon.exe")))
            .unwrap_or_else(|| std::path::PathBuf::from("PresentMon.exe"))
    }

    #[derive(Default)]
    struct CsvFrames {
        columns: Option<Columns>,
        chains: HashMap<(u32, u64), Chain>,
    }

    #[derive(Clone, Copy)]
    struct Columns {
        application: usize,
        process: usize,
        chain: usize,
        time: usize,
        duration: usize,
    }

    #[derive(Default)]
    struct Chain {
        last_time: f64,
        last_arrival: Option<Instant>,
        frames: Vec<(f64, f64)>,
    }

    impl CsvFrames {
        fn accept(&mut self, line: &str) {
            let fields: Vec<&str> = line.split(',').map(str::trim).collect();
            if fields.first() == Some(&"Application") {
                self.columns = columns(&fields);
                return;
            }
            let Some(columns) = self.columns else {
                return;
            };
            let Some(application) = fields.get(columns.application) else {
                return;
            };
            if !application.eq_ignore_ascii_case(PROCESS) {
                return;
            }
            let (Some(process), Some(chain), Some(time), Some(duration)) = (
                fields.get(columns.process),
                fields.get(columns.chain),
                fields.get(columns.time),
                fields.get(columns.duration),
            ) else {
                return;
            };
            let (Ok(process), Ok(time), Ok(duration)) = (
                process.parse::<u32>(),
                time.parse::<f64>(),
                duration.parse::<f64>(),
            ) else {
                return;
            };
            let Ok(chain) = u64::from_str_radix(chain.trim_start_matches("0x"), 16) else {
                return;
            };
            if process == 0
                || time < 0.0
                || !time.is_finite()
                || !duration.is_finite()
                || duration <= 0.0
            {
                return;
            }
            let chain = self.chains.entry((process, chain)).or_default();
            if time <= chain.last_time {
                return;
            }
            if time - chain.last_time > 3.0 {
                chain.frames.clear();
            }
            chain.last_time = time;
            chain.last_arrival = Some(Instant::now());
            chain.frames.push((time, duration));
            if chain.frames.len() > 2_048 {
                chain.frames.remove(0);
            }
            while chain.frames.first().is_some_and(|(at, _)| *at < time - 1.0) {
                chain.frames.remove(0);
            }
        }

        fn fps(&mut self) -> Option<u64> {
            self.chains.retain(|_, chain| {
                chain
                    .last_arrival
                    .is_some_and(|arrival| arrival.elapsed() <= Duration::from_millis(2_500))
            });
            self.chains
                .values()
                .filter_map(|chain| {
                    let duration: f64 = chain.frames.iter().map(|(_, duration)| duration).sum();
                    (duration >= 250.0).then_some(chain.frames.len() as f64 * 1_000.0 / duration)
                })
                .max_by(f64::total_cmp)
                .filter(|fps| fps.is_finite() && *fps <= 10_000.0)
                .map(|fps| fps.round() as u64)
        }
    }

    fn columns(fields: &[&str]) -> Option<Columns> {
        let find = |name| fields.iter().position(|field| *field == name);
        Some(Columns {
            application: find("Application")?,
            process: find("ProcessID")?,
            chain: find("SwapChainAddress")?,
            time: find("TimeInSeconds")?,
            duration: find("msBetweenPresents")?,
        })
    }

    #[cfg(test)]
    mod tests {
        use super::*;

        #[test]
        fn presentmon_uses_an_isolated_session_and_replaces_its_stale_capture() {
            let args = arguments();
            let session = args
                .windows(2)
                .position(|pair| pair == ["--session_name", "NehaMeter"]);
            assert_eq!(session, Some(2));
            assert!(args.contains(&"--stop_existing_session"));
        }

        #[test]
        fn presentmon_csv_becomes_fps_and_other_processes_are_ignored() {
            let mut reader = CsvFrames::default();
            reader.accept("Application,ProcessID,SwapChainAddress,TimeInSeconds,msBetweenPresents");
            for index in 0..30 {
                reader.accept(&format!(
                    "Aion2.exe,42,0xCAFE,{:.6},16.666667",
                    index as f64 / 30.0
                ));
            }
            reader.accept("Other.exe,42,0xCAFE,2.0,16.666667");
            assert_eq!(reader.fps(), Some(60));

            let mut thirty = CsvFrames::default();
            thirty.accept("Application,ProcessID,SwapChainAddress,TimeInSeconds,msBetweenPresents");
            for index in 0..30 {
                thirty.accept(&format!(
                    "Aion2.exe,42,0xCAFE,{:.6},33.333333",
                    index as f64 / 30.0
                ));
            }
            assert_eq!(thirty.fps(), Some(30));
        }

        #[test]
        fn incomplete_or_invalid_csv_produces_no_measurement() {
            let mut reader = CsvFrames::default();
            assert_eq!(reader.fps(), None);
            reader.accept("Application,ProcessID");
            reader.accept("Aion2.exe,42");
            assert_eq!(reader.fps(), None);
        }
    }
}

#[cfg(windows)]
pub use windows::FpsMonitor;

#[cfg(not(windows))]
#[derive(Clone)]
pub struct FpsMonitor;

#[cfg(not(windows))]
impl FpsMonitor {
    pub fn new(_status: Arc<Mutex<PlayerStatus>>) -> Self {
        Self
    }

    pub fn set_enabled(&self, _enabled: bool) {}
}
