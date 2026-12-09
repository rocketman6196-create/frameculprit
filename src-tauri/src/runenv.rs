//! What a session ran on (processor, graphics card and driver, Windows build, game version), so a
//! comparison can say what changed in between. Read once when the run starts; nothing touches the game process.

use frameculprit_core::session::RunEnv;

use crate::win::{devices, gamefile, registry};

pub fn collect(game_pid: u32, gpu_name: Option<&str>) -> RunEnv {
    let gpus = devices::gpus();
    // The card the sensors report on; otherwise the first one listed.
    let gpu = gpu_name
        .and_then(|n| {
            let n = n.to_ascii_lowercase();
            gpus.iter().find(|g| {
                let g = g.name.to_ascii_lowercase();
                g.contains(&n) || n.contains(&g)
            })
        })
        .or(gpus.first());
    RunEnv {
        cpu: registry::cpu_name(),
        gpu: gpu.map(|g| g.name.clone()).or_else(|| gpu_name.map(str::to_owned)),
        gpu_driver: gpu.and_then(|g| g.driver_version.clone()),
        windows: Some(crate::diag::windows_text()).filter(|w| w != "unknown"),
        game_version: gamefile::game_version(game_pid),
    }
}
