//! The PC check: one-off settings outside any game that cost frame rate, such as a monitor left at 60 Hz, RAM
//! below its rated speed or a graphics card in a slot with half its lanes.
//!
//! The app reads the raw facts (display modes, PCI properties, SMBIOS, a few registry values) and this module
//! turns them into checks, each with what was measured and how to fix it. Nothing here changes a setting.

use serde::{Deserialize, Serialize};
use ts_rs::TS;

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub enum CheckStatus {
    /// Costs frame rate or smoothness; worth fixing.
    Problem,
    /// Might help; a matter of taste or of the games played.
    Tip,
    /// Couldn't be read on this PC.
    Unknown,
    Ok,
}

/// A Windows Settings page a check can open. The app maps each one to a fixed `ms-settings:` address, so the
/// UI can never ask it to open anything else.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub enum SettingsPage {
    Display,
    Graphics,
    GameMode,
    Captures,
    Power,
    Mouse,
    Storage,
}

#[derive(Debug, Clone, PartialEq, Serialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct SetupCheck {
    /// Stable per check (and per monitor or GPU), for React keys.
    pub id: String,
    /// "Display", "Graphics", "Memory", "Windows" or "Storage".
    pub area: String,
    pub status: CheckStatus,
    pub title: String,
    /// What was measured, in a sentence or two.
    pub detail: String,
    /// How to fix it; `None` when nothing needs doing.
    pub fix: Option<String>,
    pub page: Option<SettingsPage>,
}

#[derive(Debug, Clone, PartialEq, Serialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct SetupReport {
    /// Problems first, then tips, checks that couldn't run, and what's fine.
    pub checks: Vec<SetupCheck>,
    pub problems: u32,
    pub tips: u32,
    /// Unix time in milliseconds.
    pub ran_at_ms: f64,
}

// ---------- Facts the app reads ----------

/// An active monitor.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct MonitorFacts {
    /// e.g. "DELL S2721DGF"; empty when the monitor doesn't say.
    pub name: String,
    /// The built-in screen of a laptop.
    pub internal: bool,
    pub width: u32,
    pub height: u32,
    /// The exact current rate, e.g. 59.94.
    pub current_hz: f64,
    /// The fastest rate Windows offers at the current resolution.
    pub max_hz: Option<u32>,
    /// Device instance ID of the GPU it's plugged into, e.g. `PCI\VEN_10DE&DEV_2504&…\4&8BD6E8D&0&0008`.
    pub adapter: Option<String>,
}

/// A PCI graphics adapter.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct GpuFacts {
    pub instance_id: String,
    pub name: String,
    pub vendor_id: Option<u16>,
    pub link_width: Option<u32>,
    pub max_link_width: Option<u32>,
    /// Windows' form, e.g. "32.0.15.8088".
    pub driver_version: Option<String>,
    /// Unix time in milliseconds.
    pub driver_date_ms: Option<f64>,
}

/// One memory module, from SMBIOS type 17.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct MemoryModule {
    pub size_mb: u32,
    /// "DDR4", "DDR5", …
    pub kind: Option<String>,
    /// The fastest the module reports it supports (often the standard speed, not its XMP/EXPO speed).
    pub max_mts: Option<u32>,
    /// The speed it runs at now.
    pub configured_mts: Option<u32>,
    pub part_number: Option<String>,
    pub device_locator: Option<String>,
    pub bank_locator: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Default)]
pub struct PowerFacts {
    /// Lowercase GUID without braces.
    pub plan_guid: Option<String>,
    pub plan_name: Option<String>,
    /// The Windows 11 power mode (only applies to the Balanced plan), lowercase GUID.
    pub overlay_guid: Option<String>,
    /// `Some(false)` on a desktop; `None` when Windows doesn't know.
    pub has_battery: Option<bool>,
    pub on_battery: bool,
}

#[derive(Debug, Clone, PartialEq, Default)]
pub struct SetupFacts {
    pub monitors: Vec<MonitorFacts>,
    pub gpus: Vec<GpuFacts>,
    pub memory: Vec<MemoryModule>,
    pub power: PowerFacts,
    /// `AutoGameModeEnabled`; `None` (not set) means on, Windows' default.
    pub game_mode: Option<bool>,
    /// `HwSchMode`; `None` when Windows hasn't recorded a choice.
    pub hags: Option<bool>,
    /// `SwapEffectUpgradeEnable` in DirectX's global settings; `None` when not set.
    pub windowed_optimizations: Option<bool>,
    /// Game Bar captures (`AppCaptureEnabled`); `None` means on.
    pub captures: Option<bool>,
    /// Game Bar's "record what happened" (`HistoricalCaptureEnabled`); `None` means off.
    pub background_recording: Option<bool>,
    /// "Enhance pointer precision" (`MouseSpeed` is "1").
    pub pointer_precision: Option<bool>,
    /// The Windows drive: letter, total and free bytes.
    pub system_drive: Option<(char, u64, u64)>,
}

// ---------- Evaluation ----------

const DAY_MS: f64 = 86_400_000.0;
const GB: f64 = 1024.0 * 1024.0 * 1024.0;

const POWER_SAVER: &str = "a1841308-3541-4fab-bc81-f71556f20b4a";
const HIGH_PERFORMANCE: &str = "8c5e7fda-e8bf-4a96-9a85-a6e23a8c635c";
const ULTIMATE: &str = "e9a42b02-d5df-448d-aa00-03f14749eb61";
/// Power mode "Best power efficiency".
const OVERLAY_EFFICIENCY: &str = "961cc777-2547-4f9d-8174-7d86181b8a7a";

/// Runs every check. `now_ms` is Unix time, for the driver's age.
pub fn evaluate(facts: &SetupFacts, now_ms: f64) -> SetupReport {
    let mut checks = Vec::new();
    display_checks(facts, &mut checks);
    gpu_checks(facts, now_ms, &mut checks);
    memory_checks(&facts.memory, &mut checks);
    windows_checks(facts, &mut checks);
    storage_check(facts.system_drive, &mut checks);

    // Stable: within a status, checks keep their area order.
    checks.sort_by_key(|c| c.status);
    let count = |s| checks.iter().filter(|c| c.status == s).count() as u32;
    SetupReport { problems: count(CheckStatus::Problem), tips: count(CheckStatus::Tip), checks, ran_at_ms: now_ms }
}

fn check(
    id: impl Into<String>,
    area: &str,
    status: CheckStatus,
    title: impl Into<String>,
    detail: impl Into<String>,
) -> SetupCheck {
    SetupCheck {
        id: id.into(),
        area: area.into(),
        status,
        title: title.into(),
        detail: detail.into(),
        fix: None,
        page: None,
    }
}

impl SetupCheck {
    fn fix(mut self, fix: impl Into<String>, page: Option<SettingsPage>) -> Self {
        self.fix = Some(fix.into());
        self.page = page;
        self
    }
}

fn monitor_name(m: &MonitorFacts, index: usize) -> String {
    match (m.name.trim(), m.internal) {
        ("", true) => "The built-in screen".into(),
        ("", false) => format!("Monitor {}", index + 1),
        (name, _) => name.into(),
    }
}

fn display_checks(facts: &SetupFacts, out: &mut Vec<SetupCheck>) {
    for (i, m) in facts.monitors.iter().enumerate() {
        let name = monitor_name(m, i);
        let id = format!("refresh:{i}");
        let current = m.current_hz.round() as u32;
        let res = format!("{} × {}", m.width, m.height);
        out.push(match m.max_hz {
            None => check(id, "Display", CheckStatus::Unknown, format!("{name}: refresh rate"), "Windows didn't list the rates this monitor supports."),
            Some(max) if f64::from(max) >= m.current_hz * 1.08 && max >= current + 5 => check(
                id,
                "Display",
                CheckStatus::Problem,
                format!("{name} runs at {current} Hz instead of {max} Hz"),
                format!(
                    "It supports {max} Hz at {res}. At {current} Hz you see at most {current} frames a second, however fast the \
                     game runs, and motion looks less smooth."
                ),
            )
            .fix(
                format!(
                    "Settings → System → Display → Advanced display → Choose a refresh rate: {max} Hz. If it doesn't stick, \
                     check the cable: DisplayPort, or HDMI 2.0 or newer, carries high refresh rates."
                ),
                Some(SettingsPage::Display),
            ),
            Some(_) => check(id, "Display", CheckStatus::Ok, format!("{name}: {current} Hz"), format!("The fastest it supports at {res}.")),
        });
    }

    // Which GPU the monitors are plugged into only matters when there's a graphics card.
    let gpu = |instance: &Option<String>| {
        let instance = instance.as_deref()?;
        facts.gpus.iter().find(|g| g.instance_id.eq_ignore_ascii_case(instance))
    };
    let Some(card) = facts.gpus.iter().find(|g| is_discrete(g)) else { return };
    let placed: Vec<(String, &GpuFacts)> =
        facts.monitors.iter().enumerate().filter_map(|(i, m)| Some((monitor_name(m, i), gpu(&m.adapter)?))).collect();
    if placed.is_empty() {
        return;
    }
    let on_igpu: Vec<&(String, &GpuFacts)> = placed.iter().filter(|(_, g)| !is_discrete(g)).collect();
    let desktop = facts.power.has_battery == Some(false);
    let fix = "Plug the monitor into a port on the graphics card: the separate row of ports lower down on the back of \
               the PC, not the ones next to USB on the motherboard.";
    if on_igpu.is_empty() {
        out.push(check(
            "ports",
            "Display",
            CheckStatus::Ok,
            format!("Monitors are plugged into the {}", short_gpu(&card.name)),
            "Games draw on the graphics card and show directly on your screen.",
        ));
    } else if on_igpu.len() == placed.len() && desktop {
        let (monitor, igpu) = on_igpu[0];
        out.push(
            check(
                "ports",
                "Display",
                CheckStatus::Problem,
                "Your monitor is plugged into the motherboard",
                format!(
                    "{monitor} is connected to {}, the processor's built-in graphics. Games then either run on it or have \
                     every frame copied over from the {}, which costs frame rate and adds delay.",
                    igpu.name,
                    short_gpu(&card.name)
                ),
            )
            .fix(fix, None),
        );
    } else if desktop {
        let names: Vec<&str> = on_igpu.iter().map(|(n, _)| n.as_str()).collect();
        out.push(
            check(
                "ports",
                "Display",
                CheckStatus::Tip,
                format!("{} is plugged into the motherboard", join_names(&names)),
                format!(
                    "Fine for a second screen, but a game shown on it runs on {} or is copied over from the {}. Play on the \
                     monitor connected to the graphics card.",
                    on_igpu[0].1.name,
                    short_gpu(&card.name)
                ),
            )
            .fix(fix, None),
        );
    }
}

fn join_names(names: &[&str]) -> String {
    match names {
        [] => String::new(),
        [one] => (*one).into(),
        [rest @ .., last] => format!("{} and {last}", rest.join(", ")),
    }
}

/// "NVIDIA GeForce RTX 3060" → "RTX 3060"; other names unchanged.
fn short_gpu(name: &str) -> &str {
    name.strip_prefix("NVIDIA GeForce ").or_else(|| name.strip_prefix("AMD Radeon ")).unwrap_or(name)
}

const NVIDIA: u16 = 0x10DE;
const AMD: u16 = 0x1002;
const INTEL: u16 = 0x8086;

/// A graphics card rather than a processor's built-in graphics. Windows has no flag for this without creating a
/// Direct3D device, so it goes by vendor and name: NVIDIA only makes cards; AMD's built-in GPUs are named
/// "… Graphics" ("AMD Radeon(TM) 780M Graphics"); Intel's cards are "Arc A…" and "Arc B…" models.
pub fn is_discrete(gpu: &GpuFacts) -> bool {
    let name = gpu.name.to_ascii_uppercase();
    match gpu.vendor_id {
        Some(NVIDIA) => true,
        Some(AMD) => !name.trim_end().ends_with("GRAPHICS"),
        Some(INTEL) => {
            let arc = name.replace("(TM)", "");
            arc.split("ARC ").nth(1).is_some_and(|rest| {
                let mut c = rest.chars();
                matches!(c.next(), Some('A' | 'B')) && c.next().is_some_and(|d| d.is_ascii_digit())
            })
        }
        _ => false,
    }
}

/// NVIDIA's own driver number from Windows' version: "32.0.15.8088" → "580.88". Other vendors' versions are
/// shown as Windows reports them.
pub fn driver_label(vendor_id: Option<u16>, version: &str) -> String {
    let parts: Vec<u32> = version.split('.').filter_map(|p| p.parse().ok()).collect();
    match (vendor_id, parts.as_slice()) {
        (Some(NVIDIA), [_, _, third, fourth]) if *fourth < 10_000 => {
            let n = (third % 10) * 10_000 + fourth;
            format!("{}.{:02}", n / 100, n % 100)
        }
        _ => version.into(),
    }
}

fn gpu_checks(facts: &SetupFacts, now_ms: f64, out: &mut Vec<SetupCheck>) {
    let cards: Vec<&GpuFacts> = facts.gpus.iter().filter(|g| is_discrete(g)).collect();
    // Without a graphics card, the built-in GPU is the one games use.
    let gaming: Vec<&GpuFacts> = if cards.is_empty() { facts.gpus.iter().collect() } else { cards.clone() };

    for (i, g) in cards.iter().enumerate() {
        let id = format!("pcie:{i}");
        let name = short_gpu(&g.name);
        out.push(match (g.link_width, g.max_link_width) {
            (Some(now), Some(max)) if now > 0 && now < max => check(
                id,
                "Graphics",
                CheckStatus::Problem,
                format!("{name} runs at PCIe x{now} instead of x{max}"),
                format!(
                    "The card's slot connection uses {now} of its {max} lanes. That costs frame rate in some games, most \
                     when VRAM runs short and textures stream over the slot."
                ),
            )
            .fix(
                "Put the card in the top full-length slot (the one nearest the processor) and make sure it's pushed all the way \
                 in. On some boards, using certain M.2 slots takes lanes from it: the motherboard manual says which.",
                None,
            ),
            (Some(now), Some(max)) if now > 0 => {
                check(id, "Graphics", CheckStatus::Ok, format!("{name}: PCIe x{now}"), format!("Its full width (x{max})."))
            }
            _ => check(id, "Graphics", CheckStatus::Unknown, format!("{name}: PCIe link"), "Windows didn't report the slot's link width."),
        });
    }

    for (i, g) in gaming.iter().enumerate() {
        let (Some(version), Some(date)) = (&g.driver_version, g.driver_date_ms) else { continue };
        let label = driver_label(g.vendor_id, version);
        let months = ((now_ms - date) / (30.44 * DAY_MS)).floor().max(0.0) as u32;
        let age = match months {
            0 => "less than a month old".to_owned(),
            1 => "1 month old".to_owned(),
            m => format!("{m} months old"),
        };
        let name = short_gpu(&g.name);
        let id = format!("driver:{i}");
        out.push(if months >= 6 {
            let from = match g.vendor_id {
                Some(NVIDIA) => "the NVIDIA app or nvidia.com/drivers",
                Some(AMD) => "AMD Software: Adrenalin Edition or amd.com/support",
                Some(INTEL) => "Intel Graphics Software or intel.com",
                _ => "the manufacturer's website",
            };
            check(
                id,
                "Graphics",
                CheckStatus::Tip,
                format!("{name} driver is {age}"),
                format!("Version {label}. New drivers often fix performance and stutter in recent games."),
            )
            .fix(format!("Get the latest driver from {from}."), None)
        } else {
            check(id, "Graphics", CheckStatus::Ok, format!("{name} driver: {label}"), format!("Recent: {age}."))
        });
    }

    match facts.hags {
        Some(true) => out.push(check("hags", "Graphics", CheckStatus::Ok, "Hardware-accelerated GPU scheduling is on", "Needed for DLSS Frame Generation.")),
        Some(false) if !cards.is_empty() => out.push(
            check(
                "hags",
                "Graphics",
                CheckStatus::Tip,
                "Hardware-accelerated GPU scheduling is off",
                "NVIDIA's DLSS Frame Generation needs it, and it can lower input delay a little. Older games don't care either way.",
            )
            .fix("Settings → System → Display → Graphics → Advanced graphics settings, then restart the PC.", Some(SettingsPage::Graphics)),
        ),
        _ => {}
    }

    match facts.windowed_optimizations {
        Some(true) => out.push(check("windowed", "Graphics", CheckStatus::Ok, "Optimisations for windowed games are on", "Borderless and windowed games get the same low delay as fullscreen.")),
        Some(false) => out.push(
            check(
                "windowed",
                "Graphics",
                CheckStatus::Tip,
                "Optimisations for windowed games are off",
                "Turning them on lowers input delay in older borderless and windowed games, which is also where FrameCulprit's overlay shows.",
            )
            .fix("Settings → System → Display → Graphics → Optimisations for windowed games.", Some(SettingsPage::Graphics)),
        ),
        None => {}
    }
}

/// The rated speed in a memory kit's part number, in MT/s. Vendors encode it differently:
/// "CMK32GX5M2B6000C36" (Corsair), "F5-6000J3038F16G" (G.Skill), "FF3D516G6000HC38A" (TeamGroup) carry it in
/// full, "KF560C36BBK2" (Kingston FURY: 60 → 6000) and "BL8G32C16U4B" (Crucial: 32 → 3200) in hundreds.
/// Plain manufacturer part numbers ("M425R1GB4BB0-CQKOD") carry none, and this returns `None`.
pub fn rated_mts_from_part(part: &str) -> Option<u32> {
    let p = part.trim().to_ascii_uppercase();
    let b = p.as_bytes();
    // Digit runs as (start, end).
    let mut runs = Vec::new();
    let mut i = 0;
    while i < b.len() {
        if b[i].is_ascii_digit() {
            let start = i;
            while i < b.len() && b[i].is_ascii_digit() {
                i += 1;
            }
            runs.push((start, i));
        } else {
            i += 1;
        }
    }
    let value = |s: usize, e: usize| p[s..e].parse::<u32>().ok();
    let next = |e: usize| b.get(e).copied();

    // Four digits followed by the timings: C36, J3038, HC38, CL16, Z30 (Corsair's EXPO kits).
    for &(s, e) in &runs {
        if e - s == 4
            && matches!(next(e), Some(b'C' | b'J' | b'H' | b'Z'))
            && let Some(v) = value(s, e).filter(|v| (1600..=10_000).contains(v))
        {
            return Some(v);
        }
    }
    // Kingston FURY and HyperX: KF/HX, the generation digit, two digits of speed, then C.
    if (p.starts_with("KF") || p.starts_with("HX"))
        && b.len() > 5
        && b[5] == b'C'
        && p[2..5].bytes().all(|c| c.is_ascii_digit())
        && let Some(v) = value(3, 5)
    {
        return Some(v * 100);
    }
    // Two digits after a letter, then C and two digits of latency: Crucial's "G32C16".
    for &(s, e) in &runs {
        if e - s == 2
            && s > 0
            && b[s - 1].is_ascii_alphabetic()
            && next(e) == Some(b'C')
            && b.get(e + 1).is_some_and(|c| c.is_ascii_digit())
            && let Some(v) = value(s, e).filter(|v| (16..=96).contains(v))
        {
            return Some(v * 100);
        }
    }
    None
}

/// Which memory channel a module sits in, from its SMBIOS locators. Intel's DDR5 platforms put each module on
/// its own controller ("Controller0-ChannelA-DIMM1", "Controller1-ChannelA-DIMM1"), so the controller is part of
/// the key. `None` when the locators don't say.
pub fn channel_key(device: Option<&str>, bank: Option<&str>) -> Option<String> {
    let text = format!("{} {}", device.unwrap_or(""), bank.unwrap_or("")).to_ascii_uppercase();
    let controller = text.find("CONTROLLER").and_then(|i| text[i + 10..].chars().next()).filter(|c| c.is_ascii_digit());
    let channel = letter_after(&text, "CHANNEL")
        .or_else(|| letter_after(&text, "CH"))
        // Slot names: "DIMM_A1", "DDR5-B2", "DIMMA2".
        .or_else(|| slot_letter(&text, "DIMM"))
        .or_else(|| slot_letter(&text, "DDR"))?;
    Some(format!("{}{}", controller.unwrap_or('-'), channel))
}

/// "CHANNEL A", "CHANNELB", "CHANNEL-A" → 'A'. The letter must stand alone ("CHANNELAB" isn't one).
fn letter_after(text: &str, word: &str) -> Option<char> {
    let mut from = 0;
    while let Some(pos) = text[from..].find(word) {
        let start = from + pos;
        from = start + word.len();
        // "CH" must start a word, so it doesn't match inside "CACHE" or "CHANNEL".
        if start > 0 && text.as_bytes()[start - 1].is_ascii_alphabetic() {
            continue;
        }
        let rest = text[from..].trim_start_matches([' ', '-', '_']);
        let mut c = rest.chars();
        if let Some(l @ 'A'..='H') = c.next()
            && !c.next().is_some_and(|n| n.is_ascii_alphabetic())
        {
            return Some(l);
        }
    }
    None
}

/// "DIMM_A1", "DDR5-B2" → the letter before the slot number.
fn slot_letter(text: &str, word: &str) -> Option<char> {
    let i = text.find(word)? + word.len();
    let rest = text[i..].trim_start_matches(|c: char| c.is_ascii_digit()).trim_start_matches([' ', '-', '_']);
    let mut c = rest.chars();
    match (c.next(), c.next()) {
        (Some(l @ 'A'..='H'), Some(d)) if d.is_ascii_digit() => Some(l),
        _ => None,
    }
}

fn memory_checks(modules: &[MemoryModule], out: &mut Vec<SetupCheck>) {
    let modules: Vec<&MemoryModule> = modules.iter().filter(|m| m.size_mb > 0).collect();
    if modules.is_empty() {
        out.push(check(
            "ram-speed",
            "Memory",
            CheckStatus::Unknown,
            "RAM speed",
            "Windows didn't report the memory modules.",
        ));
        return;
    }
    let kind = modules.iter().find_map(|m| m.kind.clone()).unwrap_or_else(|| "RAM".into());
    let configured = modules.iter().filter_map(|m| m.configured_mts).filter(|&s| s > 0).min();
    // The slowest module sets the kit's speed. A module's own maximum is usually its standard speed, so only a part
    // number proves it's rated faster than what it runs at.
    let slowest = |rating: &dyn Fn(&MemoryModule) -> Option<u32>| {
        modules.iter().map(|m| rating(m)).collect::<Option<Vec<u32>>>().and_then(|v| v.into_iter().min())
    };
    let from_part = slowest(&|m| m.part_number.as_deref().and_then(rated_mts_from_part));
    let rated = slowest(&|m| m.part_number.as_deref().and_then(rated_mts_from_part).into_iter().chain(m.max_mts).max());
    let part = modules.iter().find_map(|m| m.part_number.as_deref().map(str::trim).filter(|p| !p.is_empty()));
    let bios = "Restart into the BIOS (usually Del or F2 while the PC starts) and turn on XMP (Intel boards; some call it \
                DOCP or EXPO) or EXPO (AMD boards), then save and restart. If the PC won't start afterwards, most boards go \
                back to safe settings after a few tries.";

    out.push(match (configured, rated) {
        (None, _) => check("ram-speed", "Memory", CheckStatus::Unknown, "RAM speed", "The modules don't report the speed they run at."),
        (Some(now), Some(rated)) if now + 50 < rated => check(
            "ram-speed",
            "Memory",
            CheckStatus::Problem,
            format!("RAM runs at {now} MT/s, below its rated {rated} MT/s"),
            format!(
                "Your {kind}{} is rated for {rated} MT/s but runs at the standard safe speed. Faster RAM raises 1% lows most \
                 in CPU-heavy games.",
                part.map(|p| format!(" ({p})")).unwrap_or_default()
            ),
        )
        .fix(bios, None),
        (Some(now), _) if from_part.is_some() => {
            check("ram-speed", "Memory", CheckStatus::Ok, format!("RAM runs at its rated {now} MT/s"), format!("Your {kind} runs as fast as its part number says it can."))
        }
        (Some(now), _) if standard_speed(&kind, now) => check(
            "ram-speed",
            "Memory",
            CheckStatus::Tip,
            format!("RAM runs at {now} MT/s, the standard speed"),
            format!(
                "If your {kind} was sold as faster (the box or the sticker on the module says {kind}-6000, for example), it's \
                 running below its speed."
            ),
        )
        .fix(bios, None),
        (Some(now), _) => check("ram-speed", "Memory", CheckStatus::Ok, format!("RAM runs at {now} MT/s"), format!("Above {kind}'s standard speed: XMP/EXPO is on, or the modules are rated this fast.")),
    });

    let keys: Option<Vec<String>> =
        modules.iter().map(|m| channel_key(m.device_locator.as_deref(), m.bank_locator.as_deref())).collect();
    let more = "a second, identical module usually raises frame rate in CPU-heavy games, often by a lot.";
    out.push(match (modules.len(), keys) {
        (1, _) => check(
            "ram-channels",
            "Memory",
            CheckStatus::Problem,
            "One RAM module: single-channel",
            format!("With one module the processor gets half the memory bandwidth it could use; {more}"),
        )
        .fix("Add a matching module (same size and speed) in the slot the motherboard manual names for two modules.", None),
        (n, Some(keys)) if keys.iter().all(|k| *k == keys[0]) => check(
            "ram-channels",
            "Memory",
            CheckStatus::Problem,
            format!("All {n} RAM modules are on one channel"),
            format!("They're in slots that share a channel, so the processor gets half the memory bandwidth; {more}"),
        )
        .fix(
            "Move the modules to the slots the motherboard manual names for two modules, usually the second and fourth from the \
             processor (A2 and B2).",
            None,
        ),
        (n, Some(_)) => check("ram-channels", "Memory", CheckStatus::Ok, format!("Dual-channel ({n} modules)"), "The processor gets the full memory bandwidth."),
        (n, None) => check("ram-channels", "Memory", CheckStatus::Ok, format!("{n} RAM modules"), "Probably dual-channel; the board doesn't say which slots they're in."),
    });
}

/// The speed a module runs at with XMP/EXPO off.
fn standard_speed(kind: &str, mts: u32) -> bool {
    match kind {
        "DDR5" | "LPDDR5" => mts <= 4800,
        "DDR4" | "LPDDR4" => mts <= 2666,
        "DDR3" => mts <= 1600,
        _ => false,
    }
}

fn windows_checks(facts: &SetupFacts, out: &mut Vec<SetupCheck>) {
    let p = &facts.power;
    let plan = p.plan_name.clone().unwrap_or_else(|| "Unknown".into());
    let guid = p.plan_guid.as_deref();
    out.push(if p.on_battery {
        check(
            "power",
            "Windows",
            CheckStatus::Problem,
            "Running on battery",
            "Laptops hold the processor and graphics far below full speed on battery, often at half the frame rate.",
        )
        .fix("Plug in the charger while you play.", None)
    } else if guid == Some(POWER_SAVER) {
        check(
            "power",
            "Windows",
            CheckStatus::Problem,
            "The Power saver plan is on",
            "It keeps the processor slow to save energy, which lowers frame rate and 1% lows.",
        )
        .fix(
            "Control Panel → Power Options → Balanced (or a profile in FrameCulprit can switch plans while you play).",
            Some(SettingsPage::Power),
        )
    } else if p.overlay_guid.as_deref() == Some(OVERLAY_EFFICIENCY)
        && guid != Some(HIGH_PERFORMANCE)
        && guid != Some(ULTIMATE)
    {
        check(
            "power",
            "Windows",
            CheckStatus::Problem,
            "Power mode is Best power efficiency",
            "Windows holds the processor back to save energy, which lowers frame rate.",
        )
        .fix("Settings → System → Power → Power mode: Balanced or Best performance.", Some(SettingsPage::Power))
    } else {
        check(
            "power",
            "Windows",
            CheckStatus::Ok,
            format!("Power plan: {plan}"),
            "Balanced is fine for games on current processors; High performance gains little.",
        )
    });

    out.push(if facts.game_mode == Some(false) {
        check(
            "game-mode",
            "Windows",
            CheckStatus::Tip,
            "Game Mode is off",
            "Game Mode stops Windows Update installing drivers and showing restart prompts while you play, and gives the game priority.",
        )
        .fix("Settings → Gaming → Game Mode.", Some(SettingsPage::GameMode))
    } else {
        check("game-mode", "Windows", CheckStatus::Ok, "Game Mode is on", "Windows Update waits while you play.")
    });

    let recording = facts.captures != Some(false) && facts.background_recording == Some(true);
    out.push(if recording {
        check(
            "recording",
            "Windows",
            CheckStatus::Tip,
            "Game Bar records in the background",
            "\"Record what happened\" keeps recording the last moments of every game, which uses the graphics card's video \
             encoder and a little of its time.",
        )
        .fix("Settings → Gaming → Captures → Record what happened: off (unless you use it to save clips).", Some(SettingsPage::Captures))
    } else {
        check("recording", "Windows", CheckStatus::Ok, "No background recording", "Game Bar doesn't record unless you ask it to.")
    });

    match facts.pointer_precision {
        Some(true) => out.push(
            check(
                "mouse",
                "Windows",
                CheckStatus::Tip,
                "Mouse acceleration is on",
                "\"Enhance pointer precision\" moves the pointer further when you move the mouse faster. Most shooters read the \
                 mouse directly and ignore it, but in games that don't, the same flick doesn't always turn the same amount.",
            )
            .fix("Settings → Bluetooth & devices → Mouse → Additional mouse settings → Pointer Options → Enhance pointer precision: off.", Some(SettingsPage::Mouse)),
        ),
        Some(false) => out.push(check("mouse", "Windows", CheckStatus::Ok, "Mouse acceleration is off", "The pointer moves the same distance for the same hand movement.")),
        None => {}
    }
}

fn storage_check(drive: Option<(char, u64, u64)>, out: &mut Vec<SetupCheck>) {
    let Some((letter, total, free)) = drive.filter(|d| d.1 > 0) else { return };
    let free_gb = free as f64 / GB;
    let used_pct = 100.0 - free as f64 * 100.0 / total as f64;
    let fix = "Settings → System → Storage → Cleanup recommendations, or move games you don't play to another drive.";
    out.push(if free_gb < 10.0 {
        check(
            "space",
            "Storage",
            CheckStatus::Problem,
            format!("{letter}: is nearly full ({free_gb:.0} GB free)"),
            "Windows needs free space on its drive for the page file, updates and games' shader caches. When it runs out, \
             games stutter or crash.",
        )
        .fix(fix, Some(SettingsPage::Storage))
    } else if used_pct >= 90.0 && free_gb < 50.0 {
        check(
            "space",
            "Storage",
            CheckStatus::Tip,
            format!("{letter}: is {used_pct:.0}% full ({free_gb:.0} GB free)"),
            "Leave some room: the page file, updates and shader caches all grow on the Windows drive.",
        )
        .fix(fix, Some(SettingsPage::Storage))
    } else {
        check("space", "Storage", CheckStatus::Ok, format!("{letter}: has {free_gb:.0} GB free"), "Plenty for the page file, updates and shader caches.")
    });
}

// ---------- Raw data helpers ----------

/// The display adapter path Windows gives for a monitor (`\\?\PCI#VEN_10DE&…#4&8bd6e8d&0&0008#{guid}`) as a
/// device instance ID (`PCI\VEN_10DE&…\4&8bd6e8d&0&0008`).
pub fn instance_from_adapter_path(path: &str) -> Option<String> {
    let rest = path.strip_prefix(r"\\?\")?;
    let rest = rest.rfind("#{").map_or(rest, |i| &rest[..i]);
    (!rest.is_empty()).then(|| rest.replace('#', r"\"))
}

/// "PCI\VEN_10DE&DEV_2504&…" → 0x10DE.
pub fn vendor_from_instance(id: &str) -> Option<u16> {
    let i = id.to_ascii_uppercase().find("VEN_")? + 4;
    u16::from_str_radix(id.get(i..i + 4)?, 16).ok()
}

/// Reads `key=value;` pairs, as in DirectX's `DirectXUserGlobalSettings` ("SwapEffectUpgradeEnable=1;").
pub fn semicolon_flag(settings: &str, key: &str) -> Option<bool> {
    settings.split(';').find_map(|pair| {
        let (k, v) = pair.split_once('=')?;
        k.trim().eq_ignore_ascii_case(key).then(|| v.trim() == "1")
    })
}

/// Memory modules from the raw SMBIOS table (`GetSystemFirmwareTable('RSMB')`): an 8-byte header, then the
/// structures. Empty slots (size 0) are left out.
pub fn smbios_memory(raw: &[u8]) -> Vec<MemoryModule> {
    let Some(len) = raw.get(4..8).map(|b| u32::from_le_bytes([b[0], b[1], b[2], b[3]]) as usize) else {
        return Vec::new();
    };
    let table = &raw[8..raw.len().min(8 + len)];
    let mut out = Vec::new();
    let mut at = 0;
    while at + 4 <= table.len() {
        let kind = table[at];
        let formatted = table[at + 1] as usize;
        if formatted < 4 || at + formatted > table.len() {
            break;
        }
        let s = &table[at..at + formatted];
        // The string set follows the formatted area and ends with two zero bytes.
        let strings_start = at + formatted;
        let mut end = strings_start;
        while end + 1 < table.len() && !(table[end] == 0 && table[end + 1] == 0) {
            end += 1;
        }
        let strings: Vec<&[u8]> = table[strings_start..end].split(|&c| c == 0).collect();
        let string = |offset: usize| -> Option<String> {
            let index = *s.get(offset)? as usize;
            let text = String::from_utf8_lossy(strings.get(index.checked_sub(1)?)?).trim().to_owned();
            (!text.is_empty()).then_some(text)
        };
        let word = |o: usize| s.get(o..o + 2).map(|b| u16::from_le_bytes([b[0], b[1]]));
        let dword = |o: usize| s.get(o..o + 4).map(|b| u32::from_le_bytes([b[0], b[1], b[2], b[3]]));

        if kind == 17 {
            let size_mb = match word(0x0C) {
                None | Some(0) | Some(0xFFFF) => 0,
                Some(0x7FFF) => dword(0x1C).map_or(0, |d| d & 0x7FFF_FFFF),
                Some(w) if w & 0x8000 != 0 => u32::from(w & 0x7FFF) / 1024,
                Some(w) => u32::from(w),
            };
            let speed = |o: usize, ext: usize| match word(o) {
                None | Some(0) => None,
                Some(0xFFFF) => dword(ext).filter(|&d| d > 0),
                Some(w) => Some(u32::from(w)),
            };
            let kind = s.get(0x12).and_then(|&t| match t {
                0x18 => Some("DDR3"),
                0x1A => Some("DDR4"),
                0x1D => Some("LPDDR3"),
                0x1E => Some("LPDDR4"),
                0x22 => Some("DDR5"),
                0x23 => Some("LPDDR5"),
                _ => None,
            });
            if size_mb > 0 {
                out.push(MemoryModule {
                    size_mb,
                    kind: kind.map(Into::into),
                    max_mts: speed(0x15, 0x54),
                    configured_mts: speed(0x20, 0x58),
                    part_number: string(0x1A),
                    device_locator: string(0x10),
                    bank_locator: string(0x11),
                });
            }
        } else if kind == 127 {
            break;
        }
        at = end + 2;
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    const NOW: f64 = 1_792_195_200_000.0; // 2026-10-17

    fn rtx() -> GpuFacts {
        GpuFacts {
            instance_id: r"PCI\VEN_10DE&DEV_2504&SUBSYS_397D1462&REV_A1\4&8BD6E8D&0&0008".into(),
            name: "NVIDIA GeForce RTX 3060".into(),
            vendor_id: Some(NVIDIA),
            link_width: Some(16),
            max_link_width: Some(16),
            driver_version: Some("32.0.15.8088".into()),
            driver_date_ms: Some(NOW - 30.0 * DAY_MS),
        }
    }

    fn uhd() -> GpuFacts {
        GpuFacts {
            instance_id: r"PCI\VEN_8086&DEV_A782&SUBSYS_D0001458&REV_04\3&11583659&0&10".into(),
            name: "Intel(R) UHD Graphics 730".into(),
            vendor_id: Some(INTEL),
            ..Default::default()
        }
    }

    fn monitor(name: &str, hz: f64, max: Option<u32>, adapter: &GpuFacts) -> MonitorFacts {
        MonitorFacts {
            name: name.into(),
            width: 2560,
            height: 1440,
            current_hz: hz,
            max_hz: max,
            adapter: Some(adapter.instance_id.clone()),
            ..Default::default()
        }
    }

    fn ddr5(locator: &str, part: &str, max: u32, configured: u32) -> MemoryModule {
        MemoryModule {
            size_mb: 16384,
            kind: Some("DDR5".into()),
            max_mts: Some(max),
            configured_mts: Some(configured),
            part_number: Some(part.into()),
            device_locator: Some(locator.into()),
            bank_locator: Some("BANK 0".into()),
        }
    }

    fn desktop() -> SetupFacts {
        SetupFacts {
            monitors: vec![monitor("DELL S2721DGF", 143.97, Some(144), &rtx())],
            gpus: vec![uhd(), rtx()],
            memory: vec![
                ddr5("DDR5-A1", "CMK32GX5M2B6000C36", 4800, 6000),
                ddr5("DDR5-B1", "CMK32GX5M2B6000C36", 4800, 6000),
            ],
            power: PowerFacts {
                plan_guid: Some("381b4222-f694-41f0-9685-ff5bb260df2e".into()),
                plan_name: Some("Balanced".into()),
                has_battery: Some(false),
                ..Default::default()
            },
            system_drive: Some(('C', 1000 * GB as u64, 400 * GB as u64)),
            ..Default::default()
        }
    }

    fn find<'a>(r: &'a SetupReport, id: &str) -> &'a SetupCheck {
        r.checks.iter().find(|c| c.id == id).unwrap_or_else(|| panic!("no check {id}: {:#?}", r.checks))
    }

    #[test]
    fn a_well_set_up_desktop_has_no_problems() {
        let r = evaluate(&desktop(), NOW);
        assert_eq!((r.problems, r.tips), (0, 0), "{:#?}", r.checks);
        assert_eq!(find(&r, "refresh:0").title, "DELL S2721DGF: 144 Hz");
        assert_eq!(find(&r, "ports").status, CheckStatus::Ok);
        assert_eq!(find(&r, "pcie:0").title, "RTX 3060: PCIe x16");
        assert_eq!(find(&r, "driver:0").title, "RTX 3060 driver: 580.88");
        assert_eq!(find(&r, "ram-speed").title, "RAM runs at its rated 6000 MT/s");
        assert_eq!(find(&r, "ram-channels").title, "Dual-channel (2 modules)");
        // HAGS, windowed optimisations and the mouse aren't shown when Windows has no recorded choice.
        assert!(r.checks.iter().all(|c| !["hags", "windowed", "mouse"].contains(&c.id.as_str())));
    }

    #[test]
    fn a_monitor_below_its_fastest_rate_is_a_problem() {
        let mut f = desktop();
        f.monitors[0].current_hz = 59.95;
        let r = evaluate(&f, NOW);
        let c = find(&r, "refresh:0");
        assert_eq!(c.status, CheckStatus::Problem);
        assert_eq!(c.title, "DELL S2721DGF runs at 60 Hz instead of 144 Hz");
        assert_eq!(c.page, Some(SettingsPage::Display));
        assert_eq!(r.checks[0].id, "refresh:0", "problems come first");
        // 59.94 on a 60 Hz panel is its fastest.
        f.monitors[0].current_hz = 59.94;
        f.monitors[0].max_hz = Some(60);
        assert_eq!(find(&evaluate(&f, NOW), "refresh:0").status, CheckStatus::Ok);
        f.monitors[0].max_hz = None;
        assert_eq!(find(&evaluate(&f, NOW), "refresh:0").status, CheckStatus::Unknown);
    }

    #[test]
    fn monitors_on_the_motherboard() {
        let mut f = desktop();
        f.monitors = vec![monitor("", 60.0, Some(60), &uhd())];
        let c = find(&evaluate(&f, NOW), "ports").clone();
        assert_eq!(c.status, CheckStatus::Problem);
        assert!(c.detail.starts_with("Monitor 1 is connected to Intel(R) UHD Graphics 730"), "{}", c.detail);

        // A second screen on the motherboard is only a tip.
        f.monitors.insert(0, monitor("MSI G27C4", 100.0, Some(100), &rtx()));
        let c = find(&evaluate(&f, NOW), "ports").clone();
        assert_eq!((c.status, c.title.as_str()), (CheckStatus::Tip, "Monitor 2 is plugged into the motherboard"));

        // On a laptop the built-in screen is wired to the processor's graphics: normal, so nothing is said.
        f.power.has_battery = Some(true);
        assert!(evaluate(&f, NOW).checks.iter().all(|c| c.id != "ports"));

        // Without a graphics card there's nothing to compare.
        f.gpus = vec![uhd()];
        f.power.has_battery = Some(false);
        assert!(evaluate(&f, NOW).checks.iter().all(|c| c.id != "ports"));
    }

    #[test]
    fn a_narrow_pcie_link_is_a_problem() {
        let mut f = desktop();
        f.gpus[1].link_width = Some(4);
        let c = find(&evaluate(&f, NOW), "pcie:0").clone();
        assert_eq!((c.status, c.title.as_str()), (CheckStatus::Problem, "RTX 3060 runs at PCIe x4 instead of x16"));
        f.gpus[1].link_width = None;
        assert_eq!(find(&evaluate(&f, NOW), "pcie:0").status, CheckStatus::Unknown);
    }

    #[test]
    fn an_old_driver_is_a_tip() {
        let mut f = desktop();
        f.gpus[1].driver_date_ms = Some(NOW - 450.0 * DAY_MS);
        let c = find(&evaluate(&f, NOW), "driver:0").clone();
        assert_eq!((c.status, c.title.as_str()), (CheckStatus::Tip, "RTX 3060 driver is 14 months old"));
        assert!(c.fix.unwrap().contains("NVIDIA app"));
        // The built-in GPU's driver isn't checked when there's a graphics card.
        assert!(evaluate(&f, NOW).checks.iter().all(|c| c.id != "driver:1"));
    }

    #[test]
    fn ram_below_its_rated_speed_is_a_problem() {
        let mut f = desktop();
        for m in &mut f.memory {
            m.configured_mts = Some(4800);
        }
        let c = find(&evaluate(&f, NOW), "ram-speed").clone();
        assert_eq!(
            (c.status, c.title.as_str()),
            (CheckStatus::Problem, "RAM runs at 4800 MT/s, below its rated 6000 MT/s")
        );
        assert!(c.detail.contains("DDR5 (CMK32GX5M2B6000C36)"), "{}", c.detail);

        // A plain part number: the speed alone says it's probably at the standard speed.
        for m in &mut f.memory {
            m.part_number = Some("M425R1GB4BB0-CQKOD".into());
        }
        assert_eq!(find(&evaluate(&f, NOW), "ram-speed").status, CheckStatus::Tip);
        // The module's own maximum counts as its rating (the test PC reports 6000 there).
        for m in &mut f.memory {
            m.max_mts = Some(6000);
        }
        assert_eq!(find(&evaluate(&f, NOW), "ram-speed").status, CheckStatus::Problem);
    }

    #[test]
    fn single_channel_ram_is_a_problem() {
        let mut f = desktop();
        f.memory.truncate(1);
        assert_eq!(find(&evaluate(&f, NOW), "ram-channels").title, "One RAM module: single-channel");
        f.memory = vec![ddr5("ChannelA-DIMM1", "x", 4800, 4800), ddr5("ChannelA-DIMM2", "x", 4800, 4800)];
        assert_eq!(find(&evaluate(&f, NOW), "ram-channels").title, "All 2 RAM modules are on one channel");
        // Intel DDR5: both on "ChannelA", but of different controllers.
        f.memory = vec![
            ddr5("Controller0-ChannelA-DIMM1", "x", 4800, 4800),
            ddr5("Controller1-ChannelA-DIMM1", "x", 4800, 4800),
        ];
        assert_eq!(find(&evaluate(&f, NOW), "ram-channels").status, CheckStatus::Ok);
        // No channel in the locators: assume the board's usual pairing.
        f.memory = vec![ddr5("DIMM 0", "x", 4800, 4800), ddr5("DIMM 1", "x", 4800, 4800)];
        assert_eq!(find(&evaluate(&f, NOW), "ram-channels").title, "2 RAM modules");
    }

    #[test]
    fn part_numbers() {
        for (part, mts) in [
            ("CMK32GX5M2B6000C36", Some(6000)),
            ("CMK16GX4M2B3200C16", Some(3200)),
            ("CMH32GX5M2B6000Z30K", Some(6000)),
            ("F5-6000J3038F16GX2-TZ5RK", Some(6000)),
            ("F4-3600C16-8GVKC", Some(3600)),
            ("FF3D516G6000HC38A01", Some(6000)),
            ("AX5U6000C3016G-DCLARBK", Some(6000)),
            ("KF560C36BBEK2-32", Some(6000)),
            ("KF552C40BBK2-32", Some(5200)),
            ("HX432C16PB3/16", Some(3200)),
            ("KF3200C16D4/8GX", Some(3200)),
            ("BL8G32C16U4B.M8FE1", Some(3200)),
            ("CT16G48C40U5.M8A1", Some(4800)),
            ("CP2K16G60C48U5", Some(6000)),
            ("M425R1GB4BB0-CQKOD", None),
            ("KD5AGU880-60A300K", None),
            ("HMCG78AGBUA081N", None),
            ("", None),
        ] {
            assert_eq!(rated_mts_from_part(part), mts, "{part}");
        }
    }

    #[test]
    fn channel_keys() {
        assert_eq!(channel_key(Some("DDR5-A1"), Some("BANK 0")).as_deref(), Some("-A"));
        assert_eq!(channel_key(Some("DIMM_B2"), None).as_deref(), Some("-B"));
        assert_eq!(channel_key(Some("DIMM 1"), Some("P0 CHANNEL B")).as_deref(), Some("-B"));
        assert_eq!(channel_key(Some("Controller1-ChannelA-DIMM0"), Some("BANK 0")).as_deref(), Some("1A"));
        assert_eq!(channel_key(Some("ChannelB-DIMM1"), Some("BANK 2")).as_deref(), Some("-B"));
        assert_eq!(channel_key(Some("DIMM 0"), Some("BANK 0")), None);
        assert_eq!(channel_key(Some("CACHE A"), None), None);
    }

    #[test]
    fn integrated_or_card() {
        let g = |vendor, name: &str| GpuFacts { vendor_id: Some(vendor), name: name.into(), ..Default::default() };
        assert!(is_discrete(&g(NVIDIA, "NVIDIA GeForce RTX 4060 Laptop GPU")));
        assert!(is_discrete(&g(AMD, "AMD Radeon RX 7800 XT")));
        assert!(!is_discrete(&g(AMD, "AMD Radeon(TM) 780M Graphics")));
        assert!(!is_discrete(&g(AMD, "AMD Radeon(TM) Graphics")));
        assert!(is_discrete(&g(INTEL, "Intel(R) Arc(TM) A770 Graphics")));
        assert!(is_discrete(&g(INTEL, "Intel(R) Arc(TM) B580 Graphics")));
        assert!(!is_discrete(&g(INTEL, "Intel(R) Arc(TM) Graphics")));
        assert!(!is_discrete(&g(INTEL, "Intel(R) Arc(TM) 140V GPU (16GB)")));
        assert!(!is_discrete(&g(INTEL, "Intel(R) UHD Graphics 730")));
        assert!(!is_discrete(&GpuFacts { name: "Parsec Virtual Display Adapter".into(), ..Default::default() }));
    }

    #[test]
    fn driver_labels() {
        assert_eq!(driver_label(Some(NVIDIA), "32.0.15.8088"), "580.88");
        assert_eq!(driver_label(Some(NVIDIA), "32.0.15.9186"), "591.86");
        assert_eq!(driver_label(Some(NVIDIA), "31.0.15.3623"), "536.23");
        assert_eq!(driver_label(Some(INTEL), "32.0.101.6129"), "32.0.101.6129");
    }

    #[test]
    fn windows_settings() {
        let mut f = desktop();
        f.game_mode = Some(false);
        f.background_recording = Some(true);
        f.pointer_precision = Some(true);
        f.hags = Some(false);
        f.windowed_optimizations = Some(false);
        let r = evaluate(&f, NOW);
        for id in ["game-mode", "recording", "mouse", "hags", "windowed"] {
            assert_eq!(find(&r, id).status, CheckStatus::Tip, "{id}");
        }
        assert_eq!(r.tips, 5);
        // Recording can't happen with captures turned off.
        f.captures = Some(false);
        assert_eq!(find(&evaluate(&f, NOW), "recording").status, CheckStatus::Ok);
    }

    #[test]
    fn power() {
        let mut f = desktop();
        f.power.plan_guid = Some(POWER_SAVER.into());
        assert_eq!(find(&evaluate(&f, NOW), "power").title, "The Power saver plan is on");
        f.power.plan_guid = Some("381b4222-f694-41f0-9685-ff5bb260df2e".into());
        f.power.overlay_guid = Some(OVERLAY_EFFICIENCY.into());
        assert_eq!(find(&evaluate(&f, NOW), "power").status, CheckStatus::Problem);
        f.power.on_battery = true;
        assert_eq!(find(&evaluate(&f, NOW), "power").title, "Running on battery");
    }

    #[test]
    fn system_drive_space() {
        let mut f = desktop();
        f.system_drive = Some(('C', 500 * GB as u64, 6 * GB as u64));
        assert_eq!(find(&evaluate(&f, NOW), "space").title, "C: is nearly full (6 GB free)");
        f.system_drive = Some(('C', 500 * GB as u64, 30 * GB as u64));
        assert_eq!(find(&evaluate(&f, NOW), "space").title, "C: is 94% full (30 GB free)");
    }

    #[test]
    fn adapter_paths_and_settings_strings() {
        assert_eq!(
            instance_from_adapter_path(r"\\?\PCI#VEN_10DE&DEV_2504&SUBSYS_397D1462&REV_A1#4&8bd6e8d&0&0008#{5b45201d-f2f2-4f3b-85bb-30ff1f953599}").as_deref(),
            Some(r"PCI\VEN_10DE&DEV_2504&SUBSYS_397D1462&REV_A1\4&8bd6e8d&0&0008")
        );
        assert_eq!(vendor_from_instance(r"PCI\VEN_10DE&DEV_2504"), Some(NVIDIA));
        assert_eq!(vendor_from_instance(r"ROOT\DISPLAY\0000"), None);
        assert_eq!(
            semicolon_flag("VRROptimizeEnable=0;SwapEffectUpgradeEnable=1;", "SwapEffectUpgradeEnable"),
            Some(true)
        );
        assert_eq!(semicolon_flag("VRROptimizeEnable=0;", "SwapEffectUpgradeEnable"), None);
    }

    /// Builds an RSMB blob with the given structures (formatted bytes and strings).
    fn rsmb(structures: &[(Vec<u8>, &[&str])]) -> Vec<u8> {
        let mut table = Vec::new();
        for (formatted, strings) in structures {
            table.extend_from_slice(formatted);
            if strings.is_empty() {
                table.extend_from_slice(&[0, 0]);
            } else {
                for s in *strings {
                    table.extend_from_slice(s.as_bytes());
                    table.push(0);
                }
                table.push(0);
            }
        }
        let mut raw = vec![0, 3, 6, 0];
        raw.extend_from_slice(&(table.len() as u32).to_le_bytes());
        raw.extend_from_slice(&table);
        raw
    }

    fn type17(size: u16, kind: u8, speed: u16, configured: u16) -> Vec<u8> {
        let mut s = vec![0u8; 0x5C];
        s[0] = 17;
        s[1] = 0x5C;
        s[0x0C..0x0E].copy_from_slice(&size.to_le_bytes());
        if size == 0x7FFF {
            s[0x1C..0x20].copy_from_slice(&32768u32.to_le_bytes());
        }
        s[0x10] = 1; // device locator: string 1
        s[0x11] = 2; // bank locator: string 2
        s[0x12] = kind;
        s[0x15..0x17].copy_from_slice(&speed.to_le_bytes());
        s[0x1A] = 3; // part number: string 3
        s[0x20..0x22].copy_from_slice(&configured.to_le_bytes());
        s
    }

    #[test]
    fn reads_smbios_memory_devices() {
        let mut bios = vec![0u8; 0x18];
        bios[0] = 0;
        bios[1] = 0x18;
        let empty = type17(0, 0x22, 0, 0);
        let raw = rsmb(&[
            (bios, &["American Megatrends"]),
            (type17(16384, 0x22, 6000, 6000), &["DDR5-A1", "BANK 0", "KD5AGU880-60A300K  "]),
            (empty, &["DDR5-A2", "BANK 0", "Unknown"]),
            (type17(0x7FFF, 0x1A, 3200, 0xFFFF), &["DIMM_B1", "BANK 1", "F4-3200C16-32GVK"]),
            (vec![127, 4, 0, 0], &[]),
        ]);
        let m = smbios_memory(&raw);
        assert_eq!(m.len(), 2, "{m:#?}");
        assert_eq!(
            m[0],
            MemoryModule {
                size_mb: 16384,
                kind: Some("DDR5".into()),
                max_mts: Some(6000),
                configured_mts: Some(6000),
                part_number: Some("KD5AGU880-60A300K".into()),
                device_locator: Some("DDR5-A1".into()),
                bank_locator: Some("BANK 0".into()),
            }
        );
        // Extended size; the extended configured speed is zero, so it reads as unknown.
        assert_eq!(
            (m[1].size_mb, m[1].kind.as_deref(), m[1].max_mts, m[1].configured_mts),
            (32768, Some("DDR4"), Some(3200), None)
        );
    }
}
