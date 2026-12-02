//! The plugin development guide (`docs/plugin-development.md`): contents, sections and search.

/// A heading of the guide (`##` or `###`), outside code blocks.
pub struct Heading {
    /// 2 or 3.
    pub level: usize,
    /// Heading text.
    pub title: String,
    /// 0-based line index.
    pub line: usize,
}

/// Headings of the guide, skipping `#` lines inside fenced code.
pub fn headings(text: &str) -> Vec<Heading> {
    let mut out = Vec::new();
    let mut fenced = false;
    for (line_no, line) in text.lines().enumerate() {
        if line.trim_start().starts_with("```") {
            fenced = !fenced;
            continue;
        }
        if fenced {
            continue;
        }
        let level = line.chars().take_while(|c| *c == '#').count();
        if (2..=3).contains(&level) && line[level..].starts_with(' ') {
            out.push(Heading { level, title: line[level..].trim().to_owned(), line: line_no });
        }
    }
    out
}

/// Table of contents.
pub fn contents(text: &str) -> String {
    let mut out = String::from(
        "OpenStudio plugin development guide. Call `plugin_guide` with a section number \
         (\"7\") or a heading keyword (\"settings\", \"key chords\").\n\n",
    );
    for h in headings(text) {
        let indent = if h.level == 3 { "    - " } else { "- " };
        out.push_str(&format!("{indent}{}\n", h.title));
    }
    out
}

/// The section matching `query`: a `##` number (`"7"`), or the first heading containing
/// the query (case-insensitive), `##` headings preferred.
pub fn section(text: &str, query: &str) -> Option<String> {
    let lines: Vec<&str> = text.lines().collect();
    let heads = headings(text);
    let q = query.trim().trim_end_matches('.').to_lowercase();
    let by_number = heads
        .iter()
        .position(|h| h.level == 2 && h.title.split('.').next().is_some_and(|n| n.trim() == q));
    let by_title = |level: usize| {
        heads
            .iter()
            .position(|h| h.level == level && h.title.to_lowercase().contains(&q))
    };
    let index = by_number.or_else(|| by_title(2)).or_else(|| by_title(3))?;
    let head = &heads[index];
    let end = heads[index + 1..]
        .iter()
        .find(|h| h.level <= head.level)
        .map_or(lines.len(), |h| h.line);
    let body = lines[head.line..end].join("\n");
    Some(body.trim_end().trim_end_matches("---").trim_end().to_owned())
}

/// Lines containing every whitespace-separated term of `query`, with their section.
pub fn search(text: &str, query: &str, max: usize) -> String {
    let terms: Vec<String> = query.split_whitespace().map(str::to_lowercase).collect();
    if terms.is_empty() {
        return "Empty query.".into();
    }
    let heads = headings(text);
    let mut hits = Vec::new();
    for (line_no, line) in text.lines().enumerate() {
        let lower = line.to_lowercase();
        if terms.iter().all(|t| lower.contains(t.as_str())) {
            let section = heads
                .iter()
                .rev()
                .find(|h| h.line <= line_no)
                .map_or("(top)", |h| h.title.as_str());
            hits.push(format!("[{section}] L{}: {}", line_no + 1, line.trim()));
        }
    }
    if hits.is_empty() {
        return format!("No lines of the guide contain all of: {}", terms.join(", "));
    }
    let total = hits.len();
    hits.truncate(max);
    let mut out = hits.join("\n");
    if total > max {
        out.push_str(&format!("\n... {} more", total - max));
    }
    out.push_str("\n\nOpen a section with `plugin_guide`.");
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    const DOC: &str = "# T\n\n## 1. Concepts\n\ntext\n\n```rust\n## not a heading\n```\n\n### Lifecycle\n\nlife\n\n## 2. Setup\n\nsetup\n";

    #[test]
    fn finds_sections() {
        assert!(section(DOC, "1").unwrap().contains("not a heading"));
        assert!(section(DOC, "1").unwrap().contains("life"));
        assert!(!section(DOC, "1").unwrap().contains("setup"));
        assert_eq!(section(DOC, "lifecycle").unwrap(), "### Lifecycle\n\nlife");
        assert!(section(DOC, "setup").unwrap().starts_with("## 2. Setup"));
        assert!(section(DOC, "zzz").is_none());
    }

    #[test]
    fn searches() {
        assert!(search(DOC, "LIFE", 5).contains("[Lifecycle] L13: life"));
    }

    #[test]
    fn real_guide_has_sections() {
        let text = crate::workspace::read(&crate::workspace::build_root(), "docs/plugin-development.md").unwrap();
        assert!(section(&text, "8").unwrap().starts_with("## 8. Settings"));
        assert!(section(&text, "key chords").is_some());
    }
}
