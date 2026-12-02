//! `openstudio-bump`: keeps every workspace crate's version moving with its changes.
//!
//! ```text
//! openstudio-bump [check|apply] [--staged] [--minor|--major] [--git-add]
//! ```
//!
//! A crate needs a bump when files under its folder changed since `HEAD` (`--staged`: only
//! what is staged for the next commit) and its version is still the one in `HEAD`. New crates
//! (not in `HEAD` yet) keep the version they start with.
//!
//! * `check` lists them and exits 1 if there are any (for CI).
//! * `apply` bumps them (patch by default), writes an explicit `version = "..."` (replacing
//!   `version.workspace = true`), updates the matching `version` requirement in the root
//!   `[workspace.dependencies]` and refreshes `Cargo.lock`. `--git-add` stages those files
//!   (the pre-commit hook in `.githooks` uses `apply --staged --git-add`).
//!
//! Plugins report `env!("CARGO_PKG_VERSION")` in their manifests, so the plugin manager shows
//! the bumped version too.

use std::path::{Path, PathBuf};
use std::process::Command;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Level {
    Patch,
    Minor,
    Major,
}

#[derive(Debug)]
struct Member {
    dir: String,
    name: String,
    version: String,
}

fn root() -> PathBuf {
    let here = PathBuf::from(env!("CARGO_MANIFEST_DIR"));
    here.parent().and_then(Path::parent).map(Path::to_path_buf).unwrap_or(here)
}

fn git(root: &Path, args: &[&str]) -> Option<String> {
    let out = Command::new("git").current_dir(root).args(args).output().ok()?;
    out.status.success().then(|| String::from_utf8_lossy(&out.stdout).into_owned())
}

/// The workspace member folders listed in the root manifest.
fn members(root_toml: &str) -> Vec<String> {
    let Some(start) = root_toml.find("members") else { return Vec::new() };
    let rest = &root_toml[start..];
    let Some(open) = rest.find('[') else { return Vec::new() };
    let Some(close) = rest[open..].find(']') else { return Vec::new() };
    rest[open + 1..open + close]
        .lines()
        .map(|l| l.split('#').next().unwrap_or_default())
        .flat_map(|l| l.split(','))
        .map(|s| s.trim().trim_matches('"').to_owned())
        .filter(|s| !s.is_empty())
        .collect()
}

/// `name` and `version` of a crate manifest (`version.workspace = true` resolves to `ws`).
fn package(toml: &str, ws: &str) -> Option<(String, String)> {
    let mut in_package = false;
    let (mut name, mut version) = (None, None);
    for line in toml.lines() {
        let t = line.trim();
        if t.starts_with('[') {
            in_package = t == "[package]";
            continue;
        }
        if !in_package {
            continue;
        }
        if let Some(v) = t.strip_prefix("name") {
            name = v.trim_start().strip_prefix('=').map(|v| v.trim().trim_matches('"').to_owned());
        } else if t.starts_with("version.workspace") {
            version = Some(ws.to_owned());
        } else if let Some(v) = t.strip_prefix("version") {
            version = v.trim_start().strip_prefix('=').map(|v| v.trim().trim_matches('"').to_owned());
        }
    }
    Some((name?, version?))
}

/// The `[workspace.package]` version.
fn workspace_version(root_toml: &str) -> String {
    package(&root_toml.replace("[workspace.package]", "[package]\nname = \"ws\""), "0.0.0").map(|p| p.1).unwrap_or_else(|| "0.1.0".into())
}

fn bump(version: &str, level: Level) -> String {
    let mut parts: Vec<u64> = version.split(['.', '-', '+']).take(3).map(|p| p.parse().unwrap_or(0)).collect();
    parts.resize(3, 0);
    match level {
        Level::Major => [parts[0] + 1, 0, 0],
        Level::Minor => [parts[0], parts[1] + 1, 0],
        Level::Patch => [parts[0], parts[1], parts[2] + 1],
    }
    .map(|p| p.to_string())
    .join(".")
}

/// Writes `version` into a crate manifest's `[package]` (replacing `version.workspace = true`).
fn set_version(toml: &str, version: &str) -> String {
    let mut in_package = false;
    let mut out = String::with_capacity(toml.len() + 16);
    for line in toml.lines() {
        let t = line.trim();
        if t.starts_with('[') {
            in_package = t == "[package]";
        }
        if in_package && (t.starts_with("version.workspace") || (t.starts_with("version") && t[7..].trim_start().starts_with('='))) {
            out.push_str(&format!("version = \"{version}\""));
        } else {
            out.push_str(line);
        }
        out.push('\n');
    }
    if !toml.ends_with('\n') {
        out.pop();
    }
    out
}

/// Updates `name = { ..., version = "x" }` in the root `[workspace.dependencies]`.
fn set_dependency(root_toml: &str, name: &str, version: &str) -> String {
    let mut in_deps = false;
    let mut out = String::with_capacity(root_toml.len());
    for line in root_toml.lines() {
        let t = line.trim();
        if t.starts_with('[') {
            in_deps = t == "[workspace.dependencies]";
        }
        let is_it = in_deps && t.split('=').next().map(str::trim) == Some(name) && t.contains("version");
        if is_it
            && let Some(i) = line.find("version")
            && let Some(q1) = line[i..].find('"')
            && let Some(q2) = line[i + q1 + 1..].find('"')
        {
            let start = i + q1 + 1;
            let end = start + q2;
            out.push_str(&line[..start]);
            out.push_str(version);
            out.push_str(&line[end..]);
            out.push('\n');
            continue;
        }
        out.push_str(line);
        out.push('\n');
    }
    if !root_toml.ends_with('\n') {
        out.pop();
    }
    out
}

/// The member a changed file belongs to (the longest folder prefix).
fn owner<'a>(file: &str, members: &'a [Member]) -> Option<&'a Member> {
    members.iter().filter(|m| file.starts_with(&format!("{}/", m.dir))).max_by_key(|m| m.dir.len())
}

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let has = |f: &str| args.iter().any(|a| a == f);
    let mode = args.iter().find(|a| !a.starts_with("--")).map(String::as_str).unwrap_or("check");
    if !matches!(mode, "check" | "apply") || has("--help") {
        eprintln!("usage: openstudio-bump [check|apply] [--staged] [--minor|--major] [--git-add]");
        std::process::exit(2);
    }
    let level = if has("--major") {
        Level::Major
    } else if has("--minor") {
        Level::Minor
    } else {
        Level::Patch
    };
    let root = root();
    let root_toml_path = root.join("Cargo.toml");
    let mut root_toml = std::fs::read_to_string(&root_toml_path).expect("root Cargo.toml");
    let ws = workspace_version(&root_toml);
    let members: Vec<Member> = members(&root_toml)
        .into_iter()
        .filter_map(|dir| {
            let toml = std::fs::read_to_string(root.join(&dir).join("Cargo.toml")).ok()?;
            let (name, version) = package(&toml, &ws)?;
            Some(Member { dir, name, version })
        })
        .collect();

    // What changed since HEAD.
    let changed: Vec<String> = if has("--staged") {
        git(&root, &["diff", "--cached", "--name-only", "HEAD"]).unwrap_or_default().lines().map(str::to_owned).collect()
    } else {
        let mut v: Vec<String> = git(&root, &["diff", "--name-only", "HEAD"]).unwrap_or_default().lines().map(str::to_owned).collect();
        v.extend(git(&root, &["ls-files", "--others", "--exclude-standard"]).unwrap_or_default().lines().map(str::to_owned));
        v
    };
    let mut due: Vec<&Member> = Vec::new();
    for m in &members {
        if !changed.iter().any(|f| owner(f, &members).is_some_and(|o| o.dir == m.dir)) {
            continue;
        }
        // Compare with the version committed in HEAD; new crates start where they are.
        let Some(head_toml) = git(&root, &["show", &format!("HEAD:{}/Cargo.toml", m.dir)]) else { continue };
        let head_ws = git(&root, &["show", "HEAD:Cargo.toml"]).map(|t| workspace_version(&t)).unwrap_or_else(|| ws.clone());
        let Some((_, head_version)) = package(&head_toml, &head_ws) else { continue };
        if head_version == m.version {
            due.push(m);
        }
    }

    if mode == "check" {
        if due.is_empty() {
            println!("versions are up to date");
            return;
        }
        for m in &due {
            println!("{} ({}) changed but is still {}", m.name, m.dir, m.version);
        }
        std::process::exit(1);
    }

    if due.is_empty() {
        return;
    }
    let mut touched = vec![PathBuf::from("Cargo.toml"), PathBuf::from("Cargo.lock")];
    for m in &due {
        let path = root.join(&m.dir).join("Cargo.toml");
        let toml = std::fs::read_to_string(&path).expect("crate Cargo.toml");
        let next = bump(&m.version, level);
        std::fs::write(&path, set_version(&toml, &next)).expect("write Cargo.toml");
        root_toml = set_dependency(&root_toml, &m.name, &next);
        println!("{}: {} -> {next}", m.name, m.version);
        touched.push(PathBuf::from(&m.dir).join("Cargo.toml"));
    }
    std::fs::write(&root_toml_path, &root_toml).expect("write root Cargo.toml");
    // Refresh the lock file for the new versions (no network).
    let _ = Command::new("cargo").current_dir(&root).args(["update", "--workspace", "--offline", "--quiet"]).status();
    if has("--git-add") {
        let paths: Vec<String> = touched.iter().map(|p| p.display().to_string().replace('\\', "/")).collect();
        let mut cmd = vec!["add", "--"];
        cmd.extend(paths.iter().map(String::as_str));
        let _ = git(&root, &cmd);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const ROOT: &str = "[workspace]\nmembers = [\n    \"crates/core\",\n    \"plugins/duplo\", # a plugin\n]\n\n[workspace.package]\nversion = \"0.1.0\"\n\n[workspace.dependencies]\ncore = { path = \"crates/core\", version = \"0.1.0\" }\nopenstudio-plugin-duplo = { path = \"plugins/duplo\", version = \"0.1.0\" }\nserde = \"1\"\n";

    #[test]
    fn reads_members_and_versions() {
        assert_eq!(members(ROOT), vec!["crates/core", "plugins/duplo"]);
        assert_eq!(workspace_version(ROOT), "0.1.0");
        let toml = "[package]\nname = \"core\"\nversion.workspace = true\n\n[dependencies]\nversion = \"9\"\n";
        assert_eq!(package(toml, "0.1.0"), Some(("core".into(), "0.1.0".into())));
        let toml = "[package]\nname = \"x\"\nversion = \"1.2.3\"\n";
        assert_eq!(package(toml, "0.1.0"), Some(("x".into(), "1.2.3".into())));
    }

    #[test]
    fn bumps_and_writes_versions() {
        assert_eq!(bump("0.1.0", Level::Patch), "0.1.1");
        assert_eq!(bump("0.1.9", Level::Minor), "0.2.0");
        assert_eq!(bump("1.4.2", Level::Major), "2.0.0");
        let toml = "[package]\nname = \"core\"\nversion.workspace = true\nedition.workspace = true\n\n[dependencies]\nfoo = { version = \"1\" }\n";
        let out = set_version(toml, "0.1.1");
        assert!(out.contains("[package]\nname = \"core\"\nversion = \"0.1.1\"\nedition.workspace = true"));
        assert!(out.contains("foo = { version = \"1\" }"), "dependencies untouched");
        let r = set_dependency(ROOT, "openstudio-plugin-duplo", "0.1.1");
        assert!(r.contains("openstudio-plugin-duplo = { path = \"plugins/duplo\", version = \"0.1.1\" }"));
        assert!(r.contains("core = { path = \"crates/core\", version = \"0.1.0\" }"));
        assert!(r.contains("serde = \"1\""));
    }

    #[test]
    fn files_belong_to_the_deepest_member() {
        let ms = vec![
            Member { dir: "plugins/duplo".into(), name: "a".into(), version: "0.1.0".into() },
            Member { dir: "plugins/duplo/sub".into(), name: "b".into(), version: "0.1.0".into() },
        ];
        assert_eq!(owner("plugins/duplo/src/lib.rs", &ms).map(|m| m.name.as_str()), Some("a"));
        assert_eq!(owner("plugins/duplo/sub/src/lib.rs", &ms).map(|m| m.name.as_str()), Some("b"));
        assert!(owner("plugins/duplicate/x.rs", &ms).is_none());
    }
}
