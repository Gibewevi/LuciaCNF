//! LuciaCNF's runner for Americas Launcher.
//!
//! The launcher builds a custom runner's repository with `cargo build --release --workspace`,
//! then starts `target\release\victory.exe run <game exe> --execute` (larp's own form; VIctory's
//! `play <game exe>` is taken too). This program is that `victory.exe`:
//! it starts the `larp.exe` built beside it the way the release package's `bin\launch.ps1` does
//! (`series-x.cmd`), and takes everything that is not in this repository from an installed
//! CNF Community package (`%LOCALAPPDATA%\CNF-Larp-Community`, or `LUCIA_CNF_HOME`):
//!
//! - `bin\dlss`, `bin\fsr` (through `LARP_DLSS_PATH` / `LARP_FSR_PATH`);
//! - `bin\D3D12` and the Visual C++ runtime DLLs, copied beside `larp.exe` when missing, since
//!   larp only looks for the Agility SDK there;
//! - `options.ini` (frame rate and stream budget), `cache\`, `data\` (saves and F10 settings)
//!   and `logs\`, so this runner and the package's own share saves and settings.
//!
//! As `launch.ps1`, it drops the `LARP_*` variables it inherits, except the FSR frame
//! generation fixes' switches (`LARP_FG_CAR_FIX`, `LARP_FG_CAR_SHADOW`, `LARP_FG_EDGE_FIX`),
//! kept for A/B runs. Then it sets those of `luciacnf.ini` in the package's folder, if there is
//! one: `LARP_NAME = value` lines, `;` or `#` starts a comment (for measuring runs, as
//! `LARP_CARD_TIMES = 1`). larp's output goes to `logs\luciacnf-play.log`.

use std::collections::HashMap;
use std::fs;
use std::io;
use std::path::{Path, PathBuf};
use std::process::{Command, ExitCode, Stdio};

/// The inherited `LARP_*` variables kept for the child.
const KEPT: [&str; 3] = ["LARP_FG_CAR_FIX", "LARP_FG_CAR_SHADOW", "LARP_FG_EDGE_FIX"];

fn main() -> ExitCode {
    match run() {
        Ok(code) => ExitCode::from(code),
        Err(e) => {
            eprintln!("[LuciaCNF] {e}");
            ExitCode::from(1)
        }
    }
}

fn run() -> Result<u8, String> {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let request = parse_args(&args)?;
    let title = &request.title;
    if !title.is_file() {
        return Err(format!("no game at {}", title.display()));
    }

    let here_exe = std::env::current_exe().map_err(|e| format!("own path: {e}"))?;
    let release = here_exe.parent().ok_or("own folder")?.to_path_buf();
    let larp = release.join("larp.exe");
    if !larp.is_file() {
        return Err(format!("no {} : build the workspace first", larp.display()));
    }

    let home = package_home()?;
    let bin = home.join("bin");
    for needed in ["dlss", "fsr", "D3D12"] {
        if !bin.join(needed).is_dir() {
            return Err(format!(
                "{} has no bin\\{needed}: install CNF Community (v1.2.4 FULL) in Americas Launcher first",
                home.display()
            ));
        }
    }
    provide_runtime(&bin, &release).map_err(|e| format!("copying the runtime files beside larp.exe: {e}"))?;

    let opt = read_options(&home.join("options.ini"))?;
    let cache = home.join("cache");
    let data = home.join("data");
    let logs = home.join("logs");
    for d in [&cache, &data, &logs] {
        fs::create_dir_all(d).map_err(|e| format!("{}: {e}", d.display()))?;
    }
    let log_path = logs.join("luciacnf-play.log");
    let log = fs::File::create(&log_path).map_err(|e| format!("{}: {e}", log_path.display()))?;
    let log_err = log.try_clone().map_err(|e| format!("log: {e}"))?;

    let mut cmd = Command::new(&larp);
    cmd.arg("run").arg(title).arg("--execute").args(&request.options);
    let budget_given = request.options.iter().any(|a| a == "--stream-budget");
    if opt["stream_budget"] != "default" && !budget_given {
        cmd.arg("--stream-budget").arg(&opt["stream_budget"]);
    }
    cmd.arg("--").args(&request.game);
    if !request.game.iter().any(|a| a.eq_ignore_ascii_case("-skipToIIS")) {
        cmd.arg("-skipToIIS");
    }

    for (key, _) in std::env::vars_os() {
        let k = key.to_string_lossy();
        if k.starts_with("LARP_") && !KEPT.contains(&k.as_ref()) {
            cmd.env_remove(&key);
        }
    }
    cmd.env("LARP_CACHE_DIR", &cache)
        .env("LARP_DATA_DIR", &data)
        .env("LARP_FRAME_RATE", &opt["frame_rate"])
        .env("LARP_DLSS_PATH", bin.join("dlss"))
        .env("LARP_FSR_PATH", bin.join("fsr"))
        .env("LARP_DS_TRIGGERS", "1")
        .env("LARP_PROMPTS", "auto")
        .env("LARP_TRAINER", "1");
    let extra_path = home.join("luciacnf.ini");
    let extra = match fs::read_to_string(&extra_path) {
        Ok(text) => parse_extra(&text).map_err(|e| format!("{}: {e}", extra_path.display()))?,
        Err(_) => Vec::new(),
    };
    for (k, v) in &extra {
        cmd.env(k, v);
    }
    cmd.current_dir(&home)
        .stdout(Stdio::from(log))
        .stderr(Stdio::from(log_err));

    println!("[LuciaCNF] larp: {}", larp.display());
    let series_s = request.options.windows(2).any(|w| w[0] == "--console" && w[1].eq_ignore_ascii_case("series-s"));
    println!("[LuciaCNF] game: {}, as an Xbox Series {}", title.display(), if series_s { "S" } else { "X" });
    if !request.options.is_empty() || !request.game.is_empty() {
        println!("[LuciaCNF] from the launcher: {:?} -- {:?}", request.options, request.game);
    }
    println!("[LuciaCNF] package: {}", home.display());
    println!("[LuciaCNF] options.ini: {} frames a second, stream budget {}", opt["frame_rate"], opt["stream_budget"]);
    for k in KEPT {
        if let Ok(v) = std::env::var(k) {
            println!("[LuciaCNF] {k}={v}");
        }
    }
    for (k, v) in &extra {
        println!("[LuciaCNF] luciacnf.ini: {k}={v}");
    }
    println!("[LuciaCNF] log: {}", log_path.display());

    let status = cmd.status().map_err(|e| format!("starting {}: {e}", larp.display()))?;
    let code = status.code().unwrap_or(1);
    println!("[LuciaCNF] exit {code}");
    Ok(u8::try_from(code).unwrap_or(1))
}

/// What the launcher asks for: the game and the rest of its arguments.
#[derive(Debug, PartialEq)]
struct Request {
    title: PathBuf,
    /// larp's own options (as `--console series-s`), before `--`.
    options: Vec<String>,
    /// The game's arguments, after `--`.
    game: Vec<String>,
}

/// `run <game exe> [--execute] [larp options] [-- game arguments]` (how Americas Launcher
/// starts a custom runner), `play <game exe> ...` (VIctory's form), or a lone `<game exe>`.
/// `--execute` is always given to larp, so it is dropped here.
fn parse_args(args: &[String]) -> Result<Request, String> {
    let usage = || "usage: victory.exe run <path to game_scarlett_master.exe> [--execute] [larp options] [-- game arguments]".to_owned();
    let (exe, rest) = match args {
        [verb, exe, rest @ ..] if verb.eq_ignore_ascii_case("run") || verb.eq_ignore_ascii_case("play") => (exe, rest),
        [exe] if !exe.eq_ignore_ascii_case("run") && !exe.eq_ignore_ascii_case("play") => (exe, &[][..]),
        _ => return Err(usage()),
    };
    if exe.starts_with('-') {
        return Err(usage());
    }
    let (options, game) = match rest.iter().position(|a| a == "--") {
        Some(i) => (&rest[..i], &rest[i + 1..]),
        None => (rest, &[][..]),
    };
    Ok(Request {
        title: PathBuf::from(exe),
        options: options.iter().filter(|a| *a != "--execute").cloned().collect(),
        game: game.to_vec(),
    })
}

/// The CNF Community package: `LUCIA_CNF_HOME`, else `%LOCALAPPDATA%\CNF-Larp-Community`.
fn package_home() -> Result<PathBuf, String> {
    if let Some(p) = std::env::var_os("LUCIA_CNF_HOME") {
        return Ok(PathBuf::from(p));
    }
    let local = std::env::var_os("LOCALAPPDATA").ok_or("LOCALAPPDATA is not set")?;
    Ok(PathBuf::from(local).join("CNF-Larp-Community"))
}

/// Copies `bin\D3D12\*` and `bin\*.dll` beside `larp.exe` where a file of that name and size
/// is not there yet.
fn provide_runtime(bin: &Path, release: &Path) -> io::Result<()> {
    copy_missing(&bin.join("D3D12"), &release.join("D3D12"), |_| true)?;
    copy_missing(bin, release, |p| p.extension().is_some_and(|e| e.eq_ignore_ascii_case("dll")))
}

fn copy_missing(from: &Path, to: &Path, take: impl Fn(&Path) -> bool) -> io::Result<()> {
    fs::create_dir_all(to)?;
    for entry in fs::read_dir(from)? {
        let entry = entry?;
        let src = entry.path();
        if !entry.file_type()?.is_file() || !take(&src) {
            continue;
        }
        let dst = to.join(entry.file_name());
        let same = fs::metadata(&dst).is_ok_and(|m| m.len() == entry.metadata().map(|s| s.len()).unwrap_or(u64::MAX));
        if !same {
            fs::copy(&src, &dst)?;
        }
    }
    Ok(())
}

/// `options.ini` as `launch.ps1` reads it: `key = value`, `;` or `#` starts a comment, only
/// `frame_rate` (30, 40, 60) and `stream_budget` (default or MB).
fn read_options(path: &Path) -> Result<HashMap<&'static str, String>, String> {
    let mut opt = HashMap::from([("frame_rate", "60".to_owned()), ("stream_budget", "default".to_owned())]);
    let Ok(text) = fs::read_to_string(path) else { return Ok(opt) };
    parse_options(&text, &mut opt).map_err(|e| format!("{}: {e}", path.display()))?;
    Ok(opt)
}

fn parse_options(text: &str, opt: &mut HashMap<&'static str, String>) -> Result<(), String> {
    for line in text.lines() {
        let t = line.split([';', '#']).next().unwrap_or("").trim();
        if t.is_empty() {
            continue;
        }
        let Some((k, v)) = t.split_once('=') else { return Err(format!("not an option: {line}")) };
        let (k, v) = (k.trim().to_ascii_lowercase(), v.trim().to_ascii_lowercase());
        let Some(key) = opt.keys().copied().find(|key| *key == k) else {
            return Err(format!("not an option: {line}"));
        };
        opt.insert(key, v);
    }
    if !["30", "40", "60"].contains(&opt["frame_rate"].as_str()) {
        return Err(format!("frame_rate is 30, 40 or 60, not {}", opt["frame_rate"]));
    }
    let budget = &opt["stream_budget"];
    let numeric = !budget.is_empty() && budget.len() <= 7 && budget.bytes().all(|b| b.is_ascii_digit()) && !budget.starts_with('0');
    if budget != "default" && !numeric {
        return Err(format!("stream_budget is default or a number of MB (as 2000), not {budget}"));
    }
    Ok(())
}

/// `luciacnf.ini`: `LARP_NAME = value` lines (or `TRACY_PORT`), `;` or `#` starts a comment.
fn parse_extra(text: &str) -> Result<Vec<(String, String)>, String> {
    let mut out = Vec::new();
    // Notepad and PowerShell write UTF-8 with a byte order mark.
    let text = text.strip_prefix('\u{feff}').unwrap_or(text);
    for line in text.lines() {
        let t = line.split([';', '#']).next().unwrap_or("").trim();
        if t.is_empty() {
            continue;
        }
        let Some((k, v)) = t.split_once('=') else { return Err(format!("not NAME = value: {line}")) };
        let (k, v) = (k.trim().to_ascii_uppercase(), v.trim().to_owned());
        let named = k.bytes().all(|b| b.is_ascii_uppercase() || b.is_ascii_digit() || b == b'_');
        if !named || !(k.starts_with("LARP_") || k == "TRACY_PORT") {
            return Err(format!("only LARP_* variables (and TRACY_PORT), not {k}"));
        }
        out.push((k, v));
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn defaults() -> HashMap<&'static str, String> {
        HashMap::from([("frame_rate", "60".to_owned()), ("stream_budget", "default".to_owned())])
    }

    fn a(v: &[&str]) -> Vec<String> {
        v.iter().map(|s| s.to_string()).collect()
    }

    #[test]
    fn the_launchers_run_form() {
        let r = parse_args(&a(&["run", "D:\\g\\game.exe", "--execute"])).unwrap();
        assert_eq!(r, Request { title: PathBuf::from("D:\\g\\game.exe"), options: vec![], game: vec![] });
        let r = parse_args(&a(&["run", "D:\\g\\game.exe", "--execute", "--console", "series-s", "--", "-x"])).unwrap();
        assert_eq!(r.options, a(&["--console", "series-s"]));
        assert_eq!(r.game, a(&["-x"]));
    }

    #[test]
    fn play_verb_and_bare_path() {
        assert_eq!(parse_args(&a(&["play", "C:\\g\\x.exe"])).unwrap().title, PathBuf::from("C:\\g\\x.exe"));
        assert_eq!(parse_args(&a(&["C:\\g\\x.exe"])).unwrap().title, PathBuf::from("C:\\g\\x.exe"));
        assert!(parse_args(&a(&[])).is_err());
        assert!(parse_args(&a(&["play"])).is_err());
        assert!(parse_args(&a(&["run", "--execute"])).is_err());
    }

    #[test]
    fn options_as_launch_ps1_reads_them() {
        let mut o = defaults();
        parse_options("; comment\nframe_rate = 40\nstream_budget = 3000 ; mb\n", &mut o).unwrap();
        assert_eq!((o["frame_rate"].as_str(), o["stream_budget"].as_str()), ("40", "3000"));
    }

    #[test]
    fn extra_variables() {
        let v = parse_extra("; mesure\nLARP_CARD_TIMES = 1\nlarp_perf_overlay = medium # F9\n\n").unwrap();
        assert_eq!(v, vec![("LARP_CARD_TIMES".into(), "1".into()), ("LARP_PERF_OVERLAY".into(), "medium".into())]);
        let bom = parse_extra("\u{feff}; mesure\nLARP_DEFER_LISTS = 1\n").unwrap();
        assert_eq!(bom, vec![("LARP_DEFER_LISTS".into(), "1".into())]);
        assert!(parse_extra("PATH = C:\\").is_err());
        assert!(parse_extra("LARP_X").is_err());
        assert!(parse_extra("LARP X = 1").is_err());
    }

    #[test]
    fn options_refused() {
        assert!(parse_options("frame_rate = 120", &mut defaults()).is_err());
        assert!(parse_options("stream_budget = 0500", &mut defaults()).is_err());
        assert!(parse_options("unknown = 1", &mut defaults()).is_err());
    }
}
