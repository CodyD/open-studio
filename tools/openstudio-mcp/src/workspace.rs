//! The OpenStudio cargo workspace: locating it, reading its members, registering new plugin
//! crates and running cargo.

use std::io::Read;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::time::{Duration, Instant};

/// The workspace this binary was built from (`tools/openstudio-mcp/../..`).
pub fn build_root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../..")
}

fn is_root(dir: &Path) -> bool {
    dir.join("Cargo.toml").is_file() && dir.join("crates/openstudio/Cargo.toml").is_file()
}

/// Resolves the workspace root from `--root`, `OPENSTUDIO_ROOT`, the current directory or the
/// build location, in that order.
pub fn find_root(args: &[String]) -> Result<PathBuf, String> {
    let mut explicit = None;
    let mut it = args.iter();
    while let Some(arg) = it.next() {
        if arg == "--root" {
            explicit = Some(PathBuf::from(it.next().ok_or("--root needs a directory")?));
        } else if let Some(dir) = arg.strip_prefix("--root=") {
            explicit = Some(PathBuf::from(dir));
        } else {
            return Err(format!("unknown argument `{arg}` (try --help)"));
        }
    }
    if explicit.is_none() {
        explicit = std::env::var_os("OPENSTUDIO_ROOT").map(PathBuf::from);
    }
    if let Some(dir) = explicit {
        return if is_root(&dir) {
            Ok(canonical(&dir))
        } else {
            Err(format!("{} is not an OpenStudio workspace (no crates/openstudio)", dir.display()))
        };
    }
    if let Ok(cwd) = std::env::current_dir() {
        for dir in cwd.ancestors() {
            if is_root(dir) {
                return Ok(canonical(dir));
            }
        }
    }
    let built = build_root();
    if is_root(&built) {
        return Ok(canonical(&built));
    }
    Err("cannot find the OpenStudio workspace; pass --root or set OPENSTUDIO_ROOT".into())
}

fn canonical(dir: &Path) -> PathBuf {
    let path = dir.canonicalize().unwrap_or_else(|_| dir.to_path_buf());
    // Strip the Windows verbatim prefix so paths print and pass to cargo normally.
    match path.to_str().and_then(|s| s.strip_prefix(r"\\?\")) {
        Some(stripped) if !stripped.starts_with("UNC") => PathBuf::from(stripped),
        _ => path,
    }
}

/// Reads a file under the workspace root.
pub fn read(root: &Path, rel: &str) -> Result<String, String> {
    std::fs::read_to_string(root.join(rel)).map_err(|e| format!("cannot read {rel}: {e}"))
}

/// Returns the string items of the `[workspace] members = [...]` array.
pub fn members(cargo_toml: &str) -> Vec<String> {
    let Some((start, end)) = members_span(cargo_toml) else { return Vec::new() };
    let body = &cargo_toml[start..end];
    body.lines()
        .map(|line| line.split('#').next().unwrap_or_default())
        .flat_map(|line| line.split(','))
        .map(|item| item.trim().trim_matches('"').to_owned())
        .filter(|item| !item.is_empty())
        .collect()
}

/// Byte span of the inside of the members array (between `[` and `]`).
fn members_span(cargo_toml: &str) -> Option<(usize, usize)> {
    let key = cargo_toml.find("\nmembers")?;
    let open = key + cargo_toml[key..].find('[')? + 1;
    let close = open + cargo_toml[open..].find(']')?;
    Some((open, close))
}

/// Value of `name = "..."` in a `[package]` section.
pub fn package_name(cargo_toml: &str) -> Option<String> {
    let package = cargo_toml.find("[package]")?;
    cargo_toml[package..]
        .lines()
        .skip(1)
        .take_while(|line| !line.trim_start().starts_with('['))
        .find_map(|line| {
            let (key, value) = line.split_once('=')?;
            (key.trim() == "name").then(|| value.trim().trim_matches('"').to_owned())
        })
}

/// Adds `member` to the workspace members and `dep_line` to `[workspace.dependencies]`.
/// Returns the new file contents, or `None` when it already contains both.
pub fn register_member(cargo_toml: &str, member: &str, crate_name: &str, dep_line: &str) -> Result<Option<String>, String> {
    let mut text = cargo_toml.to_owned();
    let mut changed = false;
    if !members(&text).iter().any(|m| m == member) {
        let (open, close) = members_span(&text).ok_or("root Cargo.toml has no `members = [..]`")?;
        let inner = &text[open..close];
        // Insert after the last `plugins/` member when there is one, otherwise at the end.
        let anchor = inner
            .rmatch_indices("\"plugins/")
            .next()
            .and_then(|(i, _)| inner[i..].find('\n').map(|n| open + i + n + 1));
        let insert = format!("    \"{member}\",\n");
        match anchor {
            Some(at) => text.insert_str(at, &insert),
            None => {
                let at = text[..close].trim_end().len();
                let sep = if text[open..at].trim().is_empty() || text[..at].ends_with(',') { "" } else { "," };
                text.insert_str(at, &format!("{sep}\n{}", insert.trim_end_matches('\n')));
                // Keep the closing bracket on its own line.
                let close = at + sep.len() + insert.len();
                if !text[close..].starts_with('\n') {
                    text.insert(close, '\n');
                }
            }
        }
        changed = true;
    }
    let section = "[workspace.dependencies]";
    match text.find(section) {
        Some(start) => {
            let body_start = start + section.len();
            let body_end = text[body_start..]
                .find("\n[")
                .map_or(text.len(), |i| body_start + i + 1);
            let already = text[body_start..body_end]
                .lines()
                .any(|line| line.split('=').next().is_some_and(|k| k.trim() == crate_name));
            if !already {
                // After the last `openstudio...` dependency, else right after the header.
                let mut at = body_start + 1;
                let mut offset = body_start;
                for line in text[body_start..body_end].split_inclusive('\n') {
                    offset += line.len();
                    if line.trim_start().starts_with("openstudio") {
                        at = offset;
                    }
                }
                text.insert_str(at.min(text.len()), &format!("{dep_line}\n"));
                changed = true;
            }
        }
        None => {
            text.push_str(&format!("\n{section}\n{dep_line}\n"));
            changed = true;
        }
    }
    Ok(changed.then_some(text))
}

/// A crate in the workspace (or under `plugins/`).
pub struct Member {
    /// Path relative to the root, with `/`.
    pub path: String,
    /// Package name.
    pub name: String,
    /// Listed in the workspace members.
    pub in_workspace: bool,
}

/// Every workspace member plus any directory under `plugins/` that isn't a member.
pub fn all_members(root: &Path) -> Result<Vec<Member>, String> {
    let cargo = read(root, "Cargo.toml")?;
    let listed = members(&cargo);
    let mut out: Vec<Member> = Vec::new();
    let mut paths: Vec<(String, bool)> = listed.iter().map(|p| (p.clone(), true)).collect();
    if let Ok(entries) = std::fs::read_dir(root.join("plugins")) {
        let mut extra: Vec<String> = entries
            .filter_map(Result::ok)
            .filter(|e| e.path().is_dir())
            .map(|e| format!("plugins/{}", e.file_name().to_string_lossy()))
            .filter(|p| !listed.contains(p))
            .collect();
        extra.sort();
        paths.extend(extra.into_iter().map(|p| (p, false)));
    }
    for (path, in_workspace) in paths {
        let name = std::fs::read_to_string(root.join(&path).join("Cargo.toml"))
            .ok()
            .and_then(|t| package_name(&t))
            .unwrap_or_default();
        out.push(Member { path, name, in_workspace });
    }
    Ok(out)
}

/// Output of a finished (or killed) cargo run.
pub struct CargoRun {
    /// Exit status, `None` when it was killed on timeout.
    pub success: Option<bool>,
    /// Combined stdout and stderr.
    pub output: String,
    /// Wall time.
    pub elapsed: Duration,
}

/// Runs `cargo <args>` in `root`, killing it after `timeout`.
pub fn run_cargo(root: &Path, args: &[&str], timeout: Duration) -> Result<CargoRun, String> {
    let cargo = std::env::var("CARGO").unwrap_or_else(|_| "cargo".into());
    let mut child = Command::new(cargo)
        .args(args)
        .current_dir(root)
        .env("CARGO_TERM_COLOR", "never")
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .map_err(|e| format!("cannot start cargo: {e}"))?;
    let mut stdout = child.stdout.take().ok_or("no stdout")?;
    let mut stderr = child.stderr.take().ok_or("no stderr")?;
    let out_thread = std::thread::spawn(move || {
        let mut s = String::new();
        let _ = stdout.read_to_string(&mut s);
        s
    });
    let err_thread = std::thread::spawn(move || {
        let mut s = String::new();
        let _ = stderr.read_to_string(&mut s);
        s
    });
    let start = Instant::now();
    let success = loop {
        match child.try_wait().map_err(|e| e.to_string())? {
            Some(status) => break Some(status.success()),
            None if start.elapsed() > timeout => {
                let _ = child.kill();
                let _ = child.wait();
                break None;
            }
            None => std::thread::sleep(Duration::from_millis(100)),
        }
    };
    let stdout = out_thread.join().unwrap_or_default();
    let stderr = err_thread.join().unwrap_or_default();
    let mut output = stderr;
    if !stdout.trim().is_empty() {
        output.push_str("\n--- stdout ---\n");
        output.push_str(&stdout);
    }
    Ok(CargoRun { success, output, elapsed: start.elapsed() })
}

#[cfg(test)]
mod tests {
    use super::*;

    const TOML: &str = r#"[workspace]
resolver = "3"
members = [
    "crates/openstudio-core",
    "plugins/ai-chat",
    "plugins/audio-trace",
    "apps/x",
]
exclude = ["apps/openstudio-demo"]

[workspace.dependencies]
openstudio = { path = "crates/openstudio", version = "0.1.0" }
openstudio-plugin-ai-chat = { path = "plugins/ai-chat", version = "0.1.0" }

egui = "0.36"
"#;

    #[test]
    fn reads_members() {
        assert_eq!(members(TOML), ["crates/openstudio-core", "plugins/ai-chat", "plugins/audio-trace", "apps/x"]);
    }

    #[test]
    fn registers_new_member_once() {
        let dep = r#"openstudio-plugin-notes = { path = "plugins/notes", version = "0.1.0" }"#;
        let out = register_member(TOML, "plugins/notes", "openstudio-plugin-notes", dep).unwrap().unwrap();
        assert_eq!(members(&out)[3], "plugins/notes");
        assert!(out.contains(&format!("ai-chat\", version = \"0.1.0\" }}\n{dep}\n\negui")), "{out}");
        assert!(register_member(&out, "plugins/notes", "openstudio-plugin-notes", dep).unwrap().is_none());
    }

    #[test]
    fn registers_in_single_line_members() {
        let toml = "[workspace]\nmembers = [\"a\"]\n";
        let out = register_member(toml, "plugins/n", "openstudio-plugin-n", "openstudio-plugin-n = { path = \"plugins/n\" }")
            .unwrap()
            .unwrap();
        assert_eq!(members(&out), ["a", "plugins/n"]);
        assert!(out.contains("[workspace.dependencies]\nopenstudio-plugin-n"));
    }

    #[test]
    fn package_names() {
        assert_eq!(package_name("[package]\nname = \"x-y\"\n[dependencies]\nname = \"no\"").as_deref(), Some("x-y"));
    }

    #[test]
    fn this_workspace_is_found() {
        assert!(is_root(&build_root()));
    }
}
