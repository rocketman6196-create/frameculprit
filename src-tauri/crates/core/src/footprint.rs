//! FrameCulprit's own resource usage: the app plus every process it started (WebView2, sidecars).

use std::collections::HashSet;

/// The process fields needed here and by the RAM split.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ProcessInfo {
    pub pid: u32,
    pub parent_pid: u32,
    pub name: String,
    pub session_id: u32,
    /// FILETIME-style creation time in 100 ns units.
    pub create_time: i64,
    /// User + kernel CPU time in 100 ns units.
    pub cpu_time: i64,
    pub private_working_set: u64,
    /// Bytes read and written through the I/O manager since the process started (files, devices and some
    /// sockets; cached reads count too).
    pub io_bytes: u64,
}

/// `root` and all its descendants. A child must have been created after its parent; this guards against
/// Windows reusing a dead parent's PID for an unrelated process.
pub fn descendants(root: u32, processes: &[ProcessInfo]) -> Vec<&ProcessInfo> {
    let Some(root_proc) = processes.iter().find(|p| p.pid == root) else {
        return Vec::new();
    };

    let mut tree = vec![root_proc];
    let mut seen: HashSet<u32> = HashSet::from([root]);
    let mut i = 0;
    while i < tree.len() {
        let parent = tree[i];
        for p in processes {
            if p.parent_pid == parent.pid && p.create_time >= parent.create_time && seen.insert(p.pid) {
                tree.push(p);
            }
        }
        i += 1;
    }
    tree
}

/// CPU share of the whole machine: CPU time used over wall time times logical processors.
pub fn cpu_pct(cpu_time_delta: i64, wall_delta: i64, logical_cpus: usize) -> f32 {
    if wall_delta <= 0 || logical_cpus == 0 || cpu_time_delta < 0 {
        return 0.0;
    }
    let pct = cpu_time_delta as f64 / (wall_delta as f64 * logical_cpus as f64) * 100.0;
    pct.clamp(0.0, 100.0) as f32
}

/// Tracks CPU time of the process tree between samples. Keyed by (pid, create time) so a process that exits
/// between samples doesn't produce a negative delta.
#[derive(Debug, Default)]
pub struct FootprintTracker {
    prev: Vec<(u32, i64, i64)>,
}

impl FootprintTracker {
    /// Returns (cpu time delta, private bytes, process count) for the tree rooted at `root`.
    pub fn update(&mut self, root: u32, processes: &[ProcessInfo]) -> (i64, u64, u32) {
        let tree = descendants(root, processes);
        let mut delta = 0i64;
        let mut bytes = 0u64;
        let mut next = Vec::with_capacity(tree.len());
        for p in &tree {
            bytes += p.private_working_set;
            if let Some(&(_, _, prev_cpu)) =
                self.prev.iter().find(|(pid, created, _)| *pid == p.pid && *created == p.create_time)
            {
                delta += (p.cpu_time - prev_cpu).max(0);
            }
            next.push((p.pid, p.create_time, p.cpu_time));
        }
        self.prev = next;
        (delta, bytes, tree.len() as u32)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn proc(pid: u32, parent: u32, created: i64) -> ProcessInfo {
        ProcessInfo {
            pid,
            parent_pid: parent,
            name: format!("p{pid}"),
            session_id: 1,
            create_time: created,
            cpu_time: 0,
            private_working_set: 10,
            io_bytes: 0,
        }
    }

    #[test]
    fn finds_children_and_grandchildren() {
        let ps = vec![proc(1, 0, 0), proc(10, 1, 5), proc(11, 10, 6), proc(20, 2, 5)];
        let mut pids: Vec<u32> = descendants(1, &ps).iter().map(|p| p.pid).collect();
        pids.sort();
        assert_eq!(pids, vec![1, 10, 11]);
    }

    #[test]
    fn ignores_reused_parent_pid() {
        // Process 30 claims parent 1 but was created before 1, so 1 can't be its parent.
        let ps = vec![proc(1, 0, 100), proc(30, 1, 50)];
        assert_eq!(descendants(1, &ps).len(), 1);
    }

    #[test]
    fn missing_root_is_empty() {
        assert!(descendants(99, &[proc(1, 0, 0)]).is_empty());
    }

    #[test]
    fn cpu_pct_is_share_of_all_cores() {
        // 1 s of CPU over 1 s of wall time on 20 threads = 5 %.
        assert_eq!(cpu_pct(10_000_000, 10_000_000, 20), 5.0);
        assert_eq!(cpu_pct(10, 0, 20), 0.0);
    }

    #[test]
    fn tracker_counts_only_surviving_processes() {
        let mut t = FootprintTracker::default();
        let mut ps = vec![proc(1, 0, 0), proc(2, 1, 1)];
        ps[0].cpu_time = 100;
        ps[1].cpu_time = 50;
        assert_eq!(t.update(1, &ps), (0, 20, 2));

        // Child 2 exits and a new child 3 appears.
        let mut ps = vec![proc(1, 0, 0), proc(3, 1, 2)];
        ps[0].cpu_time = 180;
        ps[1].cpu_time = 40;
        let (delta, bytes, count) = t.update(1, &ps);
        assert_eq!(delta, 80);
        assert_eq!(bytes, 20);
        assert_eq!(count, 2);
    }
}
