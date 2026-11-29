//! The grid of database cards.

use egui::{Color32, CornerRadius, RichText, Stroke, Vec2};

use super::theme::{engine_color, engine_monogram, status_color, WARNING_COLOR};
use crate::app::{Action, DbDockApp};
use crate::config::Database;
use crate::docker::diagnose::Diagnosis;
use crate::docker::status::{engine_diagnosis, EngineStatus};
use crate::docker::worker::OpKind;
use crate::engines::{EngineId, Field};
use crate::i18n::{t, tf};

const MIN_CARD_WIDTH: f32 = 300.0;
/// Inner margins and stroke of the card frame.
const CARD_FRAME: f32 = 26.0;
const CARD_SPACING: f32 = 12.0;

pub fn status_text(status: EngineStatus) -> &'static str {
    match status {
        EngineStatus::NotCreated => t("status.not_created"),
        EngineStatus::Stopped => t("status.stopped"),
        EngineStatus::Starting => t("status.starting"),
        EngineStatus::Healthy => t("status.healthy"),
        EngineStatus::Running => t("status.running"),
        EngineStatus::Error => t("status.error"),
        EngineStatus::LicenseRequired => t("status.license_required"),
    }
}

impl DbDockApp {
    pub(crate) fn cards(&self, ui: &mut egui::Ui, actions: &mut Vec<Action>) {
        egui::CentralPanel::default().show(ui, |ui| {
            egui::ScrollArea::vertical()
                .auto_shrink([false; 2])
                .show(ui, |ui| {
                    if let Some(error) = &self.status_error {
                        ui.colored_label(
                            super::theme::WARNING_COLOR,
                            tf("card.status_failed", &[("error", &first_line(error))]),
                        );
                        ui.add_space(6.0);
                    }
                    let available = ui.available_width();
                    let columns = ((available + CARD_SPACING) / (MIN_CARD_WIDTH + CARD_SPACING))
                        .floor()
                        .max(1.0) as usize;
                    // Stretch the cards so the columns fill the width.
                    let card_width = ((available - CARD_SPACING * (columns - 1) as f32)
                        / columns as f32)
                        .floor();
                    if self.config.databases.is_empty() {
                        ui.add_space(24.0);
                        ui.vertical_centered(|ui| {
                            ui.label(RichText::new(t("card.no_databases")).weak());
                            ui.add_space(6.0);
                            if ui.button(t("top.add_database")).clicked() {
                                actions.push(Action::OpenAddDatabase);
                            }
                        });
                    }
                    for row in self.config.databases.chunks(columns) {
                        ui.horizontal_top(|ui| {
                            ui.spacing_mut().item_spacing.x = CARD_SPACING;
                            for db in row {
                                self.card(ui, db, card_width, actions);
                            }
                        });
                        ui.add_space(CARD_SPACING);
                    }
                });
        });
    }

    fn card(&self, ui: &mut egui::Ui, db: &Database, width: f32, actions: &mut Vec<Action>) {
        let id = db.engine;
        let key = &db.id;
        let engine = id.engine();
        let settings = &db.settings;
        let status = self.status(key);
        let running_op = self.running_op(key);
        let busy = running_op.is_some();
        let dark = ui.visuals().dark_mode;
        let accent = engine_color(id);

        let frame = egui::Frame::group(ui.style())
            .fill(ui.visuals().faint_bg_color)
            .stroke(Stroke::new(1.0, accent.gamma_multiply(0.6)))
            .corner_radius(CornerRadius::same(8))
            .inner_margin(12.0);
        frame.show(ui, |ui| {
            ui.vertical(|ui| {
                ui.set_width(width - CARD_FRAME);
                if !settings.enabled {
                    ui.multiply_opacity(0.6);
                }

                // Header: badge, name, enabled switch.
                ui.horizontal(|ui| {
                    badge(ui, id);
                    ui.vertical(|ui| {
                        ui.label(RichText::new(&db.name).strong().size(16.0));
                        // The engine is named here unless the name says it.
                        let mut details = if db.name == id.display_name() {
                            settings.version.clone()
                        } else {
                            format!("{} {}", id.display_name(), settings.version)
                        };
                        if engine.uses(Field::Port) {
                            details.push_str(&format!(
                                "  ·  {}",
                                tf("card.port", &[("port", &settings.port)])
                            ));
                        }
                        if settings.lan_access && engine.uses(Field::LanAccess) {
                            details.push_str(&format!("  ·  {}", t("card.lan")));
                        }
                        ui.label(RichText::new(details).weak());
                    });
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::TOP), |ui| {
                        let mut enabled = settings.enabled;
                        let toggle = ui
                            .add_enabled(!busy, egui::Checkbox::without_text(&mut enabled))
                            .on_hover_text(t("card.enabled"));
                        if toggle.changed() {
                            actions.push(Action::SetEnabled(key.clone(), enabled));
                        }
                    });
                });
                ui.add_space(6.0);

                // Status line.
                ui.horizontal(|ui| {
                    if let Some(op) = running_op {
                        ui.spinner();
                        let label = match op.pull {
                            Some(pull) if pull.extracting => t("card.pull_extracting").to_owned(),
                            Some(pull) => tf(
                                "card.pull_progress",
                                &[("percent", &((pull.fraction() * 100.0) as u32))],
                            ),
                            None => format!("{}…", crate::app::kind_text(op.kind)),
                        };
                        if ui
                            .link(label)
                            .on_hover_text(t("card.show_output"))
                            .clicked()
                        {
                            actions.push(Action::ShowOutput(op.id));
                        }
                    } else {
                        let color = status_color(status, dark);
                        super::dot(ui, color);
                        ui.label(RichText::new(status_text(status)).color(color).strong());
                    }
                    if let Some(text) = self.usage_text(key) {
                        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                            ui.label(RichText::new(text).small().weak())
                                .on_hover_text(t("card.usage_hint"));
                        });
                    }
                });
                if let Some(pull) = running_op.and_then(|op| op.pull) {
                    let text = if pull.total > 0 {
                        tf(
                            "card.pull_bytes",
                            &[
                                ("current", &crate::snapshots::format_size(pull.current)),
                                ("total", &crate::snapshots::format_size(pull.total)),
                            ],
                        )
                    } else {
                        String::new()
                    };
                    ui.add(
                        egui::ProgressBar::new(pull.fraction())
                            .desired_height(6.0)
                            .fill(accent),
                    )
                    .on_hover_text(tf(
                        "card.pull_layers",
                        &[("done", &pull.layers_done), ("count", &pull.layers)],
                    ));
                    if !text.is_empty() {
                        ui.label(RichText::new(text).small().weak());
                    }
                }
                if running_op.is_none() {
                    if let Some(diagnosis) = engine_diagnosis(db, &self.containers) {
                        diagnosis_ui(ui, key, diagnosis, busy, actions);
                    }
                }
                ui.add_space(6.0);

                // Main actions.
                ui.horizontal_wrapped(|ui| {
                    let can_act = settings.enabled && !busy;
                    let up = status.is_up();
                    if id == EngineId::InterBase
                        && (!self.config.interbase_licensed
                            || status == EngineStatus::LicenseRequired)
                    {
                        if ui
                            .add_enabled(!busy, egui::Button::new(t("card.setup_license")))
                            .clicked()
                        {
                            actions.push(Action::OpenInterBaseWizard);
                        }
                        return;
                    }
                    if id == EngineId::Sqlite {
                        // No server: "start" creates the file once.
                        let can_create = can_act && !status.is_created();
                        if ui
                            .add_enabled(can_create, egui::Button::new(t("card.create_file")))
                            .clicked()
                        {
                            actions.push(Action::Op(OpKind::Start, vec![key.clone()]));
                        }
                        if ui.button(t("common.open_folder")).clicked() {
                            actions.push(Action::OpenFolder(self.paths.sqlite_dir(key)));
                        }
                        return;
                    }
                    if ui
                        .add_enabled(can_act && !up, egui::Button::new(t("card.start")))
                        .clicked()
                    {
                        actions.push(Action::Op(OpKind::Start, vec![key.clone()]));
                    }
                    if ui
                        .add_enabled(can_act && up, egui::Button::new(t("card.stop")))
                        .clicked()
                    {
                        actions.push(Action::Op(OpKind::Stop, vec![key.clone()]));
                    }
                    if ui
                        .add_enabled(
                            can_act && status.is_created(),
                            egui::Button::new(t("card.restart")),
                        )
                        .clicked()
                    {
                        actions.push(Action::Op(OpKind::Restart, vec![key.clone()]));
                    }
                });
                if engine.amd64_only() && cfg!(target_arch = "aarch64") {
                    ui.colored_label(super::theme::WARNING_COLOR, emulation_warning());
                }
                ui.horizontal_wrapped(|ui| {
                    if ui
                        .add_enabled(!busy, egui::Button::new(t("card.settings")))
                        .clicked()
                    {
                        actions.push(Action::OpenSettings(key.clone()));
                    }
                    if ui.button(t("card.connection")).clicked() {
                        actions.push(Action::OpenConnection(key.clone()));
                    }
                    if ui
                        .button(t("common.copy"))
                        .on_hover_text(t("card.copy_hint"))
                        .clicked()
                    {
                        actions.push(Action::CopyConnection(key.clone()));
                    }
                    if ui
                        .add_enabled(status.is_created(), egui::Button::new(t("card.logs")))
                        .clicked()
                    {
                        actions.push(Action::OpenLogs(key.clone()));
                    }
                    if engine.custom_scripts() {
                        ui.menu_button(t("card.scripts"), |ui| {
                            // The folder is read only while the menu is open.
                            let count = crate::compose::user_scripts(&self.paths, db).len();
                            let ext = engine.script_extension();
                            ui.label(
                                RichText::new(tf(
                                    "card.scripts_hint",
                                    &[("count", &count), ("ext", &ext)],
                                ))
                                .weak(),
                            );
                            ui.separator();
                            if ui.button(t("card.scripts_open")).clicked() {
                                actions.push(Action::OpenFolder(self.paths.scripts_dir(key)));
                                ui.close();
                            }
                            let can_run =
                                !busy && count > 0 && engine.run_scripts_args(db).is_some();
                            if ui
                                .add_enabled(can_run, egui::Button::new(t("card.scripts_run")))
                                .on_hover_text(t("card.scripts_run_hint"))
                                .clicked()
                            {
                                actions.push(Action::RunScripts(key.clone()));
                                ui.close();
                            }
                        });
                    }
                    if crate::snapshots::supported(id)
                        && ui
                            .add_enabled(!busy, egui::Button::new(t("card.snapshots")))
                            .on_hover_text(t("card.snapshots_hint"))
                            .clicked()
                    {
                        actions.push(Action::OpenSnapshots(key.clone()));
                    }
                    if ui
                        .add_enabled(
                            !busy && status.is_created(),
                            egui::Button::new(t("card.reset")),
                        )
                        .on_hover_text(t("card.reset_hint"))
                        .clicked()
                    {
                        actions.push(Action::ConfirmReset(key.clone()));
                    }
                    if ui
                        .add_enabled(!busy, egui::Button::new(t("card.remove")))
                        .on_hover_text(t("card.remove_hint"))
                        .clicked()
                    {
                        actions.push(Action::ConfirmRemove(key.clone()));
                    }
                });
            })
        });
    }
}

/// Why the engine does not work: the error text (shortened, full text on
/// hover) and, for data of another version, a way out through a reset.
fn diagnosis_ui(
    ui: &mut egui::Ui,
    id: &str,
    diagnosis: &Diagnosis,
    busy: bool,
    actions: &mut Vec<Action>,
) {
    let line = diagnosis.text.lines().next().unwrap_or_default();
    let short: String = if line.chars().count() > 110 {
        format!("{}…", line.chars().take(110).collect::<String>())
    } else {
        line.to_owned()
    };
    ui.add(egui::Label::new(RichText::new(short).small().weak()).wrap())
        .on_hover_text(&diagnosis.text);
    if diagnosis.incompatible_data {
        ui.horizontal_wrapped(|ui| {
            ui.colored_label(WARNING_COLOR, t("card.incompatible_data"));
            if ui
                .add_enabled(!busy, egui::Button::new(t("card.reset")).small())
                .on_hover_text(t("card.reset_hint"))
                .clicked()
            {
                actions.push(Action::ConfirmReset(id.to_owned()));
            }
        });
    }
}

/// Coloured rounded square with the engine monogram.
fn badge(ui: &mut egui::Ui, id: EngineId) {
    let (rect, _) = ui.allocate_exact_size(Vec2::splat(36.0), egui::Sense::hover());
    ui.painter()
        .rect_filled(rect, CornerRadius::same(8), engine_color(id));
    ui.painter().text(
        rect.center(),
        egui::Align2::CENTER_CENTER,
        engine_monogram(id),
        egui::FontId::proportional(15.0),
        Color32::WHITE,
    );
}

fn first_line(text: &str) -> &str {
    text.lines().next().unwrap_or(text)
}

/// Shown on x86-64-only engines when running on an ARM computer.
fn emulation_warning() -> &'static str {
    if cfg!(target_os = "macos") {
        t("card.emulation_mac")
    } else {
        t("card.emulation_other")
    }
}

impl DbDockApp {
    /// "48 MB · 2 snapshots, 110 MB" for the status line of a card.
    fn usage_text(&self, id: &str) -> Option<String> {
        use crate::snapshots::format_size;
        let usage = self.usage.get(id)?;
        let mut parts = Vec::new();
        if let Some(data) = usage.data {
            parts.push(tf("card.usage_data", &[("size", &format_size(data))]));
        }
        if usage.snapshots > 0 {
            parts.push(tf(
                "card.usage_snapshots",
                &[
                    ("count", &usage.snapshots),
                    ("size", &format_size(usage.snapshot_bytes)),
                ],
            ));
        }
        (!parts.is_empty()).then(|| parts.join("  ·  "))
    }
}
