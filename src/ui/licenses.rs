//! The window with the licenses of DBDock and of everything compiled into it.
//! The Windows download is a single file, so the texts have to be inside.

use std::sync::OnceLock;

use egui::RichText;

use crate::app::DbDockApp;
use crate::i18n::t;

/// Written by `cargo run --example notices`.
const NOTICES: &str = include_str!("../../THIRD-PARTY-NOTICES.txt");
const MIT: &str = include_str!("../../LICENSE-MIT");
const APACHE: &str = include_str!("../../LICENSE-APACHE");

/// All texts, by line: only the visible ones are laid out.
fn lines() -> &'static [&'static str] {
    static LINES: OnceLock<Vec<&'static str>> = OnceLock::new();
    LINES.get_or_init(|| {
        [MIT, APACHE, NOTICES]
            .iter()
            .flat_map(|text| text.lines().chain(["", ""]))
            .collect()
    })
}

impl DbDockApp {
    pub(crate) fn licenses_window_ui(&mut self, ctx: &egui::Context) {
        if !self.licenses_window {
            return;
        }
        egui::Window::new(t("licenses.title"))
            .id(egui::Id::unique("licenses"))
            .open(&mut self.licenses_window)
            .default_width(680.0)
            .default_height(480.0)
            .show(ctx, |ui| {
                ui.horizontal_wrapped(|ui| {
                    ui.label(t("licenses.text"));
                    if ui.button(t("common.copy")).clicked() {
                        ui.ctx().copy_text(lines().join("\n"));
                    }
                });
                ui.separator();
                let height = ui.text_style_height(&egui::TextStyle::Monospace);
                egui::ScrollArea::both().auto_shrink([false; 2]).show_rows(
                    ui,
                    height,
                    lines().len(),
                    |ui, rows| {
                        for line in &lines()[rows] {
                            ui.add(egui::Label::new(RichText::new(*line).monospace()).extend());
                        }
                    },
                );
            });
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn notices_name_every_dependency() {
        let manifest: toml::Table = toml::from_str(include_str!("../../Cargo.toml")).unwrap();
        let mut names: Vec<&String> = manifest["dependencies"]
            .as_table()
            .unwrap()
            .keys()
            .collect();
        for target in manifest["target"].as_table().unwrap().values() {
            names.extend(target["dependencies"].as_table().unwrap().keys());
        }
        assert!(names.len() > 10);
        for name in names {
            assert!(
                NOTICES.lines().any(|l| l.starts_with(&format!("{name} "))),
                "{name}: run `cargo run --example notices`"
            );
        }
    }
}
