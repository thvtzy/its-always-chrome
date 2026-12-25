//! Reads the state of the computer. Never changes anything.

use crate::apps::{self, Proc};
use crate::diagnose::{Disk, Pressure, Snapshot};
use std::{fs, thread, time::Duration};
use sysinfo::{Disks, ProcessRefreshKind, ProcessesToUpdate, System, UpdateKind};

fn number(path: &str) -> Option<f64> {
    fs::read_to_string(path).ok()?.trim().parse().ok()
}

/// Reads "avg10" from the "some" or "full" line of a /proc/pressure file.
fn parse_pressure(text: &str, line: &str) -> Option<f32> {
    let row = text.lines().find(|l| l.starts_with(line))?;
    row.split_whitespace().find_map(|w| w.strip_prefix("avg10="))?.parse().ok()
}

fn pressure() -> Option<Pressure> {
    let read = |what: &str, line| parse_pressure(&fs::read_to_string(format!("/proc/pressure/{what}")).ok()?, line);
    Some(Pressure { memory: read("memory", "some")?, disk: read("io", "full")? })
}

/// Total time the CPU has slowed itself down because of heat, in milliseconds.
/// The event counter next to it is useless here: laptops log harmless blips all day.
fn heat_ms() -> f64 {
    number("/sys/devices/system/cpu/cpu0/thermal_throttle/package_throttle_total_time_ms").unwrap_or(0.0)
}

fn speed_limit() -> Option<f32> {
    let dir = "/sys/devices/system/cpu/cpu0/cpufreq";
    let (now, max) = (number(&format!("{dir}/scaling_max_freq"))?, number(&format!("{dir}/cpuinfo_max_freq"))?);
    (max > 0.0).then_some((now / max * 100.0) as f32)
}

fn parse_pss(text: &str) -> Option<u64> {
    let kb: u64 = text.lines().find_map(|l| l.strip_prefix("Pss:"))?.split_whitespace().next()?.parse().ok()?;
    Some(kb * 1024)
}

/// Memory with shared parts split fairly between processes. Without it, an app
/// with 40 processes would have its shared memory counted 40 times.
fn fair_memory(pid: u32) -> Option<u64> {
    parse_pss(&fs::read_to_string(format!("/proc/{pid}/smaps_rollup")).ok()?)
}

pub fn snapshot(wait: Duration) -> Result<Snapshot, sysinfo::Error> {
    let what = ProcessRefreshKind::nothing()
        .with_cpu()
        .with_memory()
        .with_disk_usage()
        .with_exe(UpdateKind::OnlyIfNotSet)
        .with_cmd(UpdateKind::OnlyIfNotSet)
        .without_tasks();
    let mut sys = System::new()?;
    sys.refresh_cpu_usage();
    sys.refresh_processes_specifics(ProcessesToUpdate::All, true, what);
    let heat = heat_ms();
    // CPU use is a difference between two moments, so we have to wait.
    thread::sleep(wait);
    sys.refresh_cpu_usage();
    sys.refresh_memory();
    sys.refresh_processes_specifics(ProcessesToUpdate::All, true, what);

    let me = std::process::id();
    let seconds = wait.as_secs_f64().max(0.1);
    let mut procs: Vec<Proc> = sys
        .processes()
        .values()
        .filter(|p| p.pid().as_u32() != me)
        .map(|p| {
            let disk = p.disk_usage();
            Proc {
                pid: p.pid().as_u32(),
                name: p.name().to_string_lossy().into_owned(),
                exe: p.exe().map(|e| e.to_string_lossy().into_owned()).unwrap_or_default(),
                args: p.cmd().iter().take(8).map(|a| a.to_string_lossy().into_owned()).collect(),
                cpu: p.cpu_usage(),
                mem: p.memory(),
                io_per_sec: ((disk.read_bytes + disk.written_bytes) as f64 / seconds) as u64,
            }
        })
        .collect();

    let cores = sys.cpus().len().max(1);
    // Fair memory is slower to read, so only do it for apps that could matter.
    let big: Vec<u32> = apps::group(&procs, cores).into_iter().take(12).flat_map(|a| a.pids).collect();
    for p in procs.iter_mut().filter(|p| big.contains(&p.pid)) {
        if let Some(m) = fair_memory(p.pid) {
            p.mem = m;
        }
    }

    // A computer whose disks cannot be listed can still have its CPU and memory checked.
    let disks = Disks::new_with_refreshed_list().ok();

    Ok(Snapshot {
        cores,
        cpu_percent: sys.global_cpu_usage(),
        memory_total: sys.total_memory(),
        memory_available: sys.available_memory(),
        swap_used: sys.used_swap(),
        pressure: pressure(),
        disks: disks
            .iter()
            .flat_map(|d| d.iter())
            .filter(|d| !d.is_read_only() && !d.is_removable())
            .map(|d| Disk { mount: d.mount_point().to_string_lossy().into_owned(), total: d.total_space(), available: d.available_space() })
            .collect(),
        cpu_speed_limit_percent: speed_limit(),
        slowed_by_heat_percent: ((heat_ms() - heat) / (seconds * 10.0)).clamp(0.0, 100.0) as f32,
        apps: apps::group(&procs, cores),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_linux_files() {
        let text = "some avg10=12.50 avg60=1.00 avg300=0.00 total=5\nfull avg10=3.25 avg60=0.00 avg300=0.00 total=1\n";
        assert_eq!(parse_pressure(text, "some"), Some(12.5));
        assert_eq!(parse_pressure(text, "full"), Some(3.25));
        assert_eq!(parse_pressure("", "some"), None);
        assert_eq!(parse_pss("Rss:  900 kB\nPss:   300 kB\nPss_Dirty: 1 kB\n"), Some(300 * 1024));
    }

    #[test]
    fn a_real_snapshot_makes_sense() {
        let s = snapshot(Duration::from_millis(300)).unwrap();
        assert!(s.cores >= 1 && s.memory_total > 0 && !s.apps.is_empty());
        assert!((0.0..=100.5).contains(&s.cpu_percent), "{}", s.cpu_percent);
    }
}
