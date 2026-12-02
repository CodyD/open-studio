//! Lightweight extraction of documented items (signatures plus `///` docs) from the
//! framework's Rust sources, so the API reference always matches the checkout.

/// A documented item: its doc comment and its signature (bodies removed).
pub struct Item {
    /// Joined `///` lines.
    pub doc: String,
    /// Signature, e.g. `fn execute(&mut self, command: &CommandId, ...) -> Handled`.
    pub signature: String,
}

/// Lines of the block that starts at the first line containing `start` and ends at the next
/// line that is exactly `}` (column 0), or `None` when `start` doesn't occur.
pub fn block<'a>(src: &'a str, start: &str) -> Option<Vec<&'a str>> {
    let mut lines = src.lines().skip_while(|line| !line.contains(start));
    let first = lines.next()?;
    let mut out = vec![first];
    for line in lines {
        if line == "}" {
            break;
        }
        out.push(line);
    }
    Some(out)
}

/// Items in `lines` whose trimmed text starts with one of `prefixes`.
pub fn items(lines: &[&str], prefixes: &[&str]) -> Vec<Item> {
    let mut out = Vec::new();
    let mut doc: Vec<String> = Vec::new();
    let mut i = 0;
    while i < lines.len() {
        let line = lines[i].trim();
        if let Some(text) = line.strip_prefix("///") {
            doc.push(text.strip_prefix(' ').unwrap_or(text).to_owned());
            i += 1;
            continue;
        }
        if line.starts_with("#[") {
            i += 1;
            continue;
        }
        if prefixes.iter().any(|p| line.starts_with(p)) {
            let mut signature = String::new();
            let mut depth = 0i32;
            loop {
                let part = lines[i].trim();
                if part.starts_with(')') && signature.ends_with(',') {
                    signature.pop();
                } else if !signature.is_empty() && !signature.ends_with('(') && !part.starts_with(')') {
                    signature.push(' ');
                }
                signature.push_str(part);
                depth += part.matches('(').count() as i32 - part.matches(')').count() as i32;
                let complete = part.contains('{') || part.ends_with(';') || part.ends_with(',');
                if (depth <= 0 && complete) || i + 1 >= lines.len() {
                    break;
                }
                i += 1;
            }
            let signature = signature
                .split('{')
                .next()
                .unwrap_or_default()
                .trim_end_matches([';', ','])
                .trim()
                .to_owned();
            out.push(Item { doc: doc.join(" "), signature });
        }
        doc.clear();
        i += 1;
    }
    out
}

/// Renders items as a markdown list.
pub fn render(items: &[Item]) -> String {
    items
        .iter()
        .map(|item| {
            if item.doc.is_empty() {
                format!("- `{}`", item.signature)
            } else {
                format!("- `{}`\n  {}", item.signature, item.doc)
            }
        })
        .collect::<Vec<_>>()
        .join("\n")
}

/// A built-in command constant from `openstudio::cmd`.
pub struct Builtin {
    /// Rust constant name (`SHOW_TOOL`).
    pub name: String,
    /// Command id (`openstudio.view.tool`).
    pub id: String,
    /// What it does and its args.
    pub doc: String,
}

/// Parses `pub mod cmd { ... }` of `crates/openstudio/src/studio/builtin.rs`.
pub fn builtin_commands(src: &str) -> Vec<Builtin> {
    let Some(lines) = block(src, "pub mod cmd") else { return Vec::new() };
    items(&lines, &["pub const "])
        .into_iter()
        .filter_map(|item| {
            let rest = item.signature.strip_prefix("pub const ")?;
            let (name, value) = rest.split_once(':')?;
            let id = value.split('"').nth(1)?;
            Some(Builtin { name: name.trim().to_owned(), id: id.to_owned(), doc: item.doc })
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn extracts_multiline_signatures() {
        let src = "pub trait Plugin {\n    /// Runs it.\n    /// Twice.\n    fn run(\n        &mut self,\n        x: u32,\n    ) -> bool {\n        true\n    }\n    fn manifest(&self) -> M;\n}\n";
        let lines = block(src, "pub trait Plugin").unwrap();
        let found = items(&lines, &["fn "]);
        assert_eq!(found.len(), 2);
        assert_eq!(found[0].signature, "fn run(&mut self, x: u32) -> bool");
        assert_eq!(found[0].doc, "Runs it. Twice.");
        assert_eq!(found[1].signature, "fn manifest(&self) -> M");
    }

    #[test]
    fn parses_builtins_from_this_checkout() {
        let src = crate::workspace::read(&crate::workspace::build_root(), "crates/openstudio/src/studio/builtin.rs").unwrap();
        let cmds = builtin_commands(&src);
        let show = cmds.iter().find(|c| c.name == "SHOW_TOOL").expect("SHOW_TOOL");
        assert_eq!(show.id, "openstudio.view.tool");
        assert!(cmds.len() > 20);
    }
}
