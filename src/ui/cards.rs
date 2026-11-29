//! The grid of database cards.

use egui::{Color32, CornerRadius, RichText, Stroke, Vec2};

use super::theme::{engine_color, engine_monogram, status_color, WARNING_COLOR};
use crate::app::{Action, DbDockApp};
use crate::config::{Database, View};
use crate::docker::diagnose::Diagnosis;
use crate::docker::status::{engine_diagnosis, EngineStatus};
use crate::docker::worker::OpKind;
use crate::engines::{EngineId, Field};
use crate::i18n::{t, tf};

const MIN_CARD_WIDTH: f32 = 300.0;
/// Inner margins and stroke of the card frame.
const CARD_FRAME: f32 = 26.0;
const CARD_SPACING: f32 = 12.0;

/// Direction of an [`ArrowButton`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Arrow {
    Left,
    Right,
}

/// Small button with a drawn chevron. The default fonts have no arrow
/// glyphs, and a drawn shape stays sharp and follows the theme colours.
struct ArrowButton(Arrow);

impl egui::Widget for ArrowButton {
    fn ui(self, ui: &mut egui::Ui) -> egui::Response {
        let size = Vec2::splat(ui.spacing().interact_size.y);
        let (rect, response) = ui.allocate_exact_size(size, egui::Sense::click());
        if ui.is_rect_visible(rect) {
            let visuals = ui.style().interact(&response);
            if response.hovered() && ui.is_enabled() {
                ui.painter()
                    .rect_filled(rect, visuals.corner_radius, visuals.bg_fill);
            }
            let color = if ui.is_enabled() {
                visuals.fg_stroke.color
            } else {
                ui.visuals().weak_text_color().gamma_multiply(0.5)
            };
            let c = rect.center();
            let (w, h) = (rect.width() * 0.14, rect.height() * 0.24);
            let points = match self.0 {
                Arrow::Left => [
                    c + Vec2::new(w, -h),
                    c + Vec2::new(-w, 0.0),
                    c + Vec2::new(w, h),
                ],
                Arrow::Right => [
                    c + Vec2::new(-w, -h),
                    c + Vec2::new(w, 0.0),
                    c + Vec2::new(-w, h),
                ],
            };
            ui.painter().line(points.to_vec(), Stroke::new(1.8, color));
        }
        response
    }
}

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
    pub(crate) fn cards(&mut self, ui: &mut egui::Ui, actions: &mut Vec<Action>) {
        egui::CentralPanel::default().show(ui, |ui| {
            if !self.config.databases.is_empty() {
                self.toolbar(ui, actions);
                ui.add_space(8.0);
            }
            let this = &*self;
            let shown: Vec<&Database> = this
                .config
                .databases
                .iter()
                .filter(|db| matches_filter(db, &this.filter))
                .collect();
            egui::ScrollArea::vertical()
                .auto_shrink([false; 2])
                .show(ui, |ui| {
                    let this = &*this;
                    if let Some(error) = &this.status_error {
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
                    if this.config.databases.is_empty() {
                        ui.add_space(24.0);
                        ui.vertical_centered(|ui| {
                            ui.label(RichText::new(t("card.no_databases")).weak());
                            ui.add_space(6.0);
                            if ui.button(t("top.add_database")).clicked() {
                                actions.push(Action::OpenAddDatabase);
                            }
                        });
                    } else if shown.is_empty() {
                        ui.add_space(24.0);
                        ui.vertical_centered(|ui| {
                            ui.label(
                                RichText::new(tf("card.no_match", &[("filter", &this.filter)]))
                                    .weak(),
                            );
                        });
                    }
                    match this.config.view {
                        View::Cards => {
                            for row in shown.chunks(columns) {
                                ui.horizontal_top(|ui| {
                                    ui.spacing_mut().item_spacing.x = CARD_SPACING;
                                    for db in row {
                                        this.card(ui, db, card_width, actions);
                                    }
                                });
                                ui.add_space(CARD_SPACING);
                            }
                        }
                        View::List => this.list(ui, &shown, actions),
                    }
                });
        });
    }

    /// Filter field and the switch between cards and the list.
    fn toolbar(&mut self, ui: &mut egui::Ui, actions: &mut Vec<Action>) {
        ui.horizontal(|ui| {
            let response = ui.add(
                egui::TextEdit::singleline(&mut self.filter)
                    .hint_text(t("card.filter_hint"))
                    .desired_width(260.0),
            );
            if response.has_focus() && ui.input(|i| i.key_pressed(egui::Key::Escape)) {
                self.filter.clear();
            }
            if !self.filter.is_empty()
                && ui
                    .small_button("×")
                    .on_hover_text(t("card.filter_clear"))
                    .clicked()
            {
                self.filter.clear();
            }
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                let view = self.config.view;
                // Right to left: the list comes first to end up on the right.
                for (option, label) in [
                    (View::List, t("card.view_list")),
                    (View::Cards, t("card.view_cards")),
                ] {
                    if ui
                        .add(egui::Button::selectable(view == option, label))
                        .clicked()
                        && view != option
                    {
                        actions.push(Action::SetView(option));
                    }
                }
            });
        });
    }

    /// Compact view: one row per database with its status and the most used
    /// actions; the rest is in the "…" menu.
    fn list(&self, ui: &mut egui::Ui, shown: &[&Database], actions: &mut Vec<Action>) {
        egui::Grid::new("database-list")
            .num_columns(5)
            .striped(true)
            .spacing([14.0, 8.0])
            .min_row_height(30.0)
            .show(ui, |ui| {
                for db in shown {
                    self.list_row(ui, db, actions);
                    ui.end_row();
                }
            });
    }

    fn list_row(&self, ui: &mut egui::Ui, db: &Database, actions: &mut Vec<Action>) {
        let id = db.engine;
        let key = &db.id;
        let engine = id.engine();
        let settings = &db.settings;
        let status = self.status(key);
        let running_op = self.running_op(key);
        let busy = running_op.is_some();
        let dark = ui.visuals().dark_mode;

        // Enabled switch and badge.
        ui.horizontal(|ui| {
            let mut enabled = settings.enabled;
            if ui
                .add_enabled(!busy, egui::Checkbox::without_text(&mut enabled))
                .on_hover_text(t("card.enabled"))
                .changed()
            {
                actions.push(Action::SetEnabled(key.clone(), enabled));
            }
            small_badge(ui, id);
        });

        // Name and details.
        ui.horizontal(|ui| {
            if !settings.enabled {
                ui.multiply_opacity(0.6);
            }
            ui.label(RichText::new(&db.name).strong());
            ui.label(RichText::new(details(db)).weak());
        });

        // Status, progress or the problem.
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
                let label = ui.label(RichText::new(status_text(status)).color(color));
                if let Some(diagnosis) = engine_diagnosis(db, &self.containers) {
                    label.on_hover_text(&diagnosis.text);
                    ui.colored_label(WARNING_COLOR, "⚠")
                        .on_hover_text(&diagnosis.text);
                }
            }
        });

        // Usage.
        ui.label(
            RichText::new(self.usage_text(key).unwrap_or_default())
                .small()
                .weak(),
        );

        // Main action, connection and the rest in a menu.
        ui.horizontal(|ui| {
            let can_act = settings.enabled && !busy;
            let up = status.is_up();
            if id == EngineId::InterBase
                && (!self.config.interbase_licensed || status == EngineStatus::LicenseRequired)
            {
                if ui
                    .add_enabled(!busy, egui::Button::new(t("card.setup_license")))
                    .clicked()
                {
                    actions.push(Action::OpenInterBaseWizard);
                }
            } else if id == EngineId::Sqlite {
                if ui
                    .add_enabled(
                        can_act && !status.is_created(),
                        egui::Button::new(t("card.create_file")),
                    )
                    .clicked()
                {
                    actions.push(Action::Op(OpKind::Start, vec![key.clone()]));
                }
            } else if up {
                if ui
                    .add_enabled(can_act, egui::Button::new(t("card.stop")))
                    .clicked()
                {
                    actions.push(Action::Op(OpKind::Stop, vec![key.clone()]));
                }
            } else if ui
                .add_enabled(can_act, egui::Button::new(t("card.start")))
                .clicked()
            {
                actions.push(Action::Op(OpKind::Start, vec![key.clone()]));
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
            ui.menu_button("…", |ui| {
                let mut item = |ui: &mut egui::Ui, enabled: bool, label: &str, action: Action| {
                    if ui.add_enabled(enabled, egui::Button::new(label)).clicked() {
                        actions.push(action);
                        ui.close();
                    }
                };
                item(
                    ui,
                    !busy,
                    t("card.settings"),
                    Action::OpenSettings(key.clone()),
                );
                if engine.console_args(db).is_some() {
                    item(
                        ui,
                        self.console_ready(db),
                        t("card.console"),
                        Action::OpenConsole(key.clone()),
                    );
                }
                if id != EngineId::Sqlite {
                    item(
                        ui,
                        settings.enabled && !busy && status.is_created(),
                        t("card.restart"),
                        Action::Op(OpKind::Restart, vec![key.clone()]),
                    );
                }
                item(
                    ui,
                    status.is_created(),
                    t("card.logs"),
                    Action::OpenLogs(key.clone()),
                );
                if id == EngineId::Sqlite {
                    item(
                        ui,
                        true,
                        t("common.open_folder"),
                        Action::OpenFolder(self.paths.sqlite_dir(key)),
                    );
                }
                if engine.custom_scripts() {
                    item(
                        ui,
                        true,
                        t("card.scripts_open"),
                        Action::OpenFolder(self.paths.scripts_dir(key)),
                    );
                    item(
                        ui,
                        !busy && engine.run_scripts_args(db).is_some(),
                        t("card.scripts_run"),
                        Action::RunScripts(key.clone()),
                    );
                }
                if crate::snapshots::supported(id) {
                    item(
                        ui,
                        !busy,
                        t("card.snapshots"),
                        Action::OpenSnapshots(key.clone()),
                    );
                }
                item(
                    ui,
                    !busy && self.config.can_add(id),
                    t("card.duplicate"),
                    Action::DuplicateDatabase(key.clone()),
                );
                ui.separator();
                let (first, last) = self.edges(key);
                item(
                    ui,
                    !first,
                    t("card.move_up"),
                    Action::MoveDatabase(key.clone(), -1),
                );
                item(
                    ui,
                    !last,
                    t("card.move_down"),
                    Action::MoveDatabase(key.clone(), 1),
                );
                ui.separator();
                item(
                    ui,
                    !busy && status.is_created(),
                    t("card.reset"),
                    Action::ConfirmReset(key.clone()),
                );
                item(
                    ui,
                    !busy,
                    t("card.remove"),
                    Action::ConfirmRemove(key.clone()),
                );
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
                        ui.label(RichText::new(details(db)).weak());
                    });
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::TOP), |ui| {
                        let mut enabled = settings.enabled;
                        let toggle = ui
                            .add_enabled(!busy, egui::Checkbox::without_text(&mut enabled))
                            .on_hover_text(t("card.enabled"));
                        if toggle.changed() {
                            actions.push(Action::SetEnabled(key.clone(), enabled));
                        }
                        // Right to left: later first.
                        let (first, last) = self.edges(key);
                        if ui
                            .add_enabled(!last, ArrowButton(Arrow::Right))
                            .on_hover_text(t("card.move_later"))
                            .clicked()
                        {
                            actions.push(Action::MoveDatabase(key.clone(), 1));
                        }
                        if ui
                            .add_enabled(!first, ArrowButton(Arrow::Left))
                            .on_hover_text(t("card.move_earlier"))
                            .clicked()
                        {
                            actions.push(Action::MoveDatabase(key.clone(), -1));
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
                    if engine.console_args(db).is_some()
                        && ui
                            .add_enabled(
                                self.console_ready(db),
                                egui::Button::new(t("card.console")),
                            )
                            .on_hover_text(t("card.console_hint"))
                            .on_disabled_hover_text(t("card.console_hint"))
                            .clicked()
                    {
                        actions.push(Action::OpenConsole(key.clone()));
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
                            !busy && self.config.can_add(id),
                            egui::Button::new(t("card.duplicate")),
                        )
                        .on_hover_text(t("card.duplicate_hint"))
                        .clicked()
                    {
                        actions.push(Action::DuplicateDatabase(key.clone()));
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

/// Smaller badge for the list view.
fn small_badge(ui: &mut egui::Ui, id: EngineId) {
    let (rect, _) = ui.allocate_exact_size(Vec2::splat(24.0), egui::Sense::hover());
    ui.painter()
        .rect_filled(rect, CornerRadius::same(5), engine_color(id));
    ui.painter().text(
        rect.center(),
        egui::Align2::CENTER_CENTER,
        engine_monogram(id),
        egui::FontId::proportional(11.0),
        Color32::WHITE,
    );
}

/// "PostgreSQL 17  ·  port 5432  ·  starts with DBDock" under the name. The
/// engine is named unless the name says it.
fn details(db: &Database) -> String {
    let (id, settings) = (db.engine, &db.settings);
    let engine = id.engine();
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
    if settings.autostart && engine.uses(Field::Autostart) {
        details.push_str(&format!("  ·  {}", t("card.autostart")));
    }
    details
}

/// True if every word of `filter` is in the name, engine, version, id or
/// port of `db` (ignoring case). An empty filter matches everything.
pub fn matches_filter(db: &Database, filter: &str) -> bool {
    let haystack = format!(
        "{} {} {} {} {} {}",
        db.name,
        db.engine.display_name(),
        db.engine.key(),
        db.settings.version,
        db.id,
        db.settings.port
    )
    .to_lowercase();
    filter
        .to_lowercase()
        .split_whitespace()
        .all(|word| haystack.contains(word))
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
    /// True if the console of `db` can open: its server runs (SQLite: the
    /// file exists).
    fn console_ready(&self, db: &Database) -> bool {
        let status = self.status(&db.id);
        if self.running_op(&db.id).is_some() {
            return false;
        }
        match db.engine {
            EngineId::Sqlite => status == EngineStatus::Healthy,
            _ => status.is_up(),
        }
    }

    /// Whether database `id` is the first and the last in the list.
    fn edges(&self, id: &str) -> (bool, bool) {
        let list = &self.config.databases;
        (
            list.first().is_some_and(|db| db.id == id),
            list.last().is_some_and(|db| db.id == id),
        )
    }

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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn filter_matches_name_engine_version_and_port_words() {
        let mut db = Database::new(EngineId::Postgres, "postgres-2", "Sklep Łódź");
        db.settings.version = "13".into();
        db.settings.port = 5433;
        for filter in [
            "",
            "  ",
            "sklep",
            "ŁÓDŹ",
            "postgresql",
            "postgres 13",
            "5433",
        ] {
            assert!(matches_filter(&db, filter), "{filter}");
        }
        for filter in ["mysql", "sklep 17", "5432x"] {
            assert!(!matches_filter(&db, filter), "{filter}");
        }
    }
}
