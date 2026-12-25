mod apps;
mod collect;
mod diagnose;

use apps::App;
use diagnose::{Disk, GB, Pressure, Report, Snapshot, diagnose, size};
use std::io::{self, IsTerminal, Write};
use std::{env, process::ExitCode, time::Duration};

const HELP: &str = "\
Tells you in one sentence why your computer is slow.

Usage: its-always-chrome [options]

  --wait         Keep watching, and answer when it gets slow
  --seconds N    How long to look, 1 to 60 (default 2)
  --json         Print everything as JSON
  --demo         Show an example answer without looking at this computer
  -h, --help     Show this help
  -V, --version  Show the version

It only reads. It never closes, changes or sends anything.
";

struct Options {
    wait: bool,
    json: bool,
    demo: bool,
    seconds: u64,
}

fn parse(args: impl Iterator<Item = String>) -> Result<Option<Options>, String> {
    let mut o = Options { wait: false, json: false, demo: false, seconds: 2 };
    let mut args = args.peekable();
    while let Some(a) = args.next() {
        match a.as_str() {
            "--wait" => o.wait = true,
            "--json" => o.json = true,
            "--demo" => o.demo = true,
            "--seconds" => {
                o.seconds = args.next().and_then(|v| v.parse().ok()).filter(|n| (1..=60).contains(n)).ok_or("--seconds needs a number from 1 to 60")?;
            }
            "-h" | "--help" => {
                print!("{HELP}");
                return Ok(None);
            }
            "-V" | "--version" => {
                println!("its-always-chrome {}", env!("CARGO_PKG_VERSION"));
                return Ok(None);
            }
            other => return Err(format!("unknown option {other:?}. Try --help")),
        }
    }
    Ok(Some(o))
}

fn demo() -> Snapshot {
    let app = |name: &str, processes, cpu_percent, gb: f64| App { name: name.into(), processes, cpu_percent, memory_bytes: (gb * GB as f64) as u64, ..App::default() };
    Snapshot {
        cores: 8,
        cpu_percent: 64.0,
        memory_total: 16 * GB,
        memory_available: GB * 6 / 10,
        swap_used: 5 * GB,
        pressure: Some(Pressure { memory: 31.0, disk: 4.0 }),
        disks: vec![Disk { mount: "/".into(), total: 512 * GB, available: 80 * GB }],
        apps: vec![app("Chrome", 47, 38.0, 9.2), app("Slack", 9, 4.0, 1.4), app("VS Code", 14, 9.0, 1.3), app("Docker", 6, 3.0, 0.9), app("Spotify", 5, 1.0, 0.4)],
        ..Snapshot::default()
    }
}

struct Style(bool);
impl Style {
    fn paint(&self, code: &str, text: &str) -> String {
        if self.0 { format!("\x1b[{code}m{text}\x1b[0m") } else { text.into() }
    }
}

fn wrap(text: &str, width: usize) -> Vec<String> {
    let mut lines = vec![String::new()];
    for word in text.split_whitespace() {
        let last = lines.last_mut().unwrap();
        if !last.is_empty() && last.chars().count() + 1 + word.chars().count() > width {
            lines.push(word.into());
        } else {
            if !last.is_empty() {
                last.push(' ');
            }
            last.push_str(word);
        }
    }
    lines
}

fn render(out: &mut impl Write, s: &Snapshot, r: &Report, st: &Style) -> io::Result<()> {
    let color = if r.problems.is_empty() { "1;32" } else { "1;31" };
    writeln!(out, "\n  {}\n", st.paint(color, &r.headline))?;
    let paragraph = |out: &mut dyn Write, text: &str, code: &str| -> io::Result<()> {
        for line in wrap(text, 72) {
            writeln!(out, "  {}", if code.is_empty() { line } else { st.paint(code, &line) })?;
        }
        Ok(())
    };
    match r.problems.split_first() {
        Some((first, rest)) => {
            paragraph(out, &first.evidence, "")?;
            paragraph(out, &first.advice, "36")?;
            for p in rest {
                writeln!(out)?;
                paragraph(out, &format!("Also: {}", p.evidence), "2")?;
            }
        }
        None => {
            paragraph(out, &format!("CPU {:.0}% busy, {} of memory free. If it was slow a moment ago, run this again with --wait.", s.cpu_percent, size(s.memory_available)), "")?;
            if let Some(n) = &r.note {
                paragraph(out, n, "2")?;
            }
        }
    }
    let mut shown: Vec<&App> = s.apps.iter().collect();
    // Rank by the larger of CPU share and memory share, so both kinds of hog show up.
    let weight = |a: &App| (a.cpu_percent as f64).max(a.memory_bytes as f64 / s.memory_total.max(1) as f64 * 100.0);
    shown.sort_by(|a, b| weight(b).total_cmp(&weight(a)));
    writeln!(out, "\n  {}", st.paint("2", &format!("{:<26}{:>9}{:>7}   {}", "", "memory", "cpu", "processes")))?;
    for a in shown.iter().take(5) {
        let name: String = a.name.chars().take(25).collect();
        let row = format!("{name:<26}{:>9}{:>6.0}%   {}", size(a.memory_bytes), a.cpu_percent, a.processes);
        let blamed = r.problems.first().is_some_and(|p| p.culprit.as_ref() == Some(&a.name));
        writeln!(out, "  {}", if blamed { st.paint("1;33", &row) } else { row })?;
    }
    writeln!(out)
}

fn main() -> ExitCode {
    let o = match parse(env::args().skip(1)) {
        Ok(Some(o)) => o,
        Ok(None) => return ExitCode::SUCCESS,
        Err(e) => {
            eprintln!("its-always-chrome: {e}");
            return ExitCode::from(2);
        }
    };
    if o.wait && !o.demo {
        eprintln!("Watching. Keep using your computer, and I'll speak up when it gets slow. Ctrl+C to stop.");
    }
    let (s, r) = loop {
        let s = if o.demo {
            demo()
        } else {
            match collect::snapshot(Duration::from_secs(o.seconds)) {
                Ok(s) => s,
                Err(e) => {
                    eprintln!("its-always-chrome: can't read this computer: {e}");
                    return ExitCode::FAILURE;
                }
            }
        };
        let r = diagnose(&s);
        if !o.wait || o.demo || !r.problems.is_empty() {
            break (s, r);
        }
    };
    let mut out = io::stdout().lock();
    let written = if o.json {
        serde_json::to_string_pretty(&serde_json::json!({ "report": r, "computer": s })).map_err(io::Error::from).and_then(|j| writeln!(out, "{j}"))
    } else {
        let color = env::var_os("CLICOLOR_FORCE").is_some() || (io::stdout().is_terminal() && env::var_os("NO_COLOR").is_none());
        render(&mut out, &s, &r, &Style(color))
    };
    // A closed pipe (for example "| head") is not an error worth reporting.
    match written {
        Err(e) if e.kind() != io::ErrorKind::BrokenPipe => ExitCode::FAILURE,
        _ => ExitCode::SUCCESS,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn args(a: &[&str]) -> Result<Option<Options>, String> {
        parse(a.iter().map(|s| s.to_string()))
    }

    #[test]
    fn options() {
        assert!(args(&["--seconds", "0"]).is_err() && args(&["--seconds"]).is_err() && args(&["--nope"]).is_err());
        assert_eq!(args(&["--seconds", "5", "--json"]).unwrap().unwrap().seconds, 5);
    }

    #[test]
    fn demo_is_chrome_and_plain_output_has_no_escape_codes() {
        let s = demo();
        let mut out = Vec::new();
        render(&mut out, &s, &diagnose(&s), &Style(false)).unwrap();
        let text = String::from_utf8(out).unwrap();
        assert!(text.contains("It's Chrome.") && !text.contains('\x1b'));
        assert!(text.lines().all(|l| l.chars().count() <= 80));
    }
}
