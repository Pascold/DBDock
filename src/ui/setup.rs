//! Export the databases (or one group) to a setup file and add the
//! databases of such a file.

use std::path::{Path, PathBuf};

use egui::RichText;

use super::theme::{engine_color, WARNING_COLOR};
use crate::app::{Action, DbDockApp};
use crate::config::Database;
use crate::engines::EngineId;
use crate::i18n::{t, tf};
use crate::setup::{self, Entry};

/// The databases of a setup file, waiting to be added.
pub struct SetupWindow {
    pub file: PathBuf,
    pub entries: Vec<Entry>,
    /// Ticked entries.
    pub selected: Vec<bool>,
    /// Ports probed while the window is open: free or not.
    pub probed: std::cell::RefCell<std::collections::HashMap<u16, bool>>,
}

impl DbDockApp {
    /// Saves the databases of the group shown above the cards (all of them
    /// without one) into a file the user picks.
    pub(crate) fn export_setup(&mut self) {
        let group = self.group_filter.clone();
        let databases: Vec<&Database> = self
            .config
            .databases
            .iter()
            .filter(|db| group.as_ref().is_none_or(|g| db.group == *g))
            .collect();
        if databases.is_empty() {
            return;
        }
        let text = match setup::export(&self.paths, &databases) {
            Ok(text) => text,
            Err(e) => {
                self.toasts.error(e.to_string());
                return;
            }
        };
        let count = databases.len();
        let mut dialog = rfd::FileDialog::new()
            .set_title(t("setup.export_title"))
            .set_file_name(setup::file_name(group.as_deref()))
            .add_filter("DBDock", &["toml"]);
        if let Some(dir) =
            directories::UserDirs::new().and_then(|d| d.download_dir().map(Path::to_path_buf))
        {
            dialog = dialog.set_directory(dir);
        }
        let Some(target) = dialog.save_file() else {
            return;
        };
        match crate::config::write_atomic(&target, text.as_bytes()) {
            Ok(()) => self.toasts.success(tf(
                "setup.exported",
                &[("count", &count), ("path", &target.display())],
            )),
            Err(e) => self.toasts.error(tf(
                "app.export_failed",
                &[("path", &target.display()), ("error", &e)],
            )),
        }
    }

    /// Lets the user pick a setup file and shows its databases.
    pub(crate) fn import_setup(&mut self) {
        let Some(file) = rfd::FileDialog::new()
            .set_title(t("setup.import_title"))
            .add_filter("DBDock", &["toml"])
            .pick_file()
        else {
            return;
        };
        match setup::read(&file) {
            Ok(entries) if entries.is_empty() => self.toasts.info(t("setup.empty")),
            Ok(entries) => {
                let selected = vec![true; entries.len()];
                self.setup_window = Some(SetupWindow {
                    file,
                    entries,
                    selected,
                    probed: Default::default(),
                });
            }
            Err(error) => self.toasts.error(tf(
                "setup.read_failed",
                &[("path", &file.display()), ("error", &error)],
            )),
        }
    }

    /// Adds the ticked databases of the open setup window.
    pub(crate) fn add_setup(&mut self) {
        let Some(window) = self.setup_window.take() else {
            return;
        };
        let mut added = Vec::new();
        for (entry, _) in window
            .entries
            .iter()
            .zip(&window.selected)
            .filter(|(_, &on)| on)
        {
            let Some(mut db) = setup::add(
                &mut self.config,
                entry,
                crate::config::validate::is_port_free,
            ) else {
                continue;
            };
            // InterBase needs its wizard (and license) before it may start.
            if db.engine == EngineId::InterBase && !self.config.interbase_licensed {
                if let Some(added) = self.config.database_mut(&db.id) {
                    added.settings.enabled = false;
                }
                db.settings.enabled = false;
            }
            if let Err(e) = setup::write_scripts(&self.paths, &db, &entry.scripts) {
                self.toasts.error(tf(
                    "app.create_dir_failed",
                    &[
                        ("path", &self.paths.scripts_dir(&db.id).display()),
                        ("error", &e),
                    ],
                ));
            }
            added.push(db.name);
        }
        if added.is_empty() {
            return;
        }
        self.save_config();
        if !self.any_running() {
            self.write_compose();
        }
        self.update_statuses();
        self.refresh_usage();
        self.toasts.success(tf(
            "setup.imported",
            &[("count", &added.len()), ("names", &added.join(", "))],
        ));
    }

    pub(crate) fn setup_window_ui(&mut self, ctx: &egui::Context, actions: &mut Vec<Action>) {
        let Some(mut window) = self.setup_window.take() else {
            return;
        };
        let file_name = window
            .file
            .file_name()
            .map_or_else(String::new, |n| n.to_string_lossy().into_owned());
        let mut close = false;
        let mut add = false;
        let modal = egui::Modal::new(egui::Id::unique("import-setup")).show(ctx, |ui| {
            ui.set_max_width(520.0);
            ui.heading(t("setup.import_heading"));
            ui.add_space(4.0);
            ui.label(RichText::new(&file_name).strong());
            ui.add_space(6.0);
            ui.add(egui::Label::new(t("setup.import_intro")).wrap());
            ui.add_space(8.0);
            // Count InterBase entries against the one license.
            let mut interbase_free = self.config.can_add(EngineId::InterBase);
            // The ports the ticked databases will get, in order.
            let mut preview = self.config.clone();
            egui::ScrollArea::vertical()
                .max_height(320.0)
                .show(ui, |ui| {
                    for (entry, selected) in window.entries.iter().zip(window.selected.iter_mut()) {
                        let db = &entry.db;
                        let allowed = db.engine != EngineId::InterBase || interbase_free;
                        if db.engine == EngineId::InterBase && *selected && allowed {
                            interbase_free = false;
                        }
                        if !allowed {
                            *selected = false;
                        }
                        let port =
                            if *selected {
                                setup::add(&mut preview, entry, |port| {
                                    *window.probed.borrow_mut().entry(port).or_insert_with(|| {
                                        crate::config::validate::is_port_free(port)
                                    })
                                })
                                .map_or(db.settings.port, |d| d.settings.port)
                            } else {
                                db.settings.port
                            };
                        ui.horizontal(|ui| {
                            ui.add_enabled(allowed, egui::Checkbox::without_text(selected));
                            ui.vertical(|ui| {
                                ui.label(RichText::new(&db.name).strong());
                                let mut details = format!(
                                    "{}  ·  {}",
                                    db.engine.display_name(),
                                    db.engine.engine().image(&db.settings)
                                );
                                if port != 0 {
                                    details.push_str(&format!(
                                        "  ·  {}",
                                        tf("card.port", &[("port", &port)])
                                    ));
                                }
                                if !db.group.is_empty() {
                                    details.push_str(&format!("  ·  {}", db.group));
                                }
                                if !entry.scripts.is_empty() {
                                    details.push_str(&format!(
                                        "  ·  {}",
                                        tf("setup.scripts", &[("count", &entry.scripts.len())])
                                    ));
                                }
                                ui.label(
                                    RichText::new(details)
                                        .small()
                                        .color(engine_color(db.engine)),
                                );
                                if !allowed {
                                    ui.colored_label(WARNING_COLOR, t("databases.only_one"));
                                }
                            });
                        });
                        ui.add_space(4.0);
                    }
                });
            ui.add_space(8.0);
            ui.label(RichText::new(t("settings.plain_text")).weak().small());
            ui.separator();
            let count = window.selected.iter().filter(|&&on| on).count();
            ui.horizontal(|ui| {
                if ui
                    .add_enabled(
                        count > 0,
                        egui::Button::new(tf("setup.add", &[("count", &count)])),
                    )
                    .clicked()
                {
                    add = true;
                }
                if ui.button(t("common.cancel")).clicked() {
                    close = true;
                }
            });
        });
        if modal.should_close() {
            close = true;
        }
        if add {
            self.setup_window = Some(window);
            actions.push(Action::AddSetup);
        } else if !close {
            self.setup_window = Some(window);
        }
    }
}
