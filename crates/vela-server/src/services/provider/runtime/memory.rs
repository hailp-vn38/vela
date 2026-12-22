//! OS memory readings behind a replaceable seam, and the resident budget derived from them.
use std::sync::Mutex;

const GIB: u64 = 1024 * 1024 * 1024;

/// Share of the process memory limit the manager is allowed to reserve.
pub const BUDGET_FRACTION: f64 = 0.6;
/// RAM that must stay free after admitting a runtime, on top of its estimate.
pub const PRESSURE_FLOOR_BYTES: u64 = 512 * 1024 * 1024;
/// How often the manager checks free RAM and evicts idle runtimes when it is short.
pub const PRESSURE_CHECK_INTERVAL: std::time::Duration = std::time::Duration::from_secs(5);
/// Budget used when neither the OS nor the configuration gives a number.
pub const FALLBACK_BUDGET_BYTES: u64 = 8 * GIB;

const MIB: u64 = 1024 * 1024;
/// How often RSS is sampled while a runtime is being built.
pub const RSS_SAMPLE_INTERVAL: std::time::Duration = std::time::Duration::from_millis(20);
/// A learned estimate never goes below the adapter default divided by this. A build can measure
/// too little: the allocator may reuse freed pages, or another runtime may unload meanwhile.
pub const LEARNED_FLOOR_DIVISOR: u64 = 4;
/// Margin added to a measured RSS growth before it is stored, in percent.
pub const LEARN_MARGIN_PERCENT: u64 = 130;

fn ceil_mib(bytes: u64) -> u64 {
    bytes.div_ceil(MIB).saturating_mul(MIB)
}

/// Whole MiB of RSS growth, rounded up.
pub(crate) fn measured_bytes(growth: u64) -> u64 {
    ceil_mib(growth)
}

/// The value stored for a measurement: the growth with `LEARN_MARGIN_PERCENT`, rounded up to MiB.
pub(crate) fn learned_bytes(measured: u64) -> u64 {
    ceil_mib(measured.saturating_mul(LEARN_MARGIN_PERCENT).div_ceil(100))
}

/// Tracks the highest RSS seen while a runtime is built. Dropping it stops the sampling thread.
pub(crate) struct RssSampler {
    probe: std::sync::Arc<dyn MemoryProbe>,
    before: u64,
    peak: std::sync::Arc<std::sync::atomic::AtomicU64>,
    stop: std::sync::mpsc::Sender<()>,
    thread: Option<std::thread::JoinHandle<()>>,
}

impl RssSampler {
    /// None when RSS is unreadable, in which case nothing can be learned from this build.
    pub(crate) fn start(probe: std::sync::Arc<dyn MemoryProbe>) -> Option<Self> {
        use std::sync::atomic::AtomicU64;
        let before = probe.process_rss_bytes()?;
        let peak = std::sync::Arc::new(AtomicU64::new(before));
        let (stop, stopped) = std::sync::mpsc::channel::<()>();
        let thread = std::thread::Builder::new()
            .name("provider-rss".into())
            .spawn({
                let (probe, peak) = (probe.clone(), peak.clone());
                move || {
                    while let Err(std::sync::mpsc::RecvTimeoutError::Timeout) =
                        stopped.recv_timeout(RSS_SAMPLE_INTERVAL)
                    {
                        if let Some(rss) = probe.process_rss_bytes() {
                            peak.fetch_max(rss, std::sync::atomic::Ordering::Relaxed);
                        }
                    }
                }
            })
            .ok()?;
        Some(Self {
            probe,
            before,
            peak,
            stop,
            thread: Some(thread),
        })
    }

    /// Stops sampling, takes a last sample, and returns the RSS growth. None when RSS did not grow
    /// or the last reading failed.
    pub(crate) fn finish(mut self) -> Option<u64> {
        let _ = self.stop.send(());
        if let Some(thread) = self.thread.take() {
            let _ = thread.join();
        }
        let last = self.probe.process_rss_bytes()?;
        let peak = self
            .peak
            .load(std::sync::atomic::Ordering::Relaxed)
            .max(last);
        peak.checked_sub(self.before).filter(|growth| *growth > 0)
    }
}

pub trait MemoryProbe: Send + Sync {
    /// Process memory limit: cgroup `memory.max` or physical RAM. None when unreadable.
    fn limit_bytes(&self) -> Option<u64>;
    /// RAM still usable right now. None when unreadable.
    fn available_bytes(&self) -> Option<u64>;
    /// Memory this process holds: RSS on Linux, physical footprint on macOS, where compressed and
    /// swapped pages leave RSS. None when unreadable.
    fn process_rss_bytes(&self) -> Option<u64>;
}

/// Resident budget: the configured cap, bounded by `BUDGET_FRACTION` of the probed limit.
/// An unreadable probe falls back to the configured cap, then to `FALLBACK_BUDGET_BYTES`.
pub(crate) fn resolve_budget(probe: &dyn MemoryProbe, configured: Option<u64>) -> u64 {
    match probe.limit_bytes() {
        Some(limit) => {
            let fraction = (limit as f64 * BUDGET_FRACTION).round() as u64;
            configured.map_or(fraction, |cap| cap.min(fraction))
        }
        None => configured.unwrap_or(FALLBACK_BUDGET_BYTES),
    }
}

/// Fixed readings for tests; each value can be changed while a manager is running.
pub struct FixedMemoryProbe {
    readings: Mutex<FixedReadings>,
}

#[derive(Clone, Copy)]
struct FixedReadings {
    limit: Option<u64>,
    available: Option<u64>,
    rss: Option<u64>,
}

impl FixedMemoryProbe {
    pub fn new(limit: Option<u64>, available: Option<u64>, rss: Option<u64>) -> Self {
        Self {
            readings: Mutex::new(FixedReadings {
                limit,
                available,
                rss,
            }),
        }
    }

    /// A limit far above any test reservation, so configured caps decide the budget.
    pub fn large() -> Self {
        Self::new(Some(1 << 50), Some(1 << 50), Some(1 << 20))
    }

    pub fn unknown() -> Self {
        Self::new(None, None, None)
    }

    pub fn set_available(&self, available: Option<u64>) {
        self.readings.lock().expect("probe poisoned").available = available;
    }

    pub fn set_rss(&self, rss: Option<u64>) {
        self.readings.lock().expect("probe poisoned").rss = rss;
    }

    fn read(&self) -> FixedReadings {
        *self.readings.lock().expect("probe poisoned")
    }
}

impl MemoryProbe for FixedMemoryProbe {
    fn limit_bytes(&self) -> Option<u64> {
        self.read().limit
    }
    fn available_bytes(&self) -> Option<u64> {
        self.read().available
    }
    fn process_rss_bytes(&self) -> Option<u64> {
        self.read().rss
    }
}

/// Logs each unreadable-probe condition once per manager instead of on every call.
#[derive(Default)]
pub(crate) struct ProbeWarnings {
    available: std::sync::atomic::AtomicBool,
    rss: std::sync::atomic::AtomicBool,
}

impl ProbeWarnings {
    /// `probe.available_bytes()`, warning the first time it is unreadable.
    pub(crate) fn available(&self, probe: &dyn MemoryProbe) -> Option<u64> {
        let value = probe.available_bytes();
        if value.is_none()
            && !self
                .available
                .swap(true, std::sync::atomic::Ordering::Relaxed)
        {
            tracing::warn!("available memory is unreadable; memory pressure checks are disabled");
        }
        value
    }

    /// `RssSampler::start`, warning the first time RSS cannot be sampled.
    pub(crate) fn sampler(&self, probe: &std::sync::Arc<dyn MemoryProbe>) -> Option<RssSampler> {
        let sampler = RssSampler::start(std::sync::Arc::clone(probe));
        if sampler.is_none() && !self.rss.swap(true, std::sync::atomic::Ordering::Relaxed) {
            tracing::warn!("process RSS is unreadable; runtime memory estimates are not learned");
        }
        sampler
    }
}

/// Reads the real machine: cgroup v2 and `/proc` on Linux, Mach VM counters and the physical footprint
/// on macOS.
#[derive(Default)]
pub struct OsMemoryProbe;

impl MemoryProbe for OsMemoryProbe {
    fn limit_bytes(&self) -> Option<u64> {
        os::limits().map(|(limit, _)| limit)
    }
    fn available_bytes(&self) -> Option<u64> {
        os::limits().map(|(_, available)| available)
    }
    fn process_rss_bytes(&self) -> Option<u64> {
        os::process_rss()
    }
}

#[cfg(target_os = "linux")]
mod os {
    use super::*;

    pub fn limits() -> Option<(u64, u64)> {
        let cgroup = std::fs::read_to_string("/proc/self/cgroup").ok();
        let dir = cgroup
            .as_deref()
            .and_then(parse_cgroup_path)
            .map(|path| format!("/sys/fs/cgroup/{}", path.trim_start_matches('/')));
        let read = |name: &str| {
            dir.as_ref()
                .and_then(|dir| std::fs::read_to_string(format!("{dir}/{name}")).ok())
        };
        let meminfo = std::fs::read_to_string("/proc/meminfo").ok();
        linux_limits(
            read("memory.max").as_deref(),
            read("memory.current").as_deref(),
            read("memory.stat").as_deref(),
            meminfo.as_deref(),
        )
    }

    pub fn process_rss() -> Option<u64> {
        let statm = std::fs::read_to_string("/proc/self/statm").ok()?;
        // SAFETY: sysconf has no preconditions.
        let page = unsafe { libc::sysconf(libc::_SC_PAGESIZE) };
        parse_statm_rss(&statm, u64::try_from(page).ok().filter(|p| *p > 0)?)
    }
}

#[cfg(target_os = "macos")]
mod os {
    use sysinfo::System;

    pub fn limits() -> Option<(u64, u64)> {
        let mut system = System::new();
        system.refresh_memory();
        let total = system.total_memory();
        let available = available()?;
        (total > 0 && available > 0).then_some((total, available.min(total)))
    }

    /// `sysinfo` subtracts compressor pages from free and inactive pages that never contained
    /// them, so it under-reports (down to 0) under compression. Read the counters directly.
    fn available() -> Option<u64> {
        // Each `mach_host_self` call adds a port reference, so one is kept for the process.
        static HOST: std::sync::OnceLock<libc::mach_port_t> = std::sync::OnceLock::new();
        // SAFETY: mach_host_self has no preconditions.
        #[allow(deprecated)]
        let host = *HOST.get_or_init(|| unsafe { libc::mach_host_self() });
        // SAFETY: vm_statistics64 is plain integers, for which all-zero is valid.
        let mut stat: libc::vm_statistics64 = unsafe { std::mem::zeroed() };
        let mut count = libc::HOST_VM_INFO64_COUNT;
        // SAFETY: `stat` is writable for `count` integers, the size the kernel is told.
        let result = unsafe {
            libc::host_statistics64(
                host,
                libc::HOST_VM_INFO64,
                (&raw mut stat).cast(),
                &mut count,
            )
        };
        if result != libc::KERN_SUCCESS {
            return None;
        }
        // SAFETY: sysconf has no preconditions.
        let page = u64::try_from(unsafe { libc::sysconf(libc::_SC_PAGESIZE) }).ok()?;
        Some(
            super::macos_available_pages(
                stat.free_count.into(),
                stat.speculative_count.into(),
                stat.external_page_count.into(),
                stat.purgeable_count.into(),
            ) * page,
        )
    }

    pub fn process_rss() -> Option<u64> {
        let pid = i32::try_from(std::process::id()).ok()?;
        // SAFETY: rusage_info_v4 is plain integers, for which all-zero is valid.
        let mut usage: libc::rusage_info_v4 = unsafe { std::mem::zeroed() };
        // SAFETY: `usage` is the struct the RUSAGE_INFO_V4 flavor writes.
        let result =
            unsafe { libc::proc_pid_rusage(pid, libc::RUSAGE_INFO_V4, (&raw mut usage).cast()) };
        (result == 0).then_some(usage.ri_phys_footprint)
    }
}

#[cfg(not(any(target_os = "linux", target_os = "macos")))]
mod os {
    pub fn limits() -> Option<(u64, u64)> {
        None
    }
    pub fn process_rss() -> Option<u64> {
        None
    }
}

/// Pages macOS can hand out without compressing or swapping: free, file-backed and purgeable.
/// The kernel counts speculative pages as both free and file-backed.
#[cfg_attr(not(target_os = "macos"), allow(dead_code))]
fn macos_available_pages(free: u64, speculative: u64, file_backed: u64, purgeable: u64) -> u64 {
    free.saturating_sub(speculative) + file_backed + purgeable
}

/// Path of the process cgroup from the `0::<path>` line of `/proc/self/cgroup`.
#[cfg_attr(not(target_os = "linux"), allow(dead_code))]
fn parse_cgroup_path(content: &str) -> Option<String> {
    content
        .lines()
        .find_map(|line| line.strip_prefix("0::"))
        .map(|path| path.trim().to_owned())
}

/// `memory.max`; None for the literal `max` or unparsable content.
#[cfg_attr(not(target_os = "linux"), allow(dead_code))]
fn parse_memory_max(content: &str) -> Option<u64> {
    content.trim().parse().ok()
}

#[cfg_attr(not(target_os = "linux"), allow(dead_code))]
fn parse_inactive_file(stat: &str) -> Option<u64> {
    stat.lines().find_map(|line| {
        let (key, value) = line.split_once(' ')?;
        (key == "inactive_file").then(|| value.trim().parse().ok())?
    })
}

/// `(MemTotal, MemAvailable)` in bytes from `/proc/meminfo`.
#[cfg_attr(not(target_os = "linux"), allow(dead_code))]
fn parse_meminfo(content: &str) -> Option<(u64, u64)> {
    let field = |name: &str| {
        content.lines().find_map(|line| {
            let rest = line.strip_prefix(name)?.strip_prefix(':')?;
            let kib: u64 = rest.trim().strip_suffix("kB")?.trim().parse().ok()?;
            Some(kib * 1024)
        })
    };
    Some((field("MemTotal")?, field("MemAvailable")?))
}

#[cfg_attr(not(target_os = "linux"), allow(dead_code))]
fn parse_statm_rss(content: &str, page_size: u64) -> Option<u64> {
    let pages: u64 = content.split_whitespace().nth(1)?.parse().ok()?;
    Some(pages * page_size)
}

/// `(limit, available)` from cgroup v2 files when `memory.max` is finite, else from meminfo.
#[cfg_attr(not(target_os = "linux"), allow(dead_code))]
fn linux_limits(
    max: Option<&str>,
    current: Option<&str>,
    stat: Option<&str>,
    meminfo: Option<&str>,
) -> Option<(u64, u64)> {
    if let (Some(max), Some(current)) = (
        max.and_then(parse_memory_max),
        current.and_then(parse_memory_max),
    ) {
        let inactive = stat.and_then(parse_inactive_file).unwrap_or(0);
        let used = current.saturating_sub(inactive);
        return Some((max, max.saturating_sub(used)));
    }
    meminfo.and_then(parse_meminfo)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[derive(Clone, Default)]
    struct LogBuffer(std::sync::Arc<Mutex<Vec<u8>>>);

    impl std::io::Write for LogBuffer {
        fn write(&mut self, bytes: &[u8]) -> std::io::Result<usize> {
            self.0.lock().unwrap().extend_from_slice(bytes);
            Ok(bytes.len())
        }
        fn flush(&mut self) -> std::io::Result<()> {
            Ok(())
        }
    }

    impl<'a> tracing_subscriber::fmt::MakeWriter<'a> for LogBuffer {
        type Writer = LogBuffer;
        fn make_writer(&'a self) -> Self::Writer {
            self.clone()
        }
    }

    #[test]
    fn m1_unreadable_probe_warns_once_per_condition() {
        let buffer = LogBuffer::default();
        let subscriber = tracing_subscriber::fmt()
            .with_writer(buffer.clone())
            .with_ansi(false)
            .finish();
        let probe: std::sync::Arc<dyn MemoryProbe> =
            std::sync::Arc::new(FixedMemoryProbe::unknown());
        let warnings = ProbeWarnings::default();
        tracing::subscriber::with_default(subscriber, || {
            for _ in 0..3 {
                assert!(warnings.available(probe.as_ref()).is_none());
                assert!(warnings.sampler(&probe).is_none());
            }
        });
        let log = String::from_utf8(buffer.0.lock().unwrap().clone()).unwrap();
        assert_eq!(log.matches("available memory is unreadable").count(), 1);
        assert_eq!(log.matches("process RSS is unreadable").count(), 1);
    }

    #[test]
    fn m1_unknown_probe_falls_back_to_configured_budget() {
        let probe = FixedMemoryProbe::unknown();
        assert_eq!(resolve_budget(&probe, Some(123_456)), 123_456);
    }

    #[test]
    fn m1_unknown_probe_without_config_uses_fallback() {
        let probe = FixedMemoryProbe::unknown();
        assert_eq!(resolve_budget(&probe, None), 8 * GIB);
    }

    #[test]
    fn budget_is_configured_cap_bounded_by_sixty_percent_of_limit() {
        let probe = FixedMemoryProbe::new(Some(10 * GIB), Some(10 * GIB), None);
        assert_eq!(resolve_budget(&probe, Some(4 * GIB)), 4 * GIB);
        assert_eq!(resolve_budget(&probe, None), 6 * GIB);
        assert_eq!(resolve_budget(&probe, Some(9 * GIB)), 6 * GIB);
    }

    #[test]
    fn cgroup_available_excludes_reclaimable_page_cache() {
        let limits = linux_limits(
            Some("4294967296\n"),
            Some("3221225472\n"),
            Some("anon 1\ninactive_file 1073741824\nactive_file 5\n"),
            None,
        );
        assert_eq!(limits, Some((4 * GIB, 2 * GIB)));
    }

    #[test]
    fn macos_available_counts_speculative_pages_once() {
        assert_eq!(macos_available_pages(100, 30, 500, 20), 590);
        assert_eq!(macos_available_pages(10, 30, 500, 20), 520);
    }

    #[test]
    fn unlimited_cgroup_uses_meminfo() {
        let meminfo = "MemTotal:       16384 kB\nMemFree: 1 kB\nMemAvailable:    8192 kB\n";
        let limits = linux_limits(Some("max\n"), Some("100\n"), None, Some(meminfo));
        assert_eq!(limits, Some((16384 * 1024, 8192 * 1024)));
        assert_eq!(linux_limits(None, None, None, Some(meminfo)), limits);
    }

    #[test]
    fn cgroup_path_comes_from_unified_hierarchy_line() {
        let content = "12:cpu:/legacy\n0::/system.slice/vela.service\n";
        assert_eq!(
            parse_cgroup_path(content).as_deref(),
            Some("/system.slice/vela.service")
        );
        assert_eq!(parse_cgroup_path("1:name=systemd:/x\n"), None);
    }

    #[test]
    fn statm_resident_pages_scale_by_page_size() {
        assert_eq!(parse_statm_rss("100 25 3 1 0 9 0\n", 4096), Some(25 * 4096));
    }

    #[test]
    #[cfg(any(target_os = "linux", target_os = "macos"))]
    fn os_probe_reports_sane_readings() {
        let probe = OsMemoryProbe;
        let limit = probe.limit_bytes().expect("limit readable");
        let available = probe.available_bytes().expect("available readable");
        let rss = probe.process_rss_bytes().expect("rss readable");
        assert!(0 < available && available <= limit);
        assert!(rss > 0);
    }
}
