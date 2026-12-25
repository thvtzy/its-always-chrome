//! Turns a pile of processes into the apps a person would recognise.

use std::collections::HashMap;

/// One running process, as sampled.
#[derive(Clone, Debug, Default)]
pub struct Proc {
    pub pid: u32,
    pub name: String,
    pub exe: String,
    pub args: Vec<String>,
    /// Percent of one core: 100 means one core fully used.
    pub cpu: f32,
    pub mem: u64,
    pub io_per_sec: u64,
}

/// All processes of one app added together.
#[derive(Clone, Debug, Default, serde::Serialize)]
pub struct App {
    pub name: String,
    pub processes: usize,
    /// Percent of the whole computer, 0 to 100.
    pub cpu_percent: f32,
    /// Percent of one core used by the busiest single process.
    pub busiest_process_core_percent: f32,
    pub memory_bytes: u64,
    pub disk_bytes_per_sec: u64,
    #[serde(skip)]
    pub pids: Vec<u32>,
}

/// Program file name (lower case) -> name people know.
const KNOWN: &[(&str, &str)] = &[
    ("chrome", "Chrome"),
    ("google-chrome", "Chrome"),
    ("chrome_crashpad_handler", "Chrome"),
    ("chromium", "Chromium"),
    ("chromium-browser", "Chromium"),
    ("firefox", "Firefox"),
    ("firefox-bin", "Firefox"),
    ("msedge", "Edge"),
    ("brave", "Brave"),
    ("vivaldi-bin", "Vivaldi"),
    ("opera", "Opera"),
    ("code", "VS Code"),
    ("code-insiders", "VS Code"),
    ("codium", "VSCodium"),
    ("cursor", "Cursor"),
    ("slack", "Slack"),
    ("discord", "Discord"),
    ("teams", "Teams"),
    ("ms-teams", "Teams"),
    ("spotify", "Spotify"),
    ("zoom", "Zoom"),
    ("zoom.real", "Zoom"),
    ("telegram-desktop", "Telegram"),
    ("steam", "Steam"),
    ("steamwebhelper", "Steam"),
    ("dockerd", "Docker"),
    ("containerd", "Docker"),
    ("com.docker.backend", "Docker"),
    ("vmmem", "WSL or a virtual machine"),
    ("vmmemwsl", "WSL"),
    ("gnome-shell", "GNOME Shell"),
    ("plasmashell", "KDE Plasma"),
    ("kwin_wayland", "KDE Plasma"),
    ("kwin_x11", "KDE Plasma"),
    ("msmpeng", "Windows Defender"),
    ("searchindexer", "Windows Search"),
    ("mds", "Spotlight"),
    ("mds_stores", "Spotlight"),
    ("mdworker_shared", "Spotlight"),
    ("baloo_file", "KDE file search"),
    ("baloo_file_extractor", "KDE file search"),
    ("tracker-miner-fs-3", "GNOME file search"),
    ("localsearch-3", "GNOME file search"),
    ("kernel_task", "macOS itself"),
    ("windowserver", "macOS graphics"),
];

fn file_name(path: &str) -> &str {
    path.rsplit(['/', '\\']).next().unwrap_or(path)
}

fn known(program: &str) -> Option<&'static str> {
    KNOWN.iter().find(|(k, _)| *k == program).map(|(_, v)| *v)
}

/// Process names are chosen by programs, so never let them control the terminal.
fn printable(s: &str) -> String {
    s.chars().filter(|c| !c.is_control()).take(40).collect::<String>().trim().to_string()
}

pub fn app_name(p: &Proc) -> String {
    // Linux appends this when a program was updated while running.
    let exe = p.exe.strip_suffix(" (deleted)").unwrap_or(&p.exe);
    // macOS: "/Applications/Google Chrome.app/.../Google Chrome Helper.app/..." -> outermost bundle.
    if let Some(end) = exe.find(".app/") {
        let bundle = printable(file_name(&exe[..end]));
        return match bundle.as_str() {
            "Google Chrome" => "Chrome".into(),
            "Visual Studio Code" => "VS Code".into(),
            "Microsoft Edge" => "Edge".into(),
            "Brave Browser" => "Brave".into(),
            "Microsoft Teams" => "Teams".into(),
            "zoom.us" => "Zoom".into(),
            _ => bundle,
        };
    }
    // Claude Code's program file is named after its version, such as "2.1.354".
    if exe.contains("/claude/versions/") {
        return "Claude Code".into();
    }
    let source = if exe.is_empty() { p.name.as_str() } else { file_name(exe) };
    let lower = source.to_lowercase();
    let program = lower.strip_suffix(".exe").unwrap_or(&lower);
    if let Some(name) = known(program).or_else(|| known(&p.name.to_lowercase())) {
        return name.into();
    }
    // "python3" says little; the script it runs says a lot.
    let interpreter = ["python", "node", "ruby", "perl", "java", "php", "bun", "deno"]
        .into_iter()
        .find(|i| program.strip_prefix(i).is_some_and(|rest| rest.chars().all(|c| c.is_ascii_digit() || c == '.' || c == '-')));
    if let Some(i) = interpreter {
        let script = p.args.iter().skip(1).find(|a| !a.starts_with('-'));
        // After -c, -e or -m the next argument is code or a module, not a file.
        let inline = p.args.get(1).is_some_and(|a| matches!(a.as_str(), "-c" | "-e" | "-m" | "-p"));
        return match script {
            Some(s) if !inline && i != "java" => format!("{i} ({})", printable(file_name(s))),
            _ => i.into(),
        };
    }
    let shown = printable(source.strip_suffix(".exe").unwrap_or(source));
    if shown.is_empty() { "unknown".into() } else { shown }
}

pub fn group(procs: &[Proc], cores: usize) -> Vec<App> {
    let mut apps: HashMap<String, App> = HashMap::new();
    for p in procs {
        let name = app_name(p);
        let app = apps.entry(name.clone()).or_insert_with(|| App { name, ..App::default() });
        app.processes += 1;
        app.cpu_percent += p.cpu / cores.max(1) as f32;
        app.busiest_process_core_percent = app.busiest_process_core_percent.max(p.cpu);
        app.memory_bytes += p.mem;
        app.disk_bytes_per_sec += p.io_per_sec;
        app.pids.push(p.pid);
    }
    let mut apps: Vec<App> = apps.into_values().collect();
    for a in &mut apps {
        // Processes are sampled a moment apart, so a full load can add up to slightly over 100.
        a.cpu_percent = a.cpu_percent.min(100.0);
    }
    apps.sort_by(|a, b| b.memory_bytes.cmp(&a.memory_bytes).then(a.name.cmp(&b.name)));
    apps
}

#[cfg(test)]
mod tests {
    use super::*;

    fn name(exe: &str, comm: &str, args: &[&str]) -> String {
        app_name(&Proc { exe: exe.into(), name: comm.into(), args: args.iter().map(|s| s.to_string()).collect(), ..Proc::default() })
    }

    #[test]
    fn recognises_chrome_everywhere() {
        assert_eq!(name("/opt/google/chrome/chrome", "chrome", &[]), "Chrome");
        assert_eq!(name("/opt/google/chrome/chrome (deleted)", "chrome", &[]), "Chrome");
        assert_eq!(name(r"C:\Program Files\Google\Chrome\Application\chrome.exe", "chrome.exe", &[]), "Chrome");
        assert_eq!(name("/Applications/Google Chrome.app/Contents/Frameworks/X/Google Chrome Helper.app/Contents/MacOS/Google Chrome Helper", "Google Chrome Helper", &[]), "Chrome");
    }

    #[test]
    fn other_browsers_are_not_chrome() {
        assert_eq!(name("/opt/brave.com/brave/brave", "brave", &[]), "Brave");
        assert_eq!(name("/usr/lib/chromium/chromium", "chromium", &[]), "Chromium");
        assert_eq!(name("/usr/lib64/firefox/firefox", "Isolated Web Co", &[]), "Firefox");
    }

    #[test]
    fn interpreters_show_the_script_but_never_inline_code() {
        assert_eq!(name("/usr/bin/python3.15", "python3", &["python3", "-u", "/home/me/train.py"]), "python (train.py)");
        assert_eq!(name("/usr/bin/python3.15", "python3", &["python3", "-c", "secret = 1"]), "python");
        assert_eq!(name("/usr/bin/node", "node", &["node"]), "node");
        assert_eq!(name("/usr/bin/node-22", "node", &["node", "/srv/app/server.js"]), "node (server.js)");
        assert_eq!(name("/home/me/.local/share/claude/versions/2.1.354", "claude", &[]), "Claude Code");
    }

    #[test]
    fn control_characters_never_reach_the_terminal() {
        assert_eq!(name("", "evil\u{1b}[2Jname", &[]), "evil[2Jname");
        assert_eq!(name("", "\u{1b}", &[]), "unknown");
    }

    #[test]
    fn grouping_adds_up() {
        let p = |cpu, mem| Proc { exe: "/opt/google/chrome/chrome".into(), cpu, mem, ..Proc::default() };
        let apps = group(&[p(100.0, 10), p(300.0, 20)], 8);
        assert_eq!(apps.len(), 1);
        assert_eq!((apps[0].processes, apps[0].memory_bytes), (2, 30));
        assert_eq!((apps[0].cpu_percent, apps[0].busiest_process_core_percent), (50.0, 300.0));
        assert_eq!(group(&[p(870.0, 1)], 8)[0].cpu_percent, 100.0);
    }
}
