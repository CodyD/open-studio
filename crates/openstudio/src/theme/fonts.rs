use egui::FontFamily;
use egui::epaint::text::{FontInsert, FontPriority, InsertFontFamily};

/// Installs the Visual Studio UI fonts when they are available on the system.
///
/// On Windows this loads Segoe UI for proportional text, Cascadia Mono (falling back to
/// Consolas) for monospace text and Segoe UI Symbol as a fallback for icon glyphs, all from
/// the system font folder; fonts are never bundled. On other platforms, or if a font file is
/// missing, egui's built-in fonts stay in place.
pub fn install_system_fonts(ctx: &egui::Context) {
    for candidate in font_candidates() {
        if let Some(bytes) = candidate
            .paths
            .iter()
            .find_map(|path| std::fs::read(path).ok())
        {
            ctx.add_font(FontInsert::new(
                candidate.name,
                egui::FontData::from_owned(bytes),
                candidate
                    .families
                    .iter()
                    .map(|family| InsertFontFamily {
                        family: family.clone(),
                        priority: if candidate.fallback {
                            FontPriority::Lowest
                        } else {
                            FontPriority::Highest
                        },
                    })
                    .collect(),
            ));
        }
    }
}

struct Candidate {
    name: &'static str,
    families: Vec<FontFamily>,
    paths: Vec<std::path::PathBuf>,
    fallback: bool,
}

#[cfg(windows)]
fn font_candidates() -> Vec<Candidate> {
    let fonts = std::env::var_os("WINDIR")
        .map(std::path::PathBuf::from)
        .unwrap_or_else(|| std::path::PathBuf::from("C:\\Windows"))
        .join("Fonts");
    vec![
        Candidate {
            name: "Segoe UI",
            families: vec![FontFamily::Proportional],
            paths: vec![fonts.join("segoeui.ttf")],
            fallback: false,
        },
        Candidate {
            name: "Cascadia Mono",
            families: vec![FontFamily::Monospace],
            paths: vec![fonts.join("CascadiaMono.ttf"), fonts.join("consola.ttf")],
            fallback: false,
        },
        Candidate {
            name: "Segoe UI Symbol",
            families: vec![FontFamily::Proportional, FontFamily::Monospace],
            paths: vec![fonts.join("seguisym.ttf")],
            fallback: true,
        },
    ]
}

#[cfg(not(windows))]
fn font_candidates() -> Vec<Candidate> {
    Vec::new()
}
