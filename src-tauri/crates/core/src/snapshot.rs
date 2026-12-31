//! Combines OS counters and sidecar sensor data into a [`Snapshot`].

use crate::cpu::CpuLoad;
use crate::model::*;
use crate::protocol::{GpuInventory, GpuSample, Inventory, Sample, TuningCaps};
use crate::ram::{self, RamSplit};
use crate::thermal;

/// Latest state of the sensor sidecar, maintained by the supervisor.
#[derive(Debug, Clone, PartialEq)]
pub struct SensorFeed {
    pub state: SensorsState,
    pub message: Option<String>,
    pub inventory: Option<Inventory>,
    pub sample: Option<Sample>,
    /// Counts sidecar starts, so tuning knows to turn itself on again in a new one.
    pub generation: u64,
    /// What tuning can control, once the sidecar has been asked.
    pub tuning_caps: Option<TuningCaps>,
    /// One-off tuning events since tuning last looked, so none is missed between samples.
    pub tuning_events: TuningEvents,
}

#[derive(Debug, Clone, PartialEq, Default)]
pub struct TuningEvents {
    pub driver_reset: bool,
    pub watchdog: bool,
    pub error: Option<String>,
}

impl Default for SensorFeed {
    fn default() -> Self {
        Self {
            state: SensorsState::Starting,
            message: None,
            inventory: None,
            sample: None,
            generation: 0,
            tuning_caps: None,
            tuning_events: TuningEvents::default(),
        }
    }
}

/// Numbers gathered from Windows by the app crate for one tick.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct OsSample {
    pub t_ms: f64,
    pub is_admin: bool,
    pub pawn_io_installed: bool,
    pub pawn_io_version: Option<String>,
    pub driver_disabled: bool,
    pub cpu_name: Option<String>,
    pub cpu_load: Option<CpuLoad>,
    pub clock_mhz: Option<f32>,
    pub mem_total_bytes: u64,
    pub mem_available_bytes: u64,
    pub ram_split: Option<RamSplit>,
    pub top_app: Option<AppUsage>,
    pub paging_pages_per_sec: Option<f64>,
    pub footprint: Option<Footprint>,
    pub frame_capture_allowed: bool,
    pub perf_log_users_pending: bool,
    pub game: Option<GameView>,
    /// `None` means no game is detected.
    pub frames: Option<FramesView>,
}

/// Holds per-session state (peaks) across ticks.
#[derive(Debug, Default)]
pub struct SnapshotBuilder {
    cpu_peak: Option<f32>,
    gpu_peak: Option<f32>,
    gpu_picker: GpuPicker,
    /// Id of the GPU the last snapshot showed, to start its peak again when another one takes over.
    gpu_shown: Option<String>,
}

const MB: f32 = 1024.0 * 1024.0;

impl SnapshotBuilder {
    pub fn build(&mut self, os: &OsSample, feed: &SensorFeed) -> Snapshot {
        let env = EnvInfo {
            is_admin: os.is_admin,
            pawn_io_installed: os.pawn_io_installed,
            pawn_io_version: os.pawn_io_version.clone(),
            driver_disabled: os.driver_disabled,
            sensors: feed.state,
            sensors_message: feed.message.clone(),
            frame_capture_allowed: os.frame_capture_allowed,
            perf_log_users_pending: os.perf_log_users_pending,
        };

        let cpu = self.cpu_view(os, feed, &env);
        let gpu = self.gpu_view(feed, &env);
        let ram = ram_view(os, feed);
        let frames = os.frames.clone().unwrap_or_else(|| FramesView::empty(CaptureState::NoGame, None));

        Snapshot {
            t_ms: os.t_ms,
            env,
            game: os.game.clone(),
            frames,
            cpu,
            gpu,
            ram,
            footprint: os.footprint.unwrap_or(Footprint { cpu_pct: 0.0, ram_mb: 0.0, processes: 0 }),
            // The collector runs the bottleneck engine on the finished snapshot and fills this in.
            verdict: Verdict::no_game(),
            // Filled in by the collector from the app tracker.
            apps: AppsView::default(),
            net: NetView::default(),
            overlay: OverlayStatus::default(),
            session: SessionStatus::default(),
            drives: Vec::new(),
            update: Default::default(),
            alerts: Vec::new(),
            clips: Default::default(),
            tuning: Default::default(),
            dlss: Default::default(),
        }
    }

    fn cpu_view(&mut self, os: &OsSample, feed: &SensorFeed, env: &EnvInfo) -> CpuView {
        let sample = feed.sample.as_ref().and_then(|s| s.cpu.as_ref());
        let name = os
            .cpu_name
            .clone()
            .or_else(|| feed.inventory.as_ref().and_then(|i| i.cpu.as_ref()).map(|c| c.name.clone()));

        let measured_tj = sample.and_then(|s| s.tj_max_c).filter(|t| (60.0..=125.0).contains(t));
        let throttle_c = measured_tj.unwrap_or_else(|| thermal::typical_cpu_throttle_c(name.as_deref()));

        let temp = sample.and_then(|s| s.temp_c).filter(|t| plausible_temp(*t));
        if let Some(t) = temp {
            self.cpu_peak = Some(self.cpu_peak.map_or(t, |p| p.max(t)));
        }

        let reason = driver_reason(env);
        CpuView {
            name,
            temp_c: Reading::or_missing(temp, reason),
            temp_peak_c: self.cpu_peak,
            temp_status: temp.map(|t| thermal::cpu_status(t, throttle_c)),
            throttle_c,
            throttle_measured: measured_tj.is_some(),
            load_pct: os.cpu_load.as_ref().map(|l| l.total_pct),
            max_core_load_pct: os.cpu_load.as_ref().map(|l| l.max_core_pct),
            clock_mhz: os.clock_mhz,
            power_w: Reading::or_missing(sample.and_then(|s| s.package_power_w), reason),
        }
    }

    fn gpu_view(&mut self, feed: &SensorFeed, env: &EnvInfo) -> Option<GpuView> {
        let inventory = feed.inventory.as_ref()?;
        let gpu = self.gpu_picker.pick(&inventory.gpus, feed.sample.as_ref())?;
        if self.gpu_shown.as_deref() != Some(gpu.id.as_str()) {
            self.gpu_shown = Some(gpu.id.clone());
            self.gpu_peak = None;
        }
        let idle_card =
            primary_gpu(&inventory.gpus).filter(|card| gpu_rank(card) > gpu_rank(gpu)).map(|card| card.name.clone());
        let default_sample = GpuSample::default();
        let sample =
            feed.sample.as_ref().and_then(|s| s.gpus.iter().find(|g| g.id == gpu.id)).unwrap_or(&default_sample);

        let temp = sample.temp_c.filter(|t| plausible_temp(*t));
        if let Some(t) = temp {
            self.gpu_peak = Some(self.gpu_peak.map_or(t, |p| p.max(t)));
        }
        let hotspot = sample.hotspot_c.filter(|t| plausible_temp(*t));
        let throttle_c = thermal::typical_gpu_throttle_c(&gpu.vendor);

        let reason = sensor_reason(env);
        // Hotspot on consumer NVIDIA cards may need the PawnIO driver.
        let hotspot_reason = if reason == Missing::NotSupported { driver_reason(env) } else { reason };

        Some(GpuView {
            name: gpu.name.clone(),
            vendor: gpu.vendor.clone(),
            idle_card,
            temp_c: Reading::or_missing(temp, reason),
            temp_peak_c: self.gpu_peak,
            temp_status: temp.map(|t| thermal::gpu_status(t, throttle_c)),
            throttle_c,
            load_pct: Reading::or_missing(sample.load_pct, reason),
            hotspot_c: Reading::or_missing(hotspot, hotspot_reason),
            hotspot_status: hotspot.map(thermal::hotspot_status),
            vram_used_mb: sample.vram_used_mb,
            vram_total_mb: sample.vram_total_mb,
            clock_mhz: sample.clock_mhz,
            power_w: sample.power_w,
        })
    }
}

fn ram_view(os: &OsSample, feed: &SensorFeed) -> RamView {
    let total = os.mem_total_bytes as f32;
    let free = os.mem_available_bytes.min(os.mem_total_bytes) as f32;
    let used = total - free;
    let split = os.ram_split.unwrap_or(RamSplit { game_mb: None, apps_mb: 0.0, windows_mb: used / MB });
    let inv = feed.inventory.as_ref().and_then(|i| i.memory.as_ref());
    let paging = os.paging_pages_per_sec.map(ram::paging_mb_s);
    let used_pct = if total > 0.0 { used / total * 100.0 } else { 0.0 };

    RamView {
        total_mb: total / MB,
        used_mb: used / MB,
        used_pct,
        free_mb: free / MB,
        game_mb: split.game_mb,
        apps_mb: split.apps_mb,
        windows_mb: split.windows_mb,
        kind: inv.and_then(|m| m.kind.clone()),
        speed_mts: inv.and_then(|m| m.speed_mts),
        modules: inv.map(|m| m.modules),
        channel_mode: inv.and_then(|m| m.channel_mode.clone()),
        channel_mode_inferred: inv.is_some_and(|m| m.channel_mode_inferred),
        paging_mb_s: paging,
        paging_active: ram::paging_active(paging, used_pct),
        top_app: os.top_app.clone(),
    }
}

/// The GPU games run on: a discrete card before integrated graphics. Ryzen 7000 and newer desktop CPUs and most
/// laptops have an integrated Radeon or Intel GPU next to the discrete one, listed in no particular order.
pub fn primary_gpu(gpus: &[GpuInventory]) -> Option<&GpuInventory> {
    // `max_by_key` keeps the last of equals; reversing keeps the first.
    gpus.iter().rev().max_by_key(|g| gpu_rank(g))
}

/// A GPU at this load or above is doing the work.
const GPU_BUSY_PCT: f32 = 20.0;
/// A GPU below this load is idle.
const GPU_IDLE_PCT: f32 = 8.0;
/// Samples in a row, about a second each, that must agree before the dashboard shows another GPU.
const GPU_SWITCH_SAMPLES: u8 = 5;

/// Chooses the GPU the dashboard shows. That is the graphics card ([`primary_gpu`]) unless it sits idle while
/// integrated graphics do the work: a monitor plugged into the motherboard, a laptop on its power-saving GPU, or a
/// game Windows put on the wrong one. Then the numbers that matter are the integrated GPU's.
///
/// It goes by load, because that is what the sensors give for every GPU:
/// - a card that is busy is always shown, whatever the integrated GPU does next to it (driving the display for a
///   card that renders keeps it somewhat busy);
/// - integrated graphics are shown only while they're busy and the card is idle;
/// - with nothing busy, the last choice stays, so the card doesn't flip back between two matches.
#[derive(Debug, Default)]
pub struct GpuPicker {
    shown: Option<String>,
    /// The GPU that should take over, and for how many samples in a row it has.
    pending: Option<(String, u8)>,
}

impl GpuPicker {
    pub fn pick<'a>(&mut self, gpus: &'a [GpuInventory], sample: Option<&Sample>) -> Option<&'a GpuInventory> {
        let card = primary_gpu(gpus)?;
        let current = self.shown.as_deref().and_then(|id| gpus.iter().find(|g| g.id == id)).unwrap_or(card);
        // A GPU with no load reading counts as idle: a laptop's card that is powered down reports nothing.
        let load = |g: &GpuInventory| {
            sample.and_then(|s| s.gpus.iter().find(|x| x.id == g.id)).and_then(|x| x.load_pct).unwrap_or(0.0)
        };

        // The best GPU that is busy takes over: at once in rank if it's a better one, and a lesser one only while
        // everything at least as good as it is idle.
        let best_busy = gpus.iter().rev().filter(|g| load(g) >= GPU_BUSY_PCT).max_by_key(|g| gpu_rank(g));
        let target = best_busy.filter(|busy| busy.id != current.id).filter(|busy| {
            gpu_rank(busy) > gpu_rank(current)
                || gpus
                    .iter()
                    .filter(|g| g.id != busy.id && gpu_rank(g) >= gpu_rank(busy))
                    .all(|g| load(g) < GPU_IDLE_PCT)
        });

        let mut shown = current;
        match target {
            Some(next) => {
                let seen = match &self.pending {
                    Some((id, n)) if *id == next.id => n + 1,
                    _ => 1,
                };
                if seen >= GPU_SWITCH_SAMPLES {
                    self.pending = None;
                    shown = next;
                } else {
                    self.pending = Some((next.id.clone(), seen));
                }
            }
            None => self.pending = None,
        }
        self.shown = Some(shown.id.clone());
        Some(shown)
    }
}

/// The highest load among the GPUs: what tells a game from a desktop app, whichever GPU it runs on.
pub fn busiest_gpu_load(sample: &Sample) -> Option<f32> {
    sample.gpus.iter().filter_map(|g| g.load_pct).reduce(f32::max)
}

/// A graphics adapter as Windows itself reports it: the list and the counters behind Task Manager's GPU page.
/// They need no admin and no driver, so they cover what the sensor helper can't list. Without its driver the
/// helper never lists Intel integrated graphics, which on a PC with no graphics card is the only GPU there is.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct OsGpu {
    /// Windows' id for the adapter. It changes when the graphics driver restarts.
    pub luid: u64,
    pub name: String,
    /// "nvidia", "amd" or "intel", as the sensor helper names them.
    pub vendor: String,
    /// `None` when the counters can't be read.
    pub load_pct: Option<f32>,
    /// The adapter's own memory in use and in total.
    pub dedicated_used_mb: Option<f32>,
    pub dedicated_total_mb: f32,
    /// System memory the adapter has borrowed, and how much it may.
    pub shared_used_mb: Option<f32>,
    pub shared_total_mb: f32,
}

/// Adds the GPUs the sensor helper didn't list to its feed, with the load and memory Windows measures for them.
/// A GPU the helper lists is left to the helper, which also knows its temperature, clock and power.
pub fn add_os_gpus(feed: &mut SensorFeed, adapters: &[OsGpu], t_ms: f64) {
    // A virtual display (Parsec, a remote desktop) shows up as a second adapter with the name of the GPU that
    // renders for it. Same name, same GPU: keep one, with the higher of the readings.
    let higher = |a: Option<f32>, b: Option<f32>| [a, b].into_iter().flatten().reduce(f32::max);
    let mut unique: Vec<OsGpu> = Vec::new();
    for adapter in adapters {
        match unique.iter_mut().find(|u| u.vendor == adapter.vendor && u.name == adapter.name) {
            Some(first) => {
                first.load_pct = higher(first.load_pct, adapter.load_pct);
                first.dedicated_used_mb = higher(first.dedicated_used_mb, adapter.dedicated_used_mb);
                first.shared_used_mb = higher(first.shared_used_mb, adapter.shared_used_mb);
            }
            None => unique.push(adapter.clone()),
        }
    }
    let adapters = unique.as_slice();

    let listed: &[GpuInventory] = feed.inventory.as_ref().map_or(&[], |i| &i.gpus);
    let mut missing: Vec<&OsGpu> = Vec::new();
    for vendor in ["nvidia", "amd", "intel"] {
        // The helper's names can differ from Windows' in details, so the count per vendor decides how many are
        // missing and the names only which ones.
        let of_vendor = adapters.iter().filter(|a| a.vendor == vendor);
        let short = of_vendor.clone().count().saturating_sub(listed.iter().filter(|g| g.vendor == vendor).count());
        missing.extend(
            of_vendor.filter(|a| !listed.iter().any(|g| g.name.trim().eq_ignore_ascii_case(a.name.trim()))).take(short),
        );
    }
    if missing.is_empty() {
        return;
    }

    let inventory = feed.inventory.get_or_insert_with(Inventory::default);
    let sample = feed.sample.get_or_insert_with(|| Sample { t_ms, ..Default::default() });
    for adapter in missing {
        let gpu = GpuInventory {
            id: format!("/windows/{:x}", adapter.luid),
            name: adapter.name.clone(),
            vendor: adapter.vendor.clone(),
        };
        // Integrated graphics keep nearly everything in memory shared with the system; a card's own memory is what
        // fills up.
        let is_card = gpu_rank(&gpu) >= 2;
        let (used, total) = if is_card {
            (adapter.dedicated_used_mb, adapter.dedicated_total_mb)
        } else {
            let used = [adapter.dedicated_used_mb, adapter.shared_used_mb].into_iter().flatten().reduce(|a, b| a + b);
            (used, adapter.dedicated_total_mb + adapter.shared_total_mb)
        };
        sample.gpus.push(GpuSample {
            id: gpu.id.clone(),
            load_pct: adapter.load_pct,
            vram_used_mb: used,
            vram_total_mb: Some(total).filter(|t| *t > 0.0),
            ..Default::default()
        });
        inventory.gpus.push(gpu);
    }
}

/// 3 NVIDIA, 2 a discrete AMD or Intel Arc card, 1 integrated Radeon, 0 other integrated graphics.
fn gpu_rank(g: &GpuInventory) -> u8 {
    let name = g.name.to_ascii_uppercase();
    let words: Vec<&str> = name.split(|c: char| !c.is_ascii_alphanumeric()).filter(|w| !w.is_empty()).collect();
    match g.vendor.as_str() {
        "nvidia" => 3,
        // "AMD Radeon RX 7800 XT", "AMD Radeon PRO W7600" are cards; "AMD Radeon(TM) Graphics" and
        // "AMD Radeon 780M Graphics" are built into the CPU.
        "amd" if words.iter().any(|w| matches!(*w, "RX" | "PRO" | "VII" | "FURY")) => 2,
        "amd" => 1,
        // "Intel(R) Arc(TM) B580 Graphics" is a card; "Intel(R) Arc(TM) Graphics" is a Core Ultra's.
        "intel"
            if words.iter().any(|w| {
                (3..=4).contains(&w.len())
                    && matches!(w.as_bytes()[0], b'A' | b'B' | b'C')
                    && w[1..].bytes().all(|b| b.is_ascii_digit())
            }) =>
        {
            2
        }
        _ => 0,
    }
}

/// Why a sensor that needs no driver is missing.
pub fn sensor_reason(env: &EnvInfo) -> Missing {
    match env.sensors {
        SensorsState::Starting => Missing::SensorsStarting,
        SensorsState::Restarting | SensorsState::Unavailable => Missing::SensorsUnavailable,
        SensorsState::Running => Missing::NotSupported,
    }
}

/// Why a sensor that needs the PawnIO kernel driver (CPU temperature and power) is missing.
pub fn driver_reason(env: &EnvInfo) -> Missing {
    match sensor_reason(env) {
        Missing::NotSupported => {}
        other => return other,
    }
    if env.driver_disabled {
        Missing::DriverDisabled
    } else if !env.is_admin {
        Missing::NeedsAdmin
    } else if !env.pawn_io_installed {
        Missing::NeedsPawnIo
    } else {
        Missing::NotSupported
    }
}

/// Sensors occasionally report 0 or garbage for one read; don't let that become a peak.
fn plausible_temp(t: f32) -> bool {
    t.is_finite() && (1.0..=150.0).contains(&t)
}

#[cfg(test)]
mod tests {
    #[test]
    fn discrete_gpus_come_before_integrated_ones() {
        let gpu = |name: &str, vendor: &str| GpuInventory { id: name.into(), name: name.into(), vendor: vendor.into() };
        let pick = |list: &[GpuInventory]| primary_gpu(list).map(|g| g.name.clone());
        // Ryzen 7000 desktop with an RTX card: LibreHardwareMonitor may list the iGPU first.
        assert_eq!(
            pick(&[gpu("AMD Radeon(TM) Graphics", "amd"), gpu("NVIDIA GeForce RTX 4070", "nvidia")]).as_deref(),
            Some("NVIDIA GeForce RTX 4070")
        );
        assert_eq!(
            pick(&[gpu("AMD Radeon 780M Graphics", "amd"), gpu("AMD Radeon RX 7600S", "amd")]).as_deref(),
            Some("AMD Radeon RX 7600S")
        );
        assert_eq!(
            pick(&[gpu("Intel(R) UHD Graphics 770", "intel"), gpu("AMD Radeon RX 7800 XT", "amd")]).as_deref(),
            Some("AMD Radeon RX 7800 XT")
        );
        assert_eq!(
            pick(&[gpu("Intel(R) Arc(TM) Graphics", "intel"), gpu("Intel(R) Arc(TM) B580 Graphics", "intel")])
                .as_deref(),
            Some("Intel(R) Arc(TM) B580 Graphics")
        );
        assert_eq!(
            pick(&[gpu("Intel(R) Iris(R) Xe Graphics", "intel"), gpu("AMD Radeon(TM) Graphics", "amd")]).as_deref(),
            Some("AMD Radeon(TM) Graphics")
        );
        assert_eq!(
            pick(&[gpu("Intel(R) UHD Graphics", "intel")]).as_deref(),
            Some("Intel(R) UHD Graphics"),
            "the only GPU"
        );
        assert_eq!(
            pick(&[gpu("NVIDIA A", "nvidia"), gpu("NVIDIA B", "nvidia")]).as_deref(),
            Some("NVIDIA A"),
            "first of equals"
        );
        assert_eq!(pick(&[]), None);
    }

    use super::*;
    use crate::protocol::{CpuSample, SidecarMessage, parse_line};

    const INVENTORY: &str = r#"{"type":"inventory","cpu":null,"gpus":[{"id":"/gpu-intel-integrated/0","name":"Intel(R) UHD Graphics 730","vendor":"intel"},{"id":"/gpu-nvidia/0","name":"NVIDIA GeForce RTX 3060","vendor":"nvidia"}],"memory":{"type":"DDR5","speedMts":6000,"modules":2,"totalMb":32768,"channelMode":"Dual-channel","channelModeInferred":true}}"#;
    const SAMPLE: &str = r#"{"type":"sample","tMs":1,"cpu":null,"gpus":[{"id":"/gpu-nvidia/0","tempC":76,"hotspotC":91,"loadPct":98,"vramUsedMb":9000,"vramTotalMb":12288,"clockMhz":1882,"powerW":165}]}"#;

    fn feed() -> SensorFeed {
        let Some(SidecarMessage::Inventory(inventory)) = parse_line(INVENTORY).unwrap() else { panic!() };
        let Some(SidecarMessage::Sample(sample)) = parse_line(SAMPLE).unwrap() else { panic!() };
        SensorFeed {
            state: SensorsState::Running,
            inventory: Some(inventory),
            sample: Some(sample),
            ..Default::default()
        }
    }

    fn os() -> OsSample {
        OsSample {
            t_ms: 1.0,
            is_admin: false,
            cpu_name: Some("Intel(R) Core(TM) i5-14400".into()),
            mem_total_bytes: 32 * 1024 * 1024 * 1024,
            mem_available_bytes: 20 * 1024 * 1024 * 1024,
            ..Default::default()
        }
    }

    #[test]
    fn unelevated_cpu_temp_says_needs_admin() {
        let s = SnapshotBuilder::default().build(&os(), &feed());
        assert_eq!(s.cpu.temp_c, Reading::missing(Missing::NeedsAdmin));
        assert_eq!(s.cpu.power_w.missing, Some(Missing::NeedsAdmin));
        assert_eq!(s.cpu.throttle_c, 100.0);
        assert!(!s.cpu.throttle_measured);
    }

    #[test]
    fn elevated_without_pawnio_says_needs_driver() {
        let os = OsSample { is_admin: true, ..os() };
        let s = SnapshotBuilder::default().build(&os, &feed());
        assert_eq!(s.cpu.temp_c.missing, Some(Missing::NeedsPawnIo));
    }

    #[test]
    fn disabled_driver_wins_over_admin_hint() {
        let os = OsSample { driver_disabled: true, ..os() };
        let s = SnapshotBuilder::default().build(&os, &feed());
        assert_eq!(s.cpu.temp_c.missing, Some(Missing::DriverDisabled));
    }

    #[test]
    fn sidecar_down_reports_unavailable_for_everything() {
        let feed = SensorFeed { state: SensorsState::Unavailable, ..feed() };
        let s = SnapshotBuilder::default().build(&os(), &feed);
        assert_eq!(s.cpu.temp_c.missing, Some(Missing::SensorsUnavailable));
        let gpu = s.gpu.unwrap();
        assert_eq!(gpu.temp_c.value, Some(76.0), "last known values are still shown");
    }

    #[test]
    fn picks_discrete_gpu_over_integrated() {
        let s = SnapshotBuilder::default().build(&os(), &feed());
        let gpu = s.gpu.unwrap();
        assert_eq!(gpu.name, "NVIDIA GeForce RTX 3060");
        assert_eq!(gpu.temp_status, Some(Status::Warm));
        assert_eq!(gpu.hotspot_status, Some(Status::Warm));
        assert_eq!(gpu.load_pct.value, Some(98.0));
    }

    /// The test PC's two GPUs at the given loads; `None` leaves that GPU out of the sample.
    fn feed_with_loads(card: Option<f32>, integrated: Option<f32>) -> SensorFeed {
        let mut feed = feed();
        let sample = |id: &str, load: f32| GpuSample {
            id: id.into(),
            load_pct: Some(load),
            temp_c: Some(50.0 + load / 4.0),
            ..Default::default()
        };
        feed.sample.as_mut().unwrap().gpus =
            [card.map(|l| sample("/gpu-nvidia/0", l)), integrated.map(|l| sample("/gpu-intel-integrated/0", l))]
                .into_iter()
                .flatten()
                .collect();
        feed
    }

    fn shown(b: &mut SnapshotBuilder, card: Option<f32>, integrated: Option<f32>) -> GpuView {
        b.build(&os(), &feed_with_loads(card, integrated)).gpu.unwrap()
    }

    #[test]
    fn shows_integrated_graphics_while_the_card_is_idle() {
        let mut b = SnapshotBuilder::default();
        // A game on the integrated GPU: it takes five samples in a row, so a short burst changes nothing.
        for _ in 0..GPU_SWITCH_SAMPLES - 1 {
            assert_eq!(shown(&mut b, Some(1.0), Some(70.0)).name, "NVIDIA GeForce RTX 3060");
        }
        assert_eq!(shown(&mut b, Some(1.0), Some(5.0)).name, "NVIDIA GeForce RTX 3060", "the burst ended");
        for _ in 0..GPU_SWITCH_SAMPLES - 1 {
            assert_eq!(shown(&mut b, Some(1.0), Some(70.0)).idle_card, None);
        }
        let gpu = shown(&mut b, Some(1.0), Some(70.0));
        assert_eq!(gpu.name, "Intel(R) UHD Graphics 730");
        assert_eq!(gpu.idle_card.as_deref(), Some("NVIDIA GeForce RTX 3060"));
        assert_eq!(gpu.load_pct.value, Some(70.0));
        assert_eq!(gpu.temp_peak_c, Some(67.5), "the peak is this GPU's, not the card's");

        // With nothing busy the choice stays, and the card takes over again once it does the work, even though
        // driving the display keeps the integrated GPU a little busy.
        assert_eq!(shown(&mut b, Some(0.0), Some(2.0)).name, "Intel(R) UHD Graphics 730");
        for _ in 0..GPU_SWITCH_SAMPLES - 1 {
            assert_eq!(shown(&mut b, Some(95.0), Some(15.0)).name, "Intel(R) UHD Graphics 730");
        }
        let gpu = shown(&mut b, Some(95.0), Some(15.0));
        assert_eq!(gpu.name, "NVIDIA GeForce RTX 3060");
        assert_eq!(gpu.idle_card, None);
    }

    #[test]
    fn a_working_card_stays_shown_whatever_integrated_graphics_do() {
        let mut b = SnapshotBuilder::default();
        for (card, integrated) in [(Some(95.0), Some(60.0)), (Some(15.0), Some(60.0)), (Some(40.0), Some(100.0))] {
            for _ in 0..GPU_SWITCH_SAMPLES * 2 {
                assert_eq!(shown(&mut b, card, integrated).name, "NVIDIA GeForce RTX 3060", "{card:?} {integrated:?}");
            }
        }
    }

    #[test]
    fn a_card_with_no_reading_counts_as_idle() {
        // A laptop's card that is powered down drops out of the sample.
        let mut b = SnapshotBuilder::default();
        for _ in 0..GPU_SWITCH_SAMPLES - 1 {
            shown(&mut b, None, Some(55.0));
        }
        assert_eq!(shown(&mut b, None, Some(55.0)).name, "Intel(R) UHD Graphics 730");
    }

    fn os_gpu(luid: u64, name: &str, vendor: &str, load: f32) -> OsGpu {
        OsGpu {
            luid,
            name: name.into(),
            vendor: vendor.into(),
            load_pct: Some(load),
            dedicated_used_mb: Some(100.0),
            dedicated_total_mb: 128.0,
            shared_used_mb: Some(900.0),
            shared_total_mb: 16_000.0,
        }
    }

    #[test]
    fn integrated_graphics_the_helper_cannot_list_come_from_windows() {
        // A PC with no graphics card, not elevated: the helper's GPU list is empty.
        let mut feed = feed();
        feed.inventory.as_mut().unwrap().gpus.clear();
        feed.sample.as_mut().unwrap().gpus.clear();
        assert_eq!(SnapshotBuilder::default().build(&os(), &feed).gpu, None, "nothing to show before");

        add_os_gpus(&mut feed, &[os_gpu(0x15b25, "Intel(R) UHD Graphics 730", "intel", 64.0)], 1.0);
        let gpu = SnapshotBuilder::default().build(&os(), &feed).gpu.unwrap();
        assert_eq!(gpu.name, "Intel(R) UHD Graphics 730");
        assert_eq!(gpu.load_pct.value, Some(64.0));
        assert_eq!((gpu.vram_used_mb, gpu.vram_total_mb), (Some(1000.0), Some(16_128.0)), "shared memory counts");
        assert_eq!(gpu.idle_card, None);
        assert_eq!(gpu.temp_c.value, None, "Windows has no temperature for it");
    }

    #[test]
    fn windows_only_adds_gpus_the_helper_did_not_list() {
        let card = || os_gpu(0x1, "NVIDIA GeForce RTX 3060", "nvidia", 3.0);
        let integrated = || os_gpu(0x2, "Intel(R) UHD Graphics 730", "intel", 40.0);

        // Elevated with the driver: the helper lists both.
        let mut both = feed();
        add_os_gpus(&mut both, &[card(), integrated()], 1.0);
        assert_eq!(both, feed());

        // Not elevated: the helper lists the card only.
        let mut feed = feed();
        feed.inventory.as_mut().unwrap().gpus.retain(|g| g.vendor == "nvidia");
        add_os_gpus(&mut feed, &[card(), integrated()], 1.0);
        let ids: Vec<&str> = feed.inventory.as_ref().unwrap().gpus.iter().map(|g| g.id.as_str()).collect();
        assert_eq!(ids, ["/gpu-nvidia/0", "/windows/2"]);
        let sample = feed.sample.as_ref().unwrap();
        assert_eq!(sample.gpus.len(), 2);
        assert_eq!(sample.gpus[0].load_pct, Some(98.0), "the helper's reading for the card is untouched");
        assert_eq!(sample.gpus[1].load_pct, Some(40.0));

        // A name that differs in details is still the same GPU when the counts match.
        let mut renamed = self::feed();
        add_os_gpus(
            &mut renamed,
            &[
                os_gpu(0x1, "NVIDIA GeForce RTX 3060 ", "nvidia", 3.0),
                os_gpu(0x2, "Intel(R) UHD Graphics", "intel", 40.0),
            ],
            1.0,
        );
        assert_eq!(renamed, self::feed());
    }

    #[test]
    fn a_virtual_display_is_not_a_second_gpu() {
        let mut feed = feed();
        feed.inventory.as_mut().unwrap().gpus.clear();
        feed.sample.as_mut().unwrap().gpus.clear();
        let real = os_gpu(0x1, "Intel(R) UHD Graphics 730", "intel", 70.0);
        let virtual_display = OsGpu {
            dedicated_used_mb: None,
            shared_used_mb: None,
            ..os_gpu(0x2, "Intel(R) UHD Graphics 730", "intel", 0.0)
        };
        add_os_gpus(&mut feed, &[virtual_display, real], 1.0);
        assert_eq!(feed.inventory.as_ref().unwrap().gpus.len(), 1);
        let gpu = &feed.sample.as_ref().unwrap().gpus[0];
        assert_eq!((gpu.load_pct, gpu.vram_used_mb), (Some(70.0), Some(1000.0)));
    }

    #[test]
    fn windows_lists_the_gpus_while_the_helper_is_down() {
        let mut feed = SensorFeed { state: SensorsState::Unavailable, ..Default::default() };
        let card = OsGpu {
            dedicated_used_mb: Some(2000.0),
            dedicated_total_mb: 12_288.0,
            ..os_gpu(0x1, "NVIDIA GeForce RTX 3060", "nvidia", 55.0)
        };
        add_os_gpus(&mut feed, &[card], 7.0);
        let gpu = SnapshotBuilder::default().build(&os(), &feed).gpu.unwrap();
        assert_eq!(gpu.name, "NVIDIA GeForce RTX 3060");
        assert_eq!(gpu.load_pct.value, Some(55.0));
        assert_eq!((gpu.vram_used_mb, gpu.vram_total_mb), (Some(2000.0), Some(12_288.0)), "a card's own memory only");
        assert_eq!(gpu.temp_c.missing, Some(Missing::SensorsUnavailable));
    }

    #[test]
    fn busiest_gpu_load_is_the_highest_reading() {
        assert_eq!(busiest_gpu_load(feed_with_loads(Some(2.0), Some(64.0)).sample.as_ref().unwrap()), Some(64.0));
        assert_eq!(busiest_gpu_load(feed_with_loads(Some(90.0), None).sample.as_ref().unwrap()), Some(90.0));
        assert_eq!(busiest_gpu_load(feed_with_loads(None, None).sample.as_ref().unwrap()), None);
    }

    #[test]
    fn no_inventory_means_no_gpu_card_data() {
        let s = SnapshotBuilder::default().build(&os(), &SensorFeed::default());
        assert!(s.gpu.is_none());
        assert_eq!(s.cpu.temp_c.missing, Some(Missing::SensorsStarting));
    }

    #[test]
    fn measured_tjmax_and_peak_tracking() {
        let mut feed = feed();
        let mut b = SnapshotBuilder::default();
        let os = OsSample { is_admin: true, pawn_io_installed: true, ..os() };
        for t in [60.0, 88.0, 70.0, 0.0] {
            feed.sample.as_mut().unwrap().cpu =
                Some(CpuSample { temp_c: Some(t), tj_max_c: Some(100.0), package_power_w: Some(50.0) });
            b.build(&os, &feed);
        }
        let s = b.build(&os, &feed);
        assert_eq!(s.cpu.temp_peak_c, Some(88.0), "a 0 °C glitch is not a reading");
        assert!(s.cpu.throttle_measured);
        // Elevated with PawnIO, so a missing reading means the sensor itself gave nothing.
        assert_eq!(s.cpu.temp_c.missing, Some(Missing::NotSupported));
    }

    #[test]
    fn ram_view_uses_inventory_and_flags_paging_only_when_ram_is_short() {
        let os = OsSample { paging_pages_per_sec: Some(1024.0), ..os() };
        let r = SnapshotBuilder::default().build(&os, &feed()).ram;
        assert_eq!(r.total_mb, 32768.0);
        assert_eq!(r.used_mb, 12288.0);
        assert_eq!(r.used_pct, 37.5);
        assert_eq!(r.kind.as_deref(), Some("DDR5"));
        assert_eq!(r.speed_mts, Some(6000));
        assert_eq!(r.paging_mb_s, Some(4.0));
        assert!(!r.paging_active, "file loading: 37% used is no shortage");
        assert_eq!(r.windows_mb, 12288.0, "without a process split everything is attributed to Windows");

        let short = OsSample { mem_available_bytes: os.mem_total_bytes / 10, ..os };
        assert!(SnapshotBuilder::default().build(&short, &feed()).ram.paging_active, "the same reads at 90% used");
    }
}
