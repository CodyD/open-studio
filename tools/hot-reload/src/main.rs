//! `openstudio-hot`: development hot reload for OpenStudio apps.
//!
//! ```text
//! cargo run -p openstudio-hot -- <app package> [--release] [-- <app args>]
//! cargo run -p openstudio-hot -- duplo-studio
//! cargo hot [<app package>]            # alias from .cargo/config.toml
//! ```
//!
//! Without a package it runs `$OPENSTUDIO_HOT_APP` (set in `.cargo/config.toml`).
//!
//! Builds the app and runs a copy of it (so cargo can keep rebuilding while it runs). Then it
//! watches the workspace sources (`crates`, `plugins`, `apps`, `tools`, the root manifests).
//! After every change it rebuilds; when the app binary actually changed, it asks the running
//! app to save its workspace and close (see `openstudio::hot_reload`) and starts the new build
//! in the same window rectangle, reopening the same documents, layout and undo history.
//! A failed build leaves the running app alone. Closing the app ends the launcher.

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::process::{Child, Command};
use std::time::{Duration, Instant, SystemTime};

const SIGNAL_ENV: &str = "OPENSTUDIO_HOT_RELOAD";
const WINDOW_ENV: &str = "OPENSTUDIO_HOT_RELOAD_WINDOW";
/// The app to run when none is named.
const DEFAULT_APP_ENV: &str = "OPENSTUDIO_HOT_APP";
const WATCHED: [&str; 4] = ["crates", "plugins", "apps", "tools"];

struct Args {
    package: String,
    release: bool,
    app_args: Vec<String>,
}

fn parse_args() -> Option<Args> {
    let mut it = std::env::args().skip(1);
    let mut package = None;
    let mut release = false;
    let mut app_args = Vec::new();
    while let Some(a) = it.next() {
        match a.as_str() {
            "--release" | "-r" => release = true,
            "--" => {
                app_args.extend(it.by_ref());
            }
            "-h" | "--help" => return None,
            _ if package.is_none() => package = Some(a),
            _ => app_args.push(a),
        }
    }
    let package = package.or_else(|| std::env::var(DEFAULT_APP_ENV).ok().filter(|p| !p.trim().is_empty()))?;
    Some(Args { package, release, app_args })
}

fn workspace_root() -> PathBuf {
    // tools/hot-reload -> the workspace root.
    let here = PathBuf::from(env!("CARGO_MANIFEST_DIR"));
    here.parent().and_then(Path::parent).map(Path::to_path_buf).unwrap_or(here)
}

fn log(msg: impl AsRef<str>) {
    eprintln!("[hot] {}", msg.as_ref());
}

/// Modification times of every source file under the watched folders.
fn snapshot(root: &Path) -> HashMap<PathBuf, SystemTime> {
    fn walk(dir: &Path, out: &mut HashMap<PathBuf, SystemTime>) {
        let Ok(entries) = std::fs::read_dir(dir) else { return };
        for e in entries.flatten() {
            let path = e.path();
            let name = e.file_name().to_string_lossy().into_owned();
            if name.starts_with('.') || name == "target" || name == "node_modules" {
                continue;
            }
            let Ok(meta) = e.metadata() else { continue };
            if meta.is_dir() {
                walk(&path, out);
            } else if let Ok(t) = meta.modified() {
                out.insert(path, t);
            }
        }
    }
    let mut out = HashMap::new();
    for d in WATCHED {
        walk(&root.join(d), &mut out);
    }
    for f in ["Cargo.toml", "Cargo.lock"] {
        if let Ok(t) = std::fs::metadata(root.join(f)).and_then(|m| m.modified()) {
            out.insert(root.join(f), t);
        }
    }
    out
}

fn changed(before: &HashMap<PathBuf, SystemTime>, now: &HashMap<PathBuf, SystemTime>) -> Option<PathBuf> {
    now.iter()
        .find(|(p, t)| before.get(*p) != Some(*t))
        .map(|(p, _)| p.clone())
        .or_else(|| before.keys().find(|p| !now.contains_key(*p)).cloned())
}

fn build(root: &Path, args: &Args) -> bool {
    let mut cmd = Command::new("cargo");
    cmd.current_dir(root).args(["build", "-p", &args.package]);
    if args.release {
        cmd.arg("--release");
    }
    log(format!("building {}{}...", args.package, if args.release { " (release)" } else { "" }));
    let started = Instant::now();
    match cmd.status() {
        Ok(s) if s.success() => {
            log(format!("built in {:.1}s", started.elapsed().as_secs_f32()));
            true
        }
        Ok(_) => {
            log("build failed: the running app is left as it is. Fix the error and save again.");
            false
        }
        Err(e) => {
            log(format!("could not run cargo: {e}"));
            false
        }
    }
}

fn exe_path(root: &Path, args: &Args) -> PathBuf {
    let target = std::env::var_os("CARGO_TARGET_DIR").map(PathBuf::from).unwrap_or_else(|| root.join("target"));
    let profile = if args.release { "release" } else { "debug" };
    target.join(profile).join(format!("{}{}", args.package, std::env::consts::EXE_SUFFIX))
}

/// A fingerprint of the built binary, to restart only when it changed.
fn fingerprint(exe: &Path) -> Option<(u64, SystemTime)> {
    let m = std::fs::metadata(exe).ok()?;
    Some((m.len(), m.modified().ok()?))
}

struct Running {
    child: Child,
    copy: PathBuf,
}

/// Runs a copy of the built binary (the original stays free for the next build).
fn launch(exe: &Path, args: &Args, generation: u32, signal: &Path, window: Option<&str>) -> Option<Running> {
    let dir = exe.parent()?.join("hot");
    let _ = std::fs::create_dir_all(&dir);
    let copy = dir.join(format!("{}-{generation}{}", args.package, std::env::consts::EXE_SUFFIX));
    if let Err(e) = std::fs::copy(exe, &copy) {
        log(format!("could not copy {}: {e}", exe.display()));
        return None;
    }
    let _ = std::fs::remove_file(signal);
    let mut cmd = Command::new(&copy);
    cmd.args(&args.app_args).env(SIGNAL_ENV, signal);
    if let Some(w) = window {
        cmd.env(WINDOW_ENV, w);
    }
    match cmd.spawn() {
        Ok(child) => {
            log(format!("running {} (#{generation})", args.package));
            Some(Running { child, copy })
        }
        Err(e) => {
            log(format!("could not start {}: {e}", copy.display()));
            None
        }
    }
}

/// Asks the app to save and close; kills it if it does not within a few seconds. Returns the
/// window rectangle it reported.
fn stop(run: &mut Running, signal: &Path) -> Option<String> {
    let window_file = signal.with_extension("window");
    let _ = std::fs::remove_file(&window_file);
    let _ = std::fs::write(signal, b"reload");
    let deadline = Instant::now() + Duration::from_secs(15);
    loop {
        if let Ok(Some(_)) = run.child.try_wait() {
            break;
        }
        if Instant::now() > deadline {
            log("the app did not close in time (no openstudio::HotReload in it?); stopping it");
            let _ = run.child.kill();
            let _ = run.child.wait();
            break;
        }
        std::thread::sleep(Duration::from_millis(100));
    }
    let _ = std::fs::remove_file(signal);
    let window = std::fs::read_to_string(&window_file).ok();
    let _ = std::fs::remove_file(&window_file);
    // Old copies can be removed once their process is gone (best effort on Windows).
    let _ = std::fs::remove_file(&run.copy);
    window
}

fn main() {
    let Some(args) = parse_args() else {
        eprintln!("usage: openstudio-hot [<app package>] [--release] [-- <app args>]
  e.g. cargo hot duplo-studio
  without a package it runs ${DEFAULT_APP_ENV} (set in .cargo/config.toml)");
        std::process::exit(2);
    };
    let root = workspace_root();
    let exe = exe_path(&root, &args);
    let signal = exe.parent().map(|d| d.join("hot")).unwrap_or_else(std::env::temp_dir).join(format!("{}.reload", args.package));
    if let Some(d) = signal.parent() {
        let _ = std::fs::create_dir_all(d);
    }

    let mut files = snapshot(&root);
    while !build(&root, &args) {
        // Wait for a change before trying again.
        loop {
            std::thread::sleep(Duration::from_millis(500));
            let now = snapshot(&root);
            if changed(&files, &now).is_some() {
                files = now;
                break;
            }
        }
    }
    let mut generation = 1;
    let mut built = fingerprint(&exe);
    let Some(mut run) = launch(&exe, &args, generation, &signal, None) else { std::process::exit(1) };
    log(format!("watching {} for changes (Ctrl+C or closing the app ends this)", root.display()));

    loop {
        std::thread::sleep(Duration::from_millis(400));
        if let Ok(Some(status)) = run.child.try_wait() {
            log(format!("the app closed ({status}); done"));
            let _ = std::fs::remove_file(&run.copy);
            break;
        }
        let now = snapshot(&root);
        let Some(path) = changed(&files, &now) else { continue };
        // Let a burst of saves settle.
        std::thread::sleep(Duration::from_millis(300));
        files = snapshot(&root);
        log(format!("changed: {}", path.strip_prefix(&root).unwrap_or(&path).display()));
        if !build(&root, &args) {
            continue;
        }
        let fp = fingerprint(&exe);
        if fp == built {
            log("binary unchanged; the app keeps running");
            continue;
        }
        built = fp;
        log("reloading...");
        let window = stop(&mut run, &signal);
        generation += 1;
        match launch(&exe, &args, generation, &signal, window.as_deref()) {
            Some(r) => run = r,
            None => std::process::exit(1),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn detects_changed_added_and_removed_files() {
        let t0 = SystemTime::UNIX_EPOCH;
        let t1 = t0 + Duration::from_secs(1);
        let a: HashMap<PathBuf, SystemTime> = [("a.rs".into(), t0), ("b.rs".into(), t0)].into_iter().collect();
        assert_eq!(changed(&a, &a), None);
        let mut b = a.clone();
        b.insert("b.rs".into(), t1);
        assert_eq!(changed(&a, &b), Some(PathBuf::from("b.rs")));
        let mut c = a.clone();
        c.remove(Path::new("a.rs"));
        assert_eq!(changed(&a, &c), Some(PathBuf::from("a.rs")));
        let mut d = a.clone();
        d.insert("new.rs".into(), t0);
        assert_eq!(changed(&a, &d), Some(PathBuf::from("new.rs")));
    }

    #[test]
    fn the_workspace_root_has_the_watched_folders() {
        let root = workspace_root();
        assert!(root.join("Cargo.toml").exists());
        assert!(root.join("crates").is_dir());
    }
}
