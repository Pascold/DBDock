//! Adding and removing databases.

use egui::RichText;

use super::theme::{engine_color, ERROR_COLOR, WARNING_COLOR};
use crate::app::{Action, DbDockApp};
use crate::compose::PROJECT;
use crate::config::{validate, AppConfig, DbId};
use crate::engines::EngineId;
use crate::i18n::{t, tf};

/// State of the "Add database" window.
pub struct AddDatabase {
    pub engine: EngineId,
    pub version: String,
    /// Empty: the suggested name.
    pub name: String,
    /// Group or project; empty for none.
    pub group: String,
    /// Ports probed while the window is open: whether they are free.
    probed: std::collections::HashMap<u16, bool>,
}

impl AddDatabase {
    /// Starts with the first engine that may get another database.
    pub fn new(config: &AppConfig) -> Self {
        let engine = EngineId::ALL
            .into_iter()
            .find(|&id| config.can_add(id))
            .unwrap_or(EngineId::Postgres);
        Self {
            engine,
            version: engine.engine().default_settings().version,
            name: String::new(),
            group: String::new(),
            probed: Default::default(),
        }
    }
}

/// State of the "Remove database" confirmation.
pub struct RemoveDatabase {
    pub db: DbId,
    /// Also delete the data, scripts and snapshots.
    pub everything: bool,
}

impl RemoveDatabase {
    pub fn new(db: DbId) -> Self {
        Self {
            db,
            everything: false,
        }
    }
}

impl DbDockApp {
    pub(crate) fn add_database_ui(&mut self, ctx: &egui::Context, actions: &mut Vec<Action>) {
        let Some(window) = &mut self.add_window else {
            return;
        };
        let config = &self.config;
        let mut preview = config.new_database(window.engine);
        let probed = std::cell::RefCell::new(&mut window.probed);
        validate::avoid_busy_port(config, &mut preview, |port| {
            *probed
                .borrow_mut()
                .entry(port)
                .or_insert_with(|| validate::is_port_free(port))
        });
        let can_add = config.can_add(window.engine);
        let mut open = true;
        let mut cancel = false;
        egui::Window::new(t("databases.add_title"))
            .id(egui::Id::unique("add-database"))
            .open(&mut open)
            .collapsible(false)
            .resizable(false)
            .default_width(440.0)
            .anchor(egui::Align2::CENTER_CENTER, [0.0, 0.0])
            .show(ctx, |ui| {
                ui.add(egui::Label::new(t("databases.add_intro")).wrap());
                ui.add_space(8.0);
                egui::Grid::new("add-database-grid")
                    .num_columns(2)
                    .spacing([12.0, 8.0])
                    .show(ui, |ui| {
                        ui.label(t("databases.engine"));
                        let before = window.engine;
                        egui::ComboBox::from_id_salt("add-engine")
                            .selected_text(window.engine.display_name())
                            .show_ui(ui, |ui| {
                                for id in EngineId::ALL {
                                    let allowed = config.can_add(id);
                                    let label =
                                        RichText::new(id.display_name()).color(engine_color(id));
                                    let response = ui.add_enabled(
                                        allowed,
                                        egui::Button::selectable(window.engine == id, label),
                                    );
                                    let response = if allowed {
                                        response
                                    } else {
                                        response.on_disabled_hover_text(t("databases.only_one"))
                                    };
                                    if response.clicked() {
                                        window.engine = id;
                                    }
                                }
                            });
                        if window.engine != before {
                            window.version = window.engine.engine().default_settings().version;
                        }
                        ui.end_row();

                        ui.label(t("settings.field.version"));
                        ui.horizontal(|ui| {
                            ui.add(
                                egui::TextEdit::singleline(&mut window.version)
                                    .desired_width(140.0),
                            );
                            let engine = window.engine.engine();
                            egui::ComboBox::from_id_salt("add-version")
                                .selected_text(t("settings.suggestions"))
                                .show_ui(ui, |ui| {
                                    for &tag in engine.version_suggestions() {
                                        let label = if engine.is_eol(tag) {
                                            format!("{tag}   {}", t("settings.eol"))
                                        } else {
                                            tag.to_owned()
                                        };
                                        ui.selectable_value(
                                            &mut window.version,
                                            tag.to_owned(),
                                            label,
                                        );
                                    }
                                });
                        });
                        ui.end_row();

                        ui.label(t("settings.field.name"));
                        ui.add(
                            egui::TextEdit::singleline(&mut window.name)
                                .hint_text(&preview.name)
                                .desired_width(220.0),
                        );
                        ui.end_row();

                        ui.label(t("settings.field.group"));
                        ui.horizontal(|ui| {
                            ui.add(
                                egui::TextEdit::singleline(&mut window.group)
                                    .hint_text(t("settings.group_hint"))
                                    .desired_width(160.0),
                            );
                            let groups = config.groups();
                            if !groups.is_empty() {
                                egui::ComboBox::from_id_salt("add-group")
                                    .selected_text(t("settings.suggestions"))
                                    .show_ui(ui, |ui| {
                                        for group in groups {
                                            ui.selectable_value(
                                                &mut window.group,
                                                group.clone(),
                                                group,
                                            );
                                        }
                                    });
                            }
                        });
                        ui.end_row();
                    });
                ui.add_space(6.0);
                let port = if preview.settings.port == 0 {
                    String::new()
                } else {
                    tf("databases.port_note", &[("port", &preview.settings.port)])
                };
                ui.label(
                    RichText::new(format!(
                        "{}{port}",
                        tf("databases.id_note", &[("id", &preview.id)])
                    ))
                    .weak()
                    .small(),
                );
                if !can_add {
                    ui.colored_label(WARNING_COLOR, t("databases.only_one"));
                }
                ui.separator();
                ui.horizontal(|ui| {
                    if ui
                        .add_enabled(can_add, egui::Button::new(t("databases.add")))
                        .clicked()
                    {
                        actions.push(Action::AddDatabase(
                            window.engine,
                            window.version.clone(),
                            window.name.clone(),
                            window.group.clone(),
                        ));
                    }
                    if ui.button(t("common.cancel")).clicked() {
                        cancel = true;
                    }
                });
            });
        if !open || cancel {
            self.add_window = None;
        }
    }

    pub(crate) fn remove_database_ui(&mut self, ctx: &egui::Context, actions: &mut Vec<Action>) {
        let Some(confirm) = &mut self.confirm_remove else {
            return;
        };
        let Some(db) = self.config.database(&confirm.db) else {
            self.confirm_remove = None;
            return;
        };
        let volumes: Vec<String> = db
            .volumes()
            .iter()
            .map(|v| format!("{PROJECT}_{v}"))
            .collect();
        let mut close = false;
        let modal = egui::Modal::new(egui::Id::unique("remove-database")).show(ctx, |ui| {
            ui.set_max_width(440.0);
            ui.heading(tf("databases.remove_title", &[("name", &db.name)]));
            ui.add_space(6.0);
            ui.add(egui::Label::new(t("databases.remove_text")).wrap());
            ui.add_space(6.0);
            ui.checkbox(&mut confirm.everything, t("databases.remove_everything"));
            let note = if confirm.everything {
                t("databases.remove_everything_note").to_owned()
            } else if volumes.is_empty() {
                t("databases.remove_keep_files").to_owned()
            } else {
                tf(
                    "databases.remove_keep_note",
                    &[("volumes", &volumes.join(", "))],
                )
            };
            let color = if confirm.everything {
                ERROR_COLOR
            } else {
                ui.visuals().weak_text_color()
            };
            ui.add(egui::Label::new(RichText::new(note).color(color).small()).wrap());
            ui.add_space(10.0);
            ui.horizontal(|ui| {
                let label = RichText::new(t("databases.remove")).color(ERROR_COLOR);
                if ui.button(label).clicked() {
                    actions.push(Action::RemoveDatabase(db.id.clone(), confirm.everything));
                    close = true;
                }
                if ui.button(t("common.cancel")).clicked() {
                    close = true;
                }
            });
        });
        if close || modal.should_close() {
            self.confirm_remove = None;
        }
    }
}
