//! Decides what is wrong. Pure functions: a snapshot goes in, a report comes out.

use crate::apps::App;
use serde::Serialize;

pub const GB: u64 = 1 << 30;

#[derive(Clone, Debug, Serialize)]
pub struct Disk {
    pub mount: String,
    pub total: u64,
    pub available: u64,
}

/// Share of the last 10 seconds that programs spent stuck waiting (Linux only).
#[derive(Clone, Copy, Debug, Default, Serialize)]
pub struct Pressure {
    pub memory: f32,
    pub disk: f32,
}

#[derive(Clone, Debug, Default, Serialize)]
pub struct Snapshot {
    pub cores: usize,
    pub cpu_percent: f32,
    pub memory_total: u64,
    pub memory_available: u64,
    pub swap_used: u64,
    pub pressure: Option<Pressure>,
    pub disks: Vec<Disk>,
    /// Highest speed the CPU may use now, as a percent of what it can do (Linux only).
    pub cpu_speed_limit_percent: Option<f32>,
    /// Share of the time we looked that the CPU slowed itself down because of heat (Linux on Intel only).
    pub slowed_by_heat_percent: f32,
    pub apps: Vec<App>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Cause {
    Cpu,
    Memory,
    DiskBusy,
    DiskFull,
    Overheating,
    SpeedLimit,
}

#[derive(Clone, Debug, Serialize)]
pub struct Problem {
    pub cause: Cause,
    /// 0 to 100. Higher is more likely to be what you feel.
    pub score: u8,
    pub culprit: Option<String>,
    pub evidence: String,
    pub advice: String,
}

#[derive(Clone, Debug, Serialize)]
pub struct Report {
    pub headline: String,
    pub is_chrome: bool,
    pub problems: Vec<Problem>,
    pub note: Option<String>,
}

pub fn size(bytes: u64) -> String {
    let b = bytes as f64;
    match bytes {
        0..1024 => format!("{bytes} B"),
        1024..1_048_576 => format!("{:.0} KB", b / 1024.0),
        1_048_576..GB => format!("{:.0} MB", b / 1_048_576.0),
        _ => format!("{:.1} GB", b / GB as f64),
    }
}

fn top(apps: &[App], key: impl Fn(&App) -> f64) -> Option<&App> {
    apps.iter().max_by(|a, b| key(a).total_cmp(&key(b)))
}

fn plural(n: usize) -> String {
    if n == 1 { "1 process".into() } else { format!("{n} processes") }
}

fn advice_for(app: &str, otherwise: &str) -> String {
    match app {
        "Chrome" | "Chromium" | "Brave" => {
            format!("Press Shift+Esc in {app} (Mac: Window > Task Manager) to find the tab, then close it.")
        }
        "Firefox" => "Open about:processes in Firefox to find the tab, then close it.".into(),
        "Edge" => "Press Shift+Esc in Edge to find the tab, then close it.".into(),
        "Spotlight" | "Windows Search" | "KDE file search" | "GNOME file search" => {
            format!("{app} is indexing your files. It usually finishes by itself.")
        }
        "Windows Defender" => "A virus scan is running. It usually finishes by itself.".into(),
        "macOS itself" => "macOS often does this to cool the CPU. Check for heat and blocked vents.".into(),
        _ => otherwise.replace("{}", app),
    }
}

fn memory(s: &Snapshot) -> Option<Problem> {
    if s.memory_total == 0 {
        return None;
    }
    let free = s.memory_available as f64 / s.memory_total as f64 * 100.0;
    let stalled = s.pressure.map_or(0.0, |p| p.memory);
    let score = if stalled >= 20.0 || free < 5.0 {
        90
    } else if stalled >= 5.0 || free < 10.0 {
        70
    } else {
        return None;
    };
    let app = top(&s.apps, |a| a.memory_bytes as f64)?;
    let mut evidence = format!(
        "Memory is nearly full: {} of {} left. {} uses {} in {}.",
        size(s.memory_available), size(s.memory_total), app.name, size(app.memory_bytes), plural(app.processes)
    );
    if stalled >= 5.0 {
        evidence = format!("Programs spent {stalled:.0}% of the last 10 seconds waiting for memory. {} uses {} in {}.", app.name, size(app.memory_bytes), plural(app.processes));
    }
    Some(Problem { cause: Cause::Memory, score, culprit: Some(app.name.clone()), evidence, advice: advice_for(&app.name, "Close or restart {}.") })
}

fn cpu(s: &Snapshot) -> Option<Problem> {
    let score = match s.cpu_percent {
        x if x >= 90.0 => 80,
        x if x >= 70.0 => 60,
        _ => return None,
    };
    let app = top(&s.apps, |a| a.cpu_percent as f64)?;
    // Only blame one app when it really is a big part of the load.
    if app.cpu_percent < s.cpu_percent * 0.3 {
        return Some(Problem {
            cause: Cause::Cpu,
            score,
            culprit: None,
            evidence: format!("The CPU is {:.0}% busy, but no single app is to blame. The biggest is {} at {:.0}%.", s.cpu_percent, app.name, app.cpu_percent),
            advice: "Close a few things you are not using.".into(),
        });
    }
    Some(Problem {
        cause: Cause::Cpu,
        score,
        culprit: Some(app.name.clone()),
        evidence: format!("The CPU is {:.0}% busy. {} alone uses {:.0}% in {}.", s.cpu_percent, app.name, app.cpu_percent, plural(app.processes)),
        advice: advice_for(&app.name, "Wait for {} to finish, or restart it if it is stuck."),
    })
}

fn disk_busy(s: &Snapshot) -> Option<Problem> {
    let stalled = s.pressure?.disk;
    let score = match stalled {
        x if x >= 40.0 => 85,
        x if x >= 15.0 => 65,
        _ => return None,
    };
    let app = top(&s.apps, |a| a.disk_bytes_per_sec as f64).filter(|a| a.disk_bytes_per_sec >= 1 << 20);
    let mut evidence = format!("Everything was stuck waiting for the disk {stalled:.0}% of the last 10 seconds.");
    if let Some(a) = app {
        evidence += &format!(" {} is moving {} per second.", a.name, size(a.disk_bytes_per_sec));
    }
    Some(Problem {
        cause: Cause::DiskBusy,
        score,
        culprit: app.map(|a| a.name.clone()),
        evidence,
        advice: app.map_or_else(|| "Wait for copies, updates or backups to finish.".into(), |a| advice_for(&a.name, "Let {} finish, or pause it.")),
    })
}

fn disk_full(s: &Snapshot) -> Option<Problem> {
    let share = |d: &Disk| d.available as f64 / d.total.max(1) as f64;
    let d = s.disks.iter().filter(|d| d.total >= 8 * GB).min_by(|a, b| share(a).total_cmp(&share(b)))?;
    let score = if d.available < GB {
        95
    } else if share(d) < 0.03 && d.available < 5 * GB {
        60
    } else {
        return None;
    };
    Some(Problem {
        cause: Cause::DiskFull,
        score,
        culprit: None,
        evidence: format!("{} has only {} left of {}.", d.mount, size(d.available), size(d.total)),
        advice: "Delete or move some big files. Start with Downloads and the trash.".into(),
    })
}

fn cooling(s: &Snapshot) -> Option<Problem> {
    if s.slowed_by_heat_percent >= 25.0 {
        return Some(Problem {
            cause: Cause::Overheating,
            score: 75,
            culprit: None,
            evidence: format!("The CPU got too hot and slowed itself down {:.0}% of the time we looked.", s.slowed_by_heat_percent),
            advice: "Clear the vents and put it on a hard surface.".into(),
        });
    }
    let limit = s.cpu_speed_limit_percent.filter(|l| *l <= 60.0)?;
    Some(Problem {
        cause: Cause::SpeedLimit,
        score: 55,
        culprit: None,
        evidence: format!("The CPU is limited to {limit:.0}% of its top speed."),
        advice: "Plug in the charger and check the power mode.".into(),
    })
}

pub fn diagnose(s: &Snapshot) -> Report {
    let mut problems: Vec<Problem> = [disk_full(s), memory(s), disk_busy(s), cpu(s), cooling(s)].into_iter().flatten().collect();
    problems.sort_by_key(|p| std::cmp::Reverse(p.score));

    let is_chrome = problems.first().is_some_and(|p| p.culprit.as_deref() == Some("Chrome"));
    let headline = match problems.first() {
        None => "It's nothing. Not even Chrome.".into(),
        Some(_) if is_chrome => "It's Chrome.".into(),
        Some(Problem { culprit: Some(app), .. }) => format!("It's not Chrome. It's {app}."),
        Some(p) => match p.cause {
            Cause::DiskFull => "It's not Chrome. Your disk is full.",
            Cause::DiskBusy => "It's not Chrome. Your disk can't keep up.",
            Cause::Overheating => "It's not Chrome. Your computer is too hot.",
            Cause::SpeedLimit => "It's not Chrome. Your CPU is being held back.",
            Cause::Cpu | Cause::Memory => "It's not Chrome. It's everything at once.",
        }
        .into(),
    };

    let note = if problems.is_empty() {
        top(&s.apps, |a| a.busiest_process_core_percent as f64)
            .filter(|a| a.busiest_process_core_percent >= 90.0)
            .map(|a| format!("{} is keeping a CPU core fully busy. That can make {} slow, but not the whole computer.", a.name, a.name))
    } else {
        None
    };
    Report { headline, is_chrome, problems, note }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn app(name: &str, cpu: f32, mem_gb: f64) -> App {
        App { name: name.into(), processes: 3, cpu_percent: cpu, memory_bytes: (mem_gb * GB as f64) as u64, ..App::default() }
    }
    fn healthy() -> Snapshot {
        Snapshot {
            cores: 8,
            cpu_percent: 12.0,
            memory_total: 16 * GB,
            memory_available: 8 * GB,
            disks: vec![Disk { mount: "/".into(), total: 500 * GB, available: 200 * GB }],
            apps: vec![app("Chrome", 5.0, 4.0), app("Slack", 1.0, 1.0)],
            ..Snapshot::default()
        }
    }

    #[test]
    fn a_big_chrome_is_not_blamed_when_nothing_is_wrong() {
        let r = diagnose(&healthy());
        assert_eq!(r.headline, "It's nothing. Not even Chrome.");
        assert!(r.problems.is_empty() && !r.is_chrome);
    }

    #[test]
    fn chrome_eating_memory() {
        let r = diagnose(&Snapshot { memory_available: GB / 2, ..healthy() });
        assert_eq!(r.headline, "It's Chrome.");
        assert_eq!(r.problems[0].cause, Cause::Memory);
        assert!(r.problems[0].evidence.contains("4.0 GB in 3 processes"));
    }

    #[test]
    fn someone_else_eating_cpu() {
        let r = diagnose(&Snapshot { cpu_percent: 95.0, apps: vec![app("Chrome", 5.0, 4.0), app("Slack", 80.0, 1.0)], ..healthy() });
        assert_eq!(r.headline, "It's not Chrome. It's Slack.");
    }

    #[test]
    fn nobody_is_blamed_when_the_load_is_spread_out() {
        let r = diagnose(&Snapshot { cpu_percent: 95.0, apps: vec![app("Chrome", 12.0, 4.0), app("Slack", 11.0, 1.0)], ..healthy() });
        assert_eq!(r.headline, "It's not Chrome. It's everything at once.");
        assert_eq!(r.problems[0].culprit, None);
    }

    #[test]
    fn full_disk_beats_a_busy_cpu_and_both_are_reported() {
        let disks = vec![Disk { mount: "/".into(), total: 500 * GB, available: GB / 10 }];
        let r = diagnose(&Snapshot { cpu_percent: 95.0, disks, ..healthy() });
        assert_eq!(r.headline, "It's not Chrome. Your disk is full.");
        assert_eq!(r.problems.len(), 2);
    }

    #[test]
    fn small_partitions_and_roomy_big_disks_are_fine() {
        let disks = vec![Disk { mount: "/boot".into(), total: GB, available: 0 }, Disk { mount: "/data".into(), total: 4000 * GB, available: 100 * GB }];
        assert!(diagnose(&Snapshot { disks, ..healthy() }).problems.is_empty());
    }

    #[test]
    fn disk_waiting_names_the_app_only_when_it_moves_data() {
        let pressure = Some(Pressure { memory: 0.0, disk: 50.0 });
        assert_eq!(diagnose(&Snapshot { pressure, ..healthy() }).headline, "It's not Chrome. Your disk can't keep up.");
        let mut s = Snapshot { pressure, ..healthy() };
        s.apps[1].disk_bytes_per_sec = 90 << 20;
        assert_eq!(diagnose(&s).headline, "It's not Chrome. It's Slack.");
    }

    #[test]
    fn heat_and_speed_limits() {
        assert!(diagnose(&Snapshot { slowed_by_heat_percent: 3.0, ..healthy() }).problems.is_empty());
        assert_eq!(diagnose(&Snapshot { slowed_by_heat_percent: 60.0, ..healthy() }).headline, "It's not Chrome. Your computer is too hot.");
        assert_eq!(diagnose(&Snapshot { cpu_speed_limit_percent: Some(40.0), ..healthy() }).headline, "It's not Chrome. Your CPU is being held back.");
        assert!(diagnose(&Snapshot { cpu_speed_limit_percent: Some(100.0), ..healthy() }).problems.is_empty());
    }

    #[test]
    fn one_busy_core_is_a_note_not_a_verdict() {
        let mut s = healthy();
        s.apps[1].busiest_process_core_percent = 99.0;
        let r = diagnose(&s);
        assert!(r.problems.is_empty() && r.note.unwrap().starts_with("Slack"));
    }

    #[test]
    fn empty_snapshot_does_not_panic() {
        diagnose(&Snapshot { cpu_percent: 100.0, memory_total: 1, ..Snapshot::default() });
    }
}
