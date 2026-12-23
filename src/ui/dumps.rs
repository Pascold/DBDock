//! Dumps: writing a database to a file and reading files into databases,
//! also by dropping them on the window.

use std::path::{Path, PathBuf};

use egui::RichText;

use super::theme::{engine_color, ERROR_COLOR, WARNING_COLOR};
use crate::app::{Action, DbDockApp, UpgradeNote};
use crate::compose::ComposeContext;
use crate::config::{Database, DbId};
use crate::docker::worker::OpKind;
use crate::dumps;
use crate::engines::EngineId;
use crate::i18n::{t, tf};

/// Compose file of the old version while data moves to a new one.
pub const PREVIOUS_COMPOSE: &str = "docker-compose.previous.yml";

/// A file waiting to be read into a database.
pub struct ImportWindow {
    pub file: PathBuf,
    /// The chosen database, if any accepts the file.
    pub db: Option<DbId>,
    /// Empty the database first.
    pub clean: bool,
    /// Extensions a PostgreSQL dump creates, read once when the window
    /// opens.
    pub extensions: Vec<String>,
}

pub(crate) use crate::dumps::up_command;

impl DbDockApp {
    /// Asks where to save and writes a dump of `id` there. A stopped server
    /// is started for it.
    pub(crate) fn export_dump(&mut self, id: &str) {
        let Some(db) = self.db(id).cloned() else {
            return;
        };
        let Some(extension) = dumps::dump_extension(db.engine) else {
            return;
        };
        if db.engine == EngineId::Sqlite && !self.status(id).is_created() {
            self.toasts.info(tf("dumps.no_data", &[("name", &db.name)]));
            return;
        }
        let stamp = crate::snapshots::file_stamp(crate::snapshots::now());
        let Some(name) = dumps::dump_file_name(&db, &stamp) else {
            return;
        };
        let mut dialog = rfd::FileDialog::new()
            .set_title(t("dumps.export_title"))
            .set_file_name(name)
            .add_filter(t("dumps.filter"), &[extension]);
        if let Some(dir) =
            directories::UserDirs::new().and_then(|d| d.download_dir().map(Path::to_path_buf))
        {
            dialog = dialog.set_directory(dir);
        }
        let Some(target) = dialog.save_file() else {
            return;
        };
        let file = self.paths.compose_file();
        let Some(mut commands) = dumps::export_commands(&self.paths, &file, &db, &target) else {
            return;
        };
        if db.engine != EngineId::Sqlite {
            commands.insert(0, up_command(&file, &db));
        }
        let message = tf("dumps.exported", &[("path", &target.display())]);
        if let Some(op) = self.begin_op(
            OpKind::ExportDump,
            vec![id.to_owned()],
            None,
            Some(commands),
        ) {
            if let Some(op) = self.operations.iter_mut().find(|o| o.id == op) {
                op.done_message = Some(message);
            }
        }
    }

    /// Opens the import window for `file` (picked now when `None`), with
    /// database `id` chosen when it accepts the file.
    pub(crate) fn ask_import(&mut self, id: Option<DbId>, file: Option<PathBuf>) {
        let file = match file {
            Some(file) => file,
            None => {
                let mut dialog = rfd::FileDialog::new().set_title(t("dumps.import_title"));
                if let Some(engine) = id.as_deref().and_then(|id| self.db(id)).map(|db| db.engine) {
                    dialog = dialog.add_filter(t("dumps.filter"), dumps::import_extensions(engine));
                }
                let Some(file) = dialog.pick_file() else {
                    return;
                };
                file
            }
        };
        let fits = |db: &Database| dumps::accepts(db.engine, &file);
        let db = id.filter(|id| self.db(id).is_some_and(fits)).or_else(|| {
            self.config
                .databases
                .iter()
                .find(|db| fits(db))
                .map(|db| db.id.clone())
        });
        let extensions = if dumps::accepts(EngineId::Postgres, &file) {
            dumps::dump_extensions(&file)
        } else {
            Vec::new()
        };
        self.import_window = Some(ImportWindow {
            file,
            db,
            clean: false,
            extensions,
        });
    }

    /// Reads `file` into `id`, starting its server first.
    pub(crate) fn import_dump(&mut self, id: &str, file: &Path, clean: bool) {
        self.import_window = None;
        let Some(db) = self.db(id).cloned() else {
            return;
        };
        let owner = ComposeContext::for_host(&self.paths).owner;
        let compose = self.paths.compose_file();
        let Some(mut commands) =
            dumps::import_commands(&self.paths, &compose, &db, file, clean, owner)
        else {
            return;
        };
        if db.engine != EngineId::Sqlite {
            commands.insert(0, up_command(&compose, &db));
        }
        let name = file.file_name().map_or_else(
            || file.display().to_string(),
            |n| n.to_string_lossy().into_owned(),
        );
        let message = tf("dumps.imported", &[("file", &name), ("name", &db.name)]);
        if let Some(op) = self.begin_op(
            OpKind::ImportDump,
            vec![id.to_owned()],
            None,
            Some(commands),
        ) {
            if let Some(op) = self.operations.iter_mut().find(|o| o.id == op) {
                op.done_message = Some(message);
            }
            // The output shows what the tools say, errors included.
            self.output_window = Some(op);
        }
    }

    /// Files dropped on the window go to the import window: the first one,
    /// for the card under the pointer when the system tells where that is.
    pub(crate) fn take_dropped_files(&mut self, ctx: &egui::Context, actions: &mut Vec<Action>) {
        let dropped = ctx.input(|i| {
            i.raw
                .dropped_files
                .iter()
                .map(|f| f.path().to_path_buf())
                .find(|p| !p.as_os_str().is_empty())
        });
        if let Some(file) = dropped {
            let target = self.drop_target.borrow().clone();
            actions.push(Action::ImportDump(target, Some(file)));
        }
        if ctx.input(|i| i.raw.hovered_files.is_empty()) {
            *self.drop_target.borrow_mut() = None;
        }
    }

    pub(crate) fn import_window_ui(&mut self, ctx: &egui::Context, actions: &mut Vec<Action>) {
        let Some(mut window) = self.import_window.take() else {
            return;
        };
        let file_name = window
            .file
            .file_name()
            .map_or_else(String::new, |n| n.to_string_lossy().into_owned());
        let candidates: Vec<&Database> = self
            .config
            .databases
            .iter()
            .filter(|db| dumps::accepts(db.engine, &window.file))
            .collect();
        let busy_ids: Vec<DbId> = candidates
            .iter()
            .filter(|db| self.running_op(&db.id).is_some())
            .map(|db| db.id.clone())
            .collect();
        let mut close = false;
        let modal = egui::Modal::new(egui::Id::unique("import-dump")).show(ctx, |ui| {
            ui.set_max_width(460.0);
            ui.heading(t("dumps.import_heading"));
            ui.add_space(4.0);
            ui.label(RichText::new(&file_name).strong());
            ui.add_space(8.0);
            let Some(selected) = window
                .db
                .as_deref()
                .and_then(|id| candidates.iter().find(|db| db.id == id))
                .copied()
            else {
                ui.add(egui::Label::new(t("dumps.no_target")).wrap());
                ui.add(
                    egui::Label::new(RichText::new(t("dumps.unsupported")).weak().small()).wrap(),
                );
                ui.add_space(8.0);
                if ui.button(t("common.cancel")).clicked() {
                    close = true;
                }
                return;
            };
            ui.horizontal(|ui| {
                ui.label(t("dumps.target"));
                egui::ComboBox::from_id_salt("import-target")
                    .selected_text(
                        RichText::new(&selected.name).color(engine_color(selected.engine)),
                    )
                    .show_ui(ui, |ui| {
                        for db in &candidates {
                            let label = format!("{}  ·  {}", db.name, db.engine.display_name());
                            ui.selectable_value(
                                &mut window.db,
                                Some(db.id.clone()),
                                RichText::new(label).color(engine_color(db.engine)),
                            );
                        }
                    });
            });
            ui.add_space(6.0);
            if dumps::replaces_everything(selected.engine, &window.file) {
                ui.colored_label(WARNING_COLOR, t("dumps.replaces"));
            } else {
                ui.checkbox(&mut window.clean, t("dumps.clean"));
                if window.clean {
                    ui.colored_label(ERROR_COLOR, t("dumps.clean_warning"));
                }
            }
            // A dump of PostGIS data into the official image stops at
            // CREATE EXTENSION, after "clean first" emptied the database.
            let missing = (selected.engine == EngineId::Postgres)
                .then(|| dumps::missing_variant(selected, &window.extensions))
                .flatten();
            if let Some(variant) = missing {
                ui.add_space(4.0);
                ui.add(
                    egui::Label::new(
                        RichText::new(tf(
                            "dumps.needs_image",
                            &[
                                ("image", &variant.label),
                                ("repository", &variant.repository),
                            ],
                        ))
                        .color(ERROR_COLOR),
                    )
                    .wrap(),
                );
            }
            ui.add_space(4.0);
            ui.add(egui::Label::new(RichText::new(t("dumps.import_note")).weak().small()).wrap());
            ui.add(egui::Label::new(RichText::new(t("dumps.unsupported")).weak().small()).wrap());
            ui.add_space(10.0);
            ui.horizontal(|ui| {
                let busy = busy_ids.contains(&selected.id);
                if ui
                    .add_enabled(
                        !busy && missing.is_none(),
                        egui::Button::new(t("dumps.import")),
                    )
                    .clicked()
                {
                    let clean =
                        window.clean && !dumps::replaces_everything(selected.engine, &window.file);
                    actions.push(Action::ImportConfirmed(
                        selected.id.clone(),
                        window.file.clone(),
                        clean,
                    ));
                    close = true;
                }
                if ui.button(t("common.cancel")).clicked() {
                    close = true;
                }
            });
        });
        if !close && !modal.should_close() {
            self.import_window = Some(window);
        }
    }
}

impl DbDockApp {
    /// Moves the data of `old` (the database before its version changed in
    /// the settings, which are saved already) to the new version: a snapshot
    /// of the old data when "snapshot before reset" is on, a dump made by the
    /// old version, fresh data for the new one and the dump read into it.
    /// The old version runs from `docker-compose.previous.yml`.
    pub(crate) fn upgrade_with_data(&mut self, old: Database) {
        let id = old.id.clone();
        let Some(new) = self.db(&id).cloned() else {
            return;
        };
        let Some(extension) = dumps::dump_extension(old.engine) else {
            return;
        };
        let ctx = ComposeContext::for_host(&self.paths);
        let mut previous = self.config.clone();
        if let Some(db) = previous.database_mut(&id) {
            *db = old.clone();
        }
        let previous_file = self.paths.base().join(PREVIOUS_COMPOSE);
        if let Err(e) = crate::config::write_private(
            &previous_file,
            crate::compose::generate(&previous, &ctx).as_bytes(),
        ) {
            self.toasts.error(e.to_string());
            return;
        }
        let old_version = crate::docker::status::data_version(&old, &self.containers);
        let old_image = crate::docker::status::data_image(&old, &self.containers);
        let stamp = crate::snapshots::file_stamp(crate::snapshots::now());
        let dir = self.paths.dumps_dir(&id);
        if let Err(e) = std::fs::create_dir_all(&dir) {
            self.toasts.error(tf(
                "app.create_dir_failed",
                &[("path", &dir.display()), ("error", &e)],
            ));
            return;
        }
        let dump = dir.join(format!("upgrade-{stamp}.{extension}"));
        let snapshot = if self.config.snapshot_before_reset {
            match crate::snapshots::prepare(&self.paths, &old, &old_version, &old_image, true) {
                Ok(snapshot) => Some(snapshot),
                Err(e) => {
                    self.toasts.error(tf(
                        "app.create_dir_failed",
                        &[
                            ("path", &self.paths.snapshots_dir(&id).display()),
                            ("error", &e),
                        ],
                    ));
                    return;
                }
            }
        } else {
            None
        };
        let Some(commands) = dumps::upgrade_commands(
            &self.paths,
            &previous_file,
            &old,
            &new,
            &dump,
            snapshot.as_ref(),
            ctx.owner,
        ) else {
            return;
        };

        let message = tf(
            "dumps.upgraded",
            &[
                ("name", &new.name),
                ("version", &new.settings.version),
                ("path", &dump.display()),
            ],
        );
        let old_engine = old.engine.engine();
        let old_version = match old_engine.variant(&old.settings) {
            Some(variant) => format!("{} {}", variant.label, old.settings.version),
            None => old.settings.version.clone(),
        };
        let note = UpgradeNote {
            dump,
            snapshot: snapshot.map(|s| s.name),
            old_version,
        };
        if let Some(op) = self.begin_op(OpKind::Upgrade, vec![id], None, Some(commands)) {
            if let Some(op) = self.operations.iter_mut().find(|o| o.id == op) {
                op.done_message = Some(message);
                op.upgrade = Some(note);
            }
            self.output_window = Some(op);
        }
    }

    /// The error message of a failed "move data" of `id`: whether the old
    /// data is still there and, if not, how to get it back from the
    /// snapshot or the dump.
    pub(crate) fn upgrade_failed(&self, id: &str, note: &UpgradeNote, error: &str) -> String {
        let name = self.db(id).map_or(id, |db| db.name.as_str());
        let snapshot_complete = note.snapshot.as_deref().is_some_and(|name| {
            self.db(id).is_some_and(|db| {
                crate::snapshots::list(&self.paths, db)
                    .iter()
                    .any(|s| s.name == name && s.complete)
            })
        });
        upgrade_failed_text(name, note, snapshot_complete, error)
    }
}

/// See [`DbDockApp::upgrade_failed`]. The old data is deleted only after
/// the dump was copied out, so without a dump it is still there.
fn upgrade_failed_text(
    name: &str,
    note: &UpgradeNote,
    snapshot_complete: bool,
    error: &str,
) -> String {
    let old = note.old_version.as_str();
    let dumped = std::fs::metadata(&note.dump).is_ok_and(|m| m.len() > 0);
    if !dumped {
        return tf(
            "dumps.upgrade_failed_before",
            &[("name", &name), ("error", &error), ("old", &old)],
        );
    }
    let mut text = tf(
        "dumps.upgrade_failed_after",
        &[
            ("name", &name as &dyn std::fmt::Display),
            ("error", &error),
            ("path", &note.dump.display()),
        ],
    );
    text.push(' ');
    text.push_str(
        &match note.snapshot.as_deref().filter(|_| snapshot_complete) {
            Some(snapshot) => tf(
                "dumps.upgrade_restore_snapshot",
                &[("old", &old), ("snapshot", &snapshot)],
            ),
            None => tf("dumps.upgrade_load_dump", &[("old", &old)]),
        },
    );
    text
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn failed_moves_say_where_the_data_is() {
        let dir = tempfile::tempdir().unwrap();
        let dump = dir.path().join("upgrade.sql");
        let note = UpgradeNote {
            dump: dump.clone(),
            snapshot: Some("2026-12-05_10-00-00".into()),
            old_version: "PostGIS 17-3.7".into(),
        };
        // Failed before the dump: the old data is still there.
        let before = upgrade_failed_text("Shop", &note, true, "no space left");
        assert!(before.contains("Shop") && before.contains("no space left"));
        assert!(before.contains("PostGIS 17-3.7"));
        assert!(!before.contains("upgrade.sql"));

        std::fs::write(&dump, "-- dump").unwrap();
        let with_snapshot = upgrade_failed_text("Shop", &note, true, "boom");
        assert!(with_snapshot.contains(&dump.display().to_string()));
        assert!(with_snapshot.contains("2026-12-05_10-00-00"));
        let without = upgrade_failed_text("Shop", &note, false, "boom");
        assert!(!without.contains("2026-12-05_10-00-00"));
        assert!(without.contains("PostGIS 17-3.7"));
        assert_ne!(with_snapshot, without);
    }
}
