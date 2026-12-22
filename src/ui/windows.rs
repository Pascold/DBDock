//! Connection, logs and reset confirmation windows.

use std::time::{Duration, Instant};

use egui::{Align2, RichText};

use super::theme::ERROR_COLOR;
use crate::app::{Action, DbDockApp};
use crate::config::DbId;
use crate::docker::diagnose::is_error_line;
use crate::engines::EngineId;
use crate::i18n::{t, tf};

/// How often an open logs window refreshes itself.
const LOGS_REFRESH: Duration = Duration::from_secs(3);

/// State of the logs window.
pub struct LogsWindow {
    pub db: DbId,
    /// `None` until the first fetch finished.
    pub text: Option<Result<String, String>>,
    pub loading: bool,
    pub auto_refresh: bool,
    pub fetched_at: Option<Instant>,
    /// Show only lines with this text.
    pub filter: String,
    /// Show only lines that report a problem.
    pub errors_only: bool,
}

impl LogsWindow {
    pub fn new(db: DbId) -> Self {
        Self {
            db,
            text: None,
            loading: false,
            auto_refresh: true,
            fetched_at: None,
            filter: String::new(),
            errors_only: false,
        }
    }

    pub fn needs_refresh(&self) -> bool {
        !self.loading
            && (self.fetched_at.is_none()
                || (self.auto_refresh
                    && self.fetched_at.is_some_and(|t| t.elapsed() >= LOGS_REFRESH)))
    }
}

/// The lines of `text` that contain `filter` (in any case) and, with
/// `errors_only`, report a problem.
fn filter_lines<'a>(text: &'a str, filter: &str, errors_only: bool) -> Vec<&'a str> {
    let filter = filter.trim().to_lowercase();
    text.lines()
        .filter(|line| !errors_only || is_error_line(line))
        .filter(|line| filter.is_empty() || line.to_lowercase().contains(&filter))
        .collect()
}

impl DbDockApp {
    pub(crate) fn connection_window_ui(&mut self, ctx: &egui::Context, actions: &mut Vec<Action>) {
        let Some(db) = self
            .connection_window
            .as_deref()
            .and_then(|id| self.config.database(id))
        else {
            self.connection_window = None;
            return;
        };
        let id = db.engine;
        let info = id.engine().connection(db, &self.paths);
        let sqlite_dir = self.paths.sqlite_dir(&db.id);
        let mut open = true;
        egui::Window::new(tf("connection.title", &[("engine", &db.name)]))
            .id(egui::Id::unique(("connection", db.id.as_str())))
            .open(&mut open)
            .collapsible(false)
            .default_width(560.0)
            .anchor(Align2::CENTER_CENTER, [0.0, 0.0])
            .show(ctx, |ui| {
                egui::Grid::new("connection-grid")
                    .num_columns(3)
                    .spacing([12.0, 6.0])
                    .show(ui, |ui| {
                        let mut row = |ui: &mut egui::Ui, label: &str, value: String| {
                            ui.label(label);
                            ui.label(RichText::new(&value).monospace());
                            if ui.small_button(t("common.copy")).clicked() {
                                actions.push(Action::Copy(value));
                            }
                            ui.end_row();
                        };
                        if let Some(port) = info.port {
                            row(ui, t("connection.host"), info.host.clone());
                            row(ui, t("connection.port"), port.to_string());
                            row(ui, t("connection.database"), info.database.clone());
                            row(ui, t("connection.user"), info.user.clone());
                            row(ui, t("connection.password"), info.password.clone());
                        } else {
                            row(ui, t("connection.database_file"), info.database.clone());
                        }
                    });
                ui.separator();
                for (label, value) in &info.strings {
                    ui.horizontal(|ui| {
                        ui.label(RichText::new(*label).strong());
                        if ui.small_button(t("common.copy")).clicked() {
                            actions.push(Action::Copy(value.clone()));
                        }
                    });
                    ui.add(
                        egui::TextEdit::multiline(&mut value.as_str())
                            .font(egui::TextStyle::Monospace)
                            .desired_rows(1)
                            .desired_width(f32::INFINITY),
                    );
                }
                if let Some(note) = connection_note(id) {
                    ui.add_space(6.0);
                    ui.label(RichText::new(note).weak());
                }
                if id == EngineId::InterBase && ui.button(t("connection.interbase_guide")).clicked()
                {
                    actions.push(Action::OpenInterBaseWizard);
                }
                if id == EngineId::Sqlite {
                    ui.add_space(6.0);
                    if ui.button(t("common.open_folder")).clicked() {
                        actions.push(Action::OpenFolder(sqlite_dir.clone()));
                    }
                }
            });
        if !open {
            self.connection_window = None;
        }
    }

    pub(crate) fn logs_window_ui(&mut self, ctx: &egui::Context) {
        let Some(logs) = &mut self.logs_window else {
            return;
        };
        let Some(name) = self.config.database(&logs.db).map(|db| db.name.clone()) else {
            self.logs_window = None;
            return;
        };
        let mut open = true;
        let mut refresh = false;
        // What the filter leaves: the text and its number of lines.
        let filtered = match &logs.text {
            Some(Ok(text)) if logs.errors_only || !logs.filter.trim().is_empty() => {
                let lines = filter_lines(text, &logs.filter, logs.errors_only);
                Some((lines.join("\n"), lines.len(), text.lines().count()))
            }
            _ => None,
        };
        egui::Window::new(tf("logs.title", &[("engine", &name)]))
            .id(egui::Id::unique("logs-window"))
            .open(&mut open)
            .default_width(760.0)
            .default_height(440.0)
            .show(ctx, |ui| {
                ui.horizontal(|ui| {
                    if ui
                        .add_enabled(!logs.loading, egui::Button::new(t("logs.refresh")))
                        .clicked()
                    {
                        refresh = true;
                    }
                    ui.checkbox(&mut logs.auto_refresh, t("logs.auto_refresh"));
                    if let Some(Ok(text)) = &logs.text {
                        if ui.button(t("common.copy")).clicked() {
                            let shown = filtered.as_ref().map_or(text, |(shown, ..)| shown);
                            ui.ctx().copy_text(shown.clone());
                        }
                    }
                    if logs.loading {
                        ui.spinner();
                    }
                    let lines = match &filtered {
                        Some((_, shown, all)) => {
                            tf("logs.shown_lines", &[("shown", shown), ("count", all)])
                        }
                        None => tf(
                            "logs.last_lines",
                            &[("count", &crate::docker::worker::LOG_LINES)],
                        ),
                    };
                    ui.label(RichText::new(lines).weak());
                });
                ui.horizontal(|ui| {
                    ui.add(
                        egui::TextEdit::singleline(&mut logs.filter)
                            .hint_text(t("logs.filter_hint"))
                            .desired_width(260.0),
                    );
                    ui.checkbox(&mut logs.errors_only, t("logs.errors_only"))
                        .on_hover_text(t("logs.errors_only_hint"));
                });
                ui.separator();
                egui::ScrollArea::both()
                    .stick_to_bottom(true)
                    .auto_shrink([false; 2])
                    .show(ui, |ui| match &logs.text {
                        None => {
                            ui.spinner();
                        }
                        Some(Ok(text)) if text.trim().is_empty() => {
                            ui.label(RichText::new(t("logs.empty")).weak());
                        }
                        Some(Ok(_))
                            if filtered.as_ref().is_some_and(|(_, shown, _)| *shown == 0) =>
                        {
                            ui.label(RichText::new(t("logs.no_match")).weak());
                        }
                        Some(Ok(text)) => {
                            let text = filtered.as_ref().map_or(text, |(shown, ..)| shown);
                            ui.add(egui::Label::new(RichText::new(text).monospace()).extend());
                        }
                        Some(Err(e)) => {
                            ui.colored_label(ERROR_COLOR, RichText::new(e).monospace());
                        }
                    });
            });
        if refresh {
            logs.fetched_at = None;
        }
        if !open {
            self.logs_window = None;
            return;
        }
        if logs.needs_refresh() {
            logs.loading = true;
            if let Some(db) = self.config.database(&logs.db) {
                self.docker.logs(&self.paths.compose_file(), db);
            }
        } else if logs.auto_refresh {
            ctx.request_repaint_after(LOGS_REFRESH);
        }
    }

    pub(crate) fn reset_confirm_ui(&mut self, ctx: &egui::Context, actions: &mut Vec<Action>) {
        let Some(db) = self
            .confirm_reset
            .as_deref()
            .and_then(|id| self.config.database(id))
        else {
            self.confirm_reset = None;
            return;
        };
        let (id, db_id) = (db.engine, db.id.clone());
        let mut close = false;
        let modal = egui::Modal::new(egui::Id::unique("reset-confirm")).show(ctx, |ui| {
            ui.set_max_width(420.0);
            ui.heading(tf("reset.title", &[("engine", &db.name)]));
            ui.add_space(6.0);
            ui.label(if id == EngineId::Sqlite {
                t("reset.text_sqlite")
            } else {
                t("reset.text")
            });
            if id == EngineId::InterBase {
                ui.label(t("reset.license_kept"));
            }
            if crate::snapshots::supported(id) {
                ui.add_space(6.0);
                let mut snapshot = self.config.snapshot_before_reset;
                if ui
                    .checkbox(&mut snapshot, t("reset.snapshot_first"))
                    .on_hover_text(t("reset.snapshot_first_hint"))
                    .changed()
                {
                    actions.push(Action::SetSnapshotBeforeReset(snapshot));
                }
            }
            ui.add_space(10.0);
            ui.horizontal(|ui| {
                let delete =
                    egui::Button::new(RichText::new(t("reset.confirm")).color(ERROR_COLOR));
                if ui.add(delete).clicked() {
                    actions.push(Action::ResetConfirmed(db_id.clone()));
                    close = true;
                }
                if ui.button(t("common.cancel")).clicked() {
                    close = true;
                }
            });
        });
        if close || modal.should_close() {
            self.confirm_reset = None;
        }
    }
}

fn connection_note(id: EngineId) -> Option<&'static str> {
    match id {
        EngineId::MsSql => Some(t("connection.note_mssql")),
        EngineId::Firebird => Some(t("connection.note_firebird")),
        EngineId::InterBase => Some(t("connection.note_interbase")),
        EngineId::Sqlite => Some(t("connection.note_sqlite")),
        EngineId::MongoDb => Some(t("connection.note_mongodb")),
        EngineId::Redis => Some(t("connection.note_redis")),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn log_lines_are_filtered() {
        let log = "ready to accept connections\nFATAL: role \"Bob\" missing\nERROR: syntax\n";
        assert_eq!(filter_lines(log, " ", false).len(), 3);
        assert_eq!(
            filter_lines(log, "bob", false),
            ["FATAL: role \"Bob\" missing"]
        );
        assert_eq!(filter_lines(log, "", true).len(), 2);
        assert_eq!(filter_lines(log, "SYNTAX", true), ["ERROR: syntax"]);
        assert!(filter_lines(log, "ready", true).is_empty());
    }
}
