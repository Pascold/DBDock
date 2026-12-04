//! The snapshots window: save the data of a database and restore it later,
//! export a snapshot to one file and import it elsewhere.

use egui::RichText;

use super::theme::WARNING_COLOR;
use crate::app::{Action, DbDockApp, KEPT_SNAPSHOTS};
use crate::config::{Database, DbId};
use crate::engines::EngineId;
use crate::i18n::{t, tf};
use crate::snapshots::{self, format_size, Snapshot};

/// Above this total the window suggests deleting old snapshots.
const LARGE_TOTAL: u64 = 5_000_000_000;

pub struct SnapshotsWindow {
    pub db: DbId,
    /// Read from disk when the window opens and after every change.
    pub list: Vec<Snapshot>,
    /// Snapshot waiting for "Restore" or "Delete" to be confirmed.
    pub confirm: Option<(String, Confirm)>,
    /// "Delete old" waits for confirmation.
    pub confirm_prune: bool,
    /// Description of the next snapshot, as typed.
    pub note: String,
    /// Snapshot whose description is being edited, and the text.
    pub editing: Option<(String, String)>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Confirm {
    Restore,
    Delete,
}

impl SnapshotsWindow {
    pub fn new(db: &Database, paths: &crate::paths::AppPaths) -> Self {
        Self {
            db: db.id.clone(),
            list: snapshots::list(paths, db),
            confirm: None,
            confirm_prune: false,
            note: String::new(),
            editing: None,
        }
    }
}

impl DbDockApp {
    pub(crate) fn snapshots_window_ui(&mut self, ctx: &egui::Context, actions: &mut Vec<Action>) {
        let Some(window) = &self.snapshots_window else {
            return;
        };
        let Some(db) = self.config.database(&window.db).cloned() else {
            self.snapshots_window = None;
            return;
        };
        let id = db.id.clone();
        let status = self.status(&id);
        let busy = self.running_op(&id).is_some();
        let file_busy = self.file_job.is_some();
        let mut open = true;
        let mut confirm = window.confirm.clone();
        let mut confirm_prune = window.confirm_prune;
        let mut note = window.note.clone();
        let mut editing = window.editing.clone();

        egui::Window::new(tf("snapshots.title", &[("engine", &db.name)]))
            .id(egui::Id::unique("snapshots-window"))
            .open(&mut open)
            .collapsible(false)
            .default_width(720.0)
            .show(ctx, |ui| {
                ui.add(egui::Label::new(t("snapshots.intro")).wrap());
                ui.add_space(6.0);
                ui.horizontal(|ui| {
                    ui.add(
                        egui::TextEdit::singleline(&mut note)
                            .hint_text(t("snapshots.note_hint"))
                            .char_limit(snapshots::NOTE_MAX)
                            .desired_width(240.0),
                    );
                    let can_save = status.is_created() && !busy;
                    let save = ui
                        .add_enabled(can_save, egui::Button::new(t("snapshots.save")))
                        .on_hover_text(t("snapshots.save_hint"));
                    if !status.is_created() {
                        save.on_disabled_hover_text(t("snapshots.not_created"));
                    } else if save.clicked() {
                        actions.push(Action::SaveSnapshot(id.clone(), note.clone()));
                        note.clear();
                    }
                    if ui
                        .add_enabled(!file_busy, egui::Button::new(t("snapshots.import")))
                        .on_hover_text(t("snapshots.import_hint"))
                        .clicked()
                    {
                        actions.push(Action::ImportSnapshot(id.clone()));
                    }
                    if ui.button(t("common.open_folder")).clicked() {
                        actions.push(Action::OpenFolder(self.paths.snapshots_dir(&id)));
                    }
                    if busy || file_busy {
                        ui.spinner();
                    }
                    if file_busy {
                        ui.label(RichText::new(t("snapshots.file_busy")).weak());
                    }
                });
                ui.separator();

                if window.list.is_empty() {
                    ui.label(RichText::new(t("snapshots.empty")).weak());
                    return;
                }
                egui::ScrollArea::vertical()
                    .max_height(320.0)
                    .show(ui, |ui| {
                        egui::Grid::new("snapshots-grid")
                            .num_columns(3)
                            .spacing([16.0, 6.0])
                            .striped(true)
                            .show(ui, |ui| {
                                for snapshot in &window.list {
                                    row(
                                        ui,
                                        &db,
                                        snapshot,
                                        snapshot.fits(&db),
                                        busy,
                                        file_busy,
                                        &mut confirm,
                                        &mut editing,
                                        actions,
                                    );
                                    ui.end_row();
                                }
                            });
                    });

                // Total size and cleanup.
                ui.separator();
                let total: u64 = window.list.iter().map(|s| s.size).sum();
                let old = snapshots::older_than(&window.list, KEPT_SNAPSHOTS).len();
                ui.horizontal_wrapped(|ui| {
                    let text = tf(
                        "snapshots.total",
                        &[("count", &window.list.len()), ("size", &format_size(total))],
                    );
                    if total >= LARGE_TOTAL {
                        ui.colored_label(WARNING_COLOR, text)
                            .on_hover_text(t("snapshots.large_hint"));
                    } else {
                        ui.label(RichText::new(text).weak());
                    }
                    if old == 0 {
                        return;
                    }
                    let keep = [
                        ("count", &old as &dyn std::fmt::Display),
                        ("keep", &KEPT_SNAPSHOTS),
                    ];
                    if confirm_prune {
                        ui.colored_label(WARNING_COLOR, tf("snapshots.confirm_prune", &keep));
                        if ui
                            .add_enabled(
                                !busy && !file_busy,
                                egui::Button::new(t("snapshots.delete")),
                            )
                            .clicked()
                        {
                            actions.push(Action::PruneSnapshots(id.clone()));
                            confirm_prune = false;
                        }
                        if ui.button(t("common.cancel")).clicked() {
                            confirm_prune = false;
                        }
                    } else if ui
                        .add_enabled(!busy && !file_busy, egui::Button::new(t("snapshots.prune")))
                        .on_hover_text(tf("snapshots.prune_hint", &keep))
                        .clicked()
                    {
                        confirm_prune = true;
                    }
                });
            });

        if let Some(window) = &mut self.snapshots_window {
            window.confirm = confirm;
            window.confirm_prune = confirm_prune;
            window.note = note;
            window.editing = editing;
        }
        if !open {
            self.snapshots_window = None;
        }
    }

    /// Reads the snapshot list again (after saving, restoring or deleting).
    pub(crate) fn refresh_snapshots(&mut self) {
        if let Some(window) = &mut self.snapshots_window {
            if let Some(db) = self.config.database(&window.db) {
                window.list = snapshots::list(&self.paths, db);
            }
            window.confirm = None;
            window.confirm_prune = false;
            window.editing = None;
        }
    }
}

#[allow(clippy::too_many_arguments)]
fn row(
    ui: &mut egui::Ui,
    db: &Database,
    snapshot: &Snapshot,
    fits: bool,
    busy: bool,
    file_busy: bool,
    confirm: &mut Option<(String, Confirm)>,
    editing: &mut Option<(String, String)>,
    actions: &mut Vec<Action>,
) {
    ui.vertical(|ui| {
        // A fixed width: a long description wraps instead of squeezing the
        // other columns.
        ui.set_width(250.0);
        let time = snapshots::display_time(snapshot.created);
        if snapshot.note.is_empty() {
            ui.label(RichText::new(&time).strong());
        } else {
            ui.add(egui::Label::new(RichText::new(&snapshot.note).strong()).wrap());
            ui.label(RichText::new(&time).small());
        }
        let mut details = snapshot.name.clone();
        if snapshot.complete {
            details.push_str(&format!("  ·  {}", format_size(snapshot.size)));
        }
        ui.label(RichText::new(details).small().weak());
    });
    let missing = snapshot.missing_variant(db);
    ui.vertical(|ui| {
        ui.set_min_width(130.0);
        ui.style_mut().wrap_mode = Some(egui::TextWrapMode::Extend);
        if db.engine != EngineId::Sqlite {
            if snapshot.version_unknown() {
                ui.colored_label(WARNING_COLOR, t("snapshots.version_unknown"))
                    .on_hover_text(t("snapshots.version_unknown_hint"));
            } else {
                let version = match snapshot.variant(db.engine) {
                    Some(variant) => format!("{} {}", variant.label, snapshot.version),
                    None => snapshot.version.clone(),
                };
                ui.label(tf("snapshots.version", &[("version", &version)]));
            }
        }
        if snapshot.before_reset {
            ui.label(RichText::new(t("snapshots.before_reset")).weak())
                .on_hover_text(t("snapshots.before_reset_hint"));
        }
        if !snapshot.complete {
            ui.colored_label(WARNING_COLOR, t("snapshots.incomplete"))
                .on_hover_text(t("snapshots.incomplete_hint"));
        } else if !fits {
            ui.colored_label(WARNING_COLOR, t("snapshots.other_version"))
                .on_hover_text(t("snapshots.other_version_hint"));
        } else if let Some(variant) = missing {
            ui.colored_label(
                WARNING_COLOR,
                tf("snapshots.other_image", &[("image", &variant.label)]),
            )
            .on_hover_text(tf(
                "snapshots.other_image_hint",
                &[
                    ("image", &variant.label),
                    ("repository", &variant.repository),
                ],
            ));
        }
    });
    ui.horizontal(|ui| {
        if let Some((name, text)) = editing.as_mut().filter(|(name, _)| *name == snapshot.name) {
            let response = ui.add(
                egui::TextEdit::singleline(text)
                    .hint_text(t("snapshots.note_hint"))
                    .char_limit(snapshots::NOTE_MAX)
                    .desired_width(220.0),
            );
            let enter = response.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter));
            if ui.button(t("settings.save")).clicked() || enter {
                actions.push(Action::SetSnapshotNote(
                    db.id.clone(),
                    name.clone(),
                    text.clone(),
                ));
                *editing = None;
            } else if ui.button(t("common.cancel")).clicked()
                || ui.input(|i| i.key_pressed(egui::Key::Escape))
            {
                *editing = None;
            }
            return;
        }
        let pending = confirm
            .as_ref()
            .filter(|(name, _)| *name == snapshot.name)
            .map(|(_, what)| *what);
        match pending {
            Some(what) => {
                let (question, button) = match what {
                    Confirm::Restore => ("snapshots.confirm_restore", "snapshots.restore"),
                    Confirm::Delete => ("snapshots.confirm_delete", "snapshots.delete"),
                };
                match (what, missing) {
                    (Confirm::Restore, Some(variant)) => ui.colored_label(
                        WARNING_COLOR,
                        tf(
                            "snapshots.confirm_restore_other_image",
                            &[("image", &variant.label)],
                        ),
                    ),
                    _ => ui.colored_label(WARNING_COLOR, t(question)),
                };
                if ui
                    .add_enabled(!busy, egui::Button::new(t(button)))
                    .clicked()
                {
                    actions.push(match what {
                        Confirm::Restore => {
                            Action::RestoreSnapshot(db.id.clone(), snapshot.name.clone())
                        }
                        Confirm::Delete => {
                            Action::DeleteSnapshot(db.id.clone(), snapshot.name.clone())
                        }
                    });
                    *confirm = None;
                }
                if ui.button(t("common.cancel")).clicked() {
                    *confirm = None;
                }
            }
            None => {
                let can_restore = snapshot.complete && fits && !busy;
                if ui
                    .add_enabled(can_restore, egui::Button::new(t("snapshots.restore")))
                    .on_hover_text(t("snapshots.restore_hint"))
                    .clicked()
                {
                    *confirm = Some((snapshot.name.clone(), Confirm::Restore));
                }
                if ui
                    .add_enabled(
                        snapshot.complete && !file_busy,
                        egui::Button::new(t("snapshots.export")),
                    )
                    .on_hover_text(t("snapshots.export_hint"))
                    .clicked()
                {
                    actions.push(Action::ExportSnapshot(db.id.clone(), snapshot.name.clone()));
                }
                if ui
                    .button(t("snapshots.describe"))
                    .on_hover_text(t("snapshots.describe_hint"))
                    .clicked()
                {
                    *editing = Some((snapshot.name.clone(), snapshot.note.clone()));
                }
                if ui
                    .add_enabled(!busy, egui::Button::new(t("snapshots.delete")))
                    .clicked()
                {
                    *confirm = Some((snapshot.name.clone(), Confirm::Delete));
                }
            }
        }
    });
}
