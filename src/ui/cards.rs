//! The grid of database cards.

use egui::{Color32, CornerRadius, RichText, Stroke, Vec2};

use super::theme::{engine_color, paint_engine_badge, status_color, ERROR_COLOR, WARNING_COLOR};
use crate::app::{Action, DbDockApp};
use crate::config::{Database, View};
use crate::docker::diagnose::Diagnosis;
use crate::docker::status::{engine_diagnosis, EngineStatus};
use crate::docker::worker::OpKind;
use crate::engines::{EngineId, Field};
use crate::i18n::{t, tf};

const MIN_CARD_WIDTH: f32 = 300.0;
/// Inner margins and stroke of the card frame.
const CARD_FRAME: f32 = 30.0;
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
        let size = Vec2::splat(ui.spacing().interact_size.y + 4.0);
        let (rect, response) = ui.allocate_exact_size(size, egui::Sense::click());
        if ui.is_rect_visible(rect) {
            let visuals = ui.style().interact(&response);
            if response.hovered() && ui.is_enabled() {
                ui.painter()
                    .rect_filled(rect, CornerRadius::same(6), visuals.bg_fill);
            }
            let color = if ui.is_enabled() {
                visuals.fg_stroke.color
            } else {
                ui.visuals().weak_text_color().gamma_multiply(0.5)
            };
            let c = rect.center();
            let (w, h) = (rect.width() * 0.12, rect.height() * 0.2);
            let points = match self.0 {
                Arrow::Left => vec![
                    c + Vec2::new(w, -h),
                    c + Vec2::new(-w, 0.0),
                    c + Vec2::new(w, h),
                ],
                Arrow::Right => vec![
                    c + Vec2::new(-w, -h),
                    c + Vec2::new(w, 0.0),
                    c + Vec2::new(-w, h),
                ],
            };
            ui.painter().line(points, Stroke::new(1.8, color));
        }
        response
    }
}

/// Round button with three drawn dots that opens the menu of a database.
/// Drawn, so it does not depend on symbol glyphs in the fonts.
pub(crate) struct DotsButton;

impl egui::Widget for DotsButton {
    fn ui(self, ui: &mut egui::Ui) -> egui::Response {
        let size = Vec2::splat(ui.spacing().interact_size.y + 4.0);
        let (rect, response) = ui.allocate_exact_size(size, egui::Sense::click());
        if ui.is_rect_visible(rect) {
            let visuals = ui.style().interact(&response);
            if response.hovered() || response.has_focus() {
                ui.painter()
                    .rect_filled(rect, CornerRadius::same(6), visuals.bg_fill);
            }
            let gap = rect.height() * 0.2;
            for step in [-1.0, 0.0, 1.0] {
                ui.painter().circle_filled(
                    rect.center() + Vec2::new(0.0, step * gap),
                    1.9,
                    visuals.fg_stroke.color,
                );
            }
        }
        response
    }
}

/// A menu entry; closes the menu when clicked.
pub(crate) fn menu_item(
    ui: &mut egui::Ui,
    enabled: bool,
    label: impl Into<egui::WidgetText>,
) -> bool {
    let clicked = ui
        .add_enabled(enabled, egui::Button::new(label).frame(false))
        .clicked();
    if clicked {
        ui.close();
    }
    clicked
}

/// The main action of a card: filled with the engine colour.
pub(crate) fn primary_button(
    ui: &mut egui::Ui,
    enabled: bool,
    label: &str,
    color: Color32,
) -> egui::Response {
    ui.add_enabled(
        enabled,
        egui::Button::new(RichText::new(label).color(Color32::WHITE).strong())
            .fill(color)
            .min_size(Vec2::new(86.0, 0.0)),
    )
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
                .filter(|db| this.group_filter.as_ref().is_none_or(|g| &db.group == g))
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
        // Groups: show one, start or stop it.
        let groups = self.config.groups();
        if self
            .group_filter
            .as_ref()
            .is_some_and(|g| !groups.contains(g))
        {
            self.group_filter = None;
        }
        if !groups.is_empty() {
            ui.add_space(4.0);
            ui.horizontal_wrapped(|ui| {
                ui.label(RichText::new(t("card.groups")).weak());
                if ui
                    .add(egui::Button::selectable(
                        self.group_filter.is_none(),
                        t("card.group_all"),
                    ))
                    .clicked()
                {
                    self.group_filter = None;
                }
                for group in &groups {
                    let selected = self.group_filter.as_ref() == Some(group);
                    if ui
                        .add(egui::Button::selectable(selected, group.as_str()))
                        .clicked()
                    {
                        self.group_filter = (!selected).then(|| group.clone());
                    }
                }
                if let Some(group) = self.group_filter.clone() {
                    ui.separator();
                    if ui.button(t("card.group_start")).clicked() {
                        actions.push(Action::StartGroup(group.clone(), true));
                    }
                    if ui.button(t("card.group_stop")).clicked() {
                        actions.push(Action::StartGroup(group, false));
                    }
                }
            });
        }
    }

    /// Compact view: one row per database with its status, the main action,
    /// connection, console and the menu.
    fn list(&self, ui: &mut egui::Ui, shown: &[&Database], actions: &mut Vec<Action>) {
        egui::Grid::new("database-list")
            .num_columns(4)
            .striped(true)
            .spacing([16.0, 6.0])
            .min_row_height(34.0)
            .show(ui, |ui| {
                for db in shown {
                    self.list_row(ui, db, actions);
                    ui.end_row();
                }
            });
    }

    fn list_row(&self, ui: &mut egui::Ui, db: &Database, actions: &mut Vec<Action>) {
        ui.horizontal(|ui| {
            if !db.settings.enabled {
                ui.multiply_opacity(0.55);
            }
            small_badge(ui, db.engine);
            ui.label(RichText::new(&db.name).strong());
            ui.label(RichText::new(details(db)).weak());
        });
        ui.horizontal(|ui| self.status_line(ui, db, actions, true));
        let usage = self
            .stats_text(db)
            .or_else(|| self.usage_text(&db.id))
            .unwrap_or_default();
        ui.label(RichText::new(usage).small().weak());
        ui.horizontal(|ui| {
            self.main_actions(ui, db, actions);
            self.menu_button(ui, db, actions);
        });
    }

    /// A card: header with the menu, status, and the most used actions.
    fn card(&self, ui: &mut egui::Ui, db: &Database, width: f32, actions: &mut Vec<Action>) {
        let id = db.engine;
        let accent = engine_color(id);
        let running_op = self.running_op(&db.id);
        // Files dragged over the window: the card under the pointer is where
        // they go (see `take_dropped_files`).
        let dragging = ui.input(|i| !i.raw.hovered_files.is_empty());
        let drop_here = dragging && self.drop_target.borrow().as_deref() == Some(db.id.as_str());
        let stroke = if drop_here {
            Stroke::new(2.5, accent)
        } else {
            Stroke::new(1.0, accent.gamma_multiply(0.5))
        };

        let frame = egui::Frame::group(ui.style())
            .fill(ui.visuals().faint_bg_color)
            .stroke(stroke)
            .corner_radius(CornerRadius::same(10))
            .inner_margin(14.0);
        let shown = frame.show(ui, |ui| {
            ui.vertical(|ui| {
                ui.set_width(width - CARD_FRAME);
                if !db.settings.enabled {
                    ui.multiply_opacity(0.55);
                }

                // Header: badge, name and details, menu.
                ui.horizontal(|ui| {
                    badge(ui, id);
                    ui.vertical(|ui| {
                        ui.label(RichText::new(&db.name).strong().size(16.0));
                        ui.label(RichText::new(details(db)).weak());
                    });
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::TOP), |ui| {
                        self.menu_button(ui, db, actions);
                        // Right to left: later first.
                        let (first, last) = self.edges(&db.id);
                        if ui
                            .add_enabled(!last, ArrowButton(Arrow::Right))
                            .on_hover_text(t("card.move_later"))
                            .clicked()
                        {
                            actions.push(Action::MoveDatabase(db.id.clone(), 1));
                        }
                        if ui
                            .add_enabled(!first, ArrowButton(Arrow::Left))
                            .on_hover_text(t("card.move_earlier"))
                            .clicked()
                        {
                            actions.push(Action::MoveDatabase(db.id.clone(), -1));
                        }
                    });
                });
                ui.add_space(10.0);

                // Status and disk usage.
                ui.horizontal(|ui| {
                    self.status_line(ui, db, actions, false);
                    if let Some(text) = self.usage_text(&db.id) {
                        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                            ui.label(RichText::new(text).small().weak())
                                .on_hover_text(t("card.usage_hint"));
                        });
                    }
                });
                if let Some(text) = self.stats_text(db) {
                    ui.label(RichText::new(text).small().weak())
                        .on_hover_text(t("card.stats_hint"));
                }
                if let Some(pull) = running_op.and_then(|op| op.pull) {
                    ui.add(
                        egui::ProgressBar::new(pull.fraction())
                            .desired_height(6.0)
                            .fill(accent),
                    )
                    .on_hover_text(tf(
                        "card.pull_layers",
                        &[("done", &pull.layers_done), ("count", &pull.layers)],
                    ));
                    if pull.total > 0 {
                        ui.label(
                            RichText::new(tf(
                                "card.pull_bytes",
                                &[
                                    ("current", &crate::snapshots::format_size(pull.current)),
                                    ("total", &crate::snapshots::format_size(pull.total)),
                                ],
                            ))
                            .small()
                            .weak(),
                        );
                    }
                }
                if running_op.is_none() {
                    if let Some(diagnosis) = engine_diagnosis(db, &self.containers) {
                        diagnosis_ui(ui, &db.id, diagnosis, false, actions);
                    }
                }
                if id.engine().amd64_only() && cfg!(target_arch = "aarch64") {
                    ui.colored_label(WARNING_COLOR, emulation_warning());
                }
                ui.add_space(10.0);

                ui.horizontal_wrapped(|ui| self.main_actions(ui, db, actions));
            })
        });
        if dragging {
            let rect = shown.response.rect;
            let over = ui
                .input(|i| i.pointer.hover_pos())
                .is_some_and(|p| rect.contains(p));
            if over {
                *self.drop_target.borrow_mut() = Some(db.id.clone());
            }
        }
    }

    /// Status light and text, or the running operation with its progress.
    /// `compact` shows a problem as a warning sign with the text on hover.
    fn status_line(
        &self,
        ui: &mut egui::Ui,
        db: &Database,
        actions: &mut Vec<Action>,
        compact: bool,
    ) {
        if let Some(op) = self.running_op(&db.id) {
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
            return;
        }
        let status = self.status(&db.id);
        let color = status_color(status, ui.visuals().dark_mode);
        super::dot(ui, color);
        let label = ui.label(RichText::new(status_text(status)).color(color).strong());
        if compact {
            if let Some(diagnosis) = engine_diagnosis(db, &self.containers) {
                label.on_hover_text(&diagnosis.text);
                ui.colored_label(WARNING_COLOR, "⚠")
                    .on_hover_text(&diagnosis.text);
            }
        }
    }

    /// Start or stop (or what the engine needs instead), connection details
    /// and the console.
    fn main_actions(&self, ui: &mut egui::Ui, db: &Database, actions: &mut Vec<Action>) {
        let id = db.engine;
        let key = &db.id;
        let status = self.status(key);
        let busy = self.running_op(key).is_some();
        let can_act = db.settings.enabled && !busy;
        let accent = engine_color(id);

        if !db.settings.enabled {
            if primary_button(ui, !busy, t("card.enable"), accent)
                .on_hover_text(t("card.enable_hint"))
                .clicked()
            {
                actions.push(Action::SetEnabled(key.clone(), true));
            }
        } else if id == EngineId::InterBase
            && (!self.config.interbase_licensed || status == EngineStatus::LicenseRequired)
        {
            if primary_button(ui, !busy, t("card.setup_license"), accent).clicked() {
                actions.push(Action::OpenInterBaseWizard);
            }
        } else if id == EngineId::Sqlite {
            // No server: "start" creates the file once.
            if !status.is_created() {
                if primary_button(ui, can_act, t("card.create_file"), accent).clicked() {
                    actions.push(Action::Op(OpKind::Start, vec![key.clone()]));
                }
            } else if ui.button(t("common.open_folder")).clicked() {
                actions.push(Action::OpenFolder(self.paths.sqlite_dir(key)));
            }
        } else if status.is_up() {
            if ui
                .add_enabled(
                    can_act,
                    egui::Button::new(t("card.stop")).min_size(Vec2::new(86.0, 0.0)),
                )
                .clicked()
            {
                actions.push(Action::Op(OpKind::Stop, vec![key.clone()]));
            }
        } else if primary_button(ui, can_act, t("card.start"), accent).clicked() {
            actions.push(Action::Op(OpKind::Start, vec![key.clone()]));
        }

        if ui.button(t("card.connection")).clicked() {
            actions.push(Action::OpenConnection(key.clone()));
        }
        if id.engine().console_args(db).is_some()
            && ui
                .add_enabled(self.console_ready(db), egui::Button::new(t("card.console")))
                .on_hover_text(t("card.console_hint"))
                .on_disabled_hover_text(t("card.console_hint"))
                .clicked()
        {
            actions.push(Action::OpenConsole(key.clone()));
        }
    }

    /// The ⋮ button and its menu with everything else.
    fn menu_button(&self, ui: &mut egui::Ui, db: &Database, actions: &mut Vec<Action>) {
        let response = ui.add(DotsButton).on_hover_text(t("card.more"));
        egui::Popup::menu(&response).show(|ui| {
            ui.set_min_width(220.0);
            self.db_menu(ui, db, actions);
        });
    }

    fn db_menu(&self, ui: &mut egui::Ui, db: &Database, actions: &mut Vec<Action>) {
        let id = db.engine;
        let key = &db.id;
        let engine = id.engine();
        let status = self.status(key);
        let busy = self.running_op(key).is_some();

        if menu_item(ui, !busy, t("card.settings")) {
            actions.push(Action::OpenSettings(key.clone()));
        }
        if id != EngineId::Sqlite
            && menu_item(
                ui,
                db.settings.enabled && !busy && status.is_created(),
                t("card.restart"),
            )
        {
            actions.push(Action::Op(OpKind::Restart, vec![key.clone()]));
        }
        if menu_item(ui, status.is_created(), t("card.logs")) {
            actions.push(Action::OpenLogs(key.clone()));
        }
        if menu_item(ui, true, t("card.copy_hint")) {
            actions.push(Action::CopyConnection(key.clone()));
        }
        if engine.custom_scripts() {
            ui.menu_button(t("card.scripts"), |ui| {
                // The folder is read only while the menu is open.
                let count = crate::compose::user_scripts(&self.paths, db).len();
                let ext = engine.script_extension();
                ui.set_max_width(320.0);
                ui.add(
                    egui::Label::new(
                        RichText::new(tf("card.scripts_hint", &[("count", &count), ("ext", &ext)]))
                            .weak()
                            .small(),
                    )
                    .wrap(),
                );
                ui.separator();
                if menu_item(ui, true, t("card.scripts_open")) {
                    actions.push(Action::OpenFolder(self.paths.scripts_dir(key)));
                }
                let can_run = !busy && count > 0 && engine.run_scripts_args(db).is_some();
                if menu_item(ui, can_run, t("card.scripts_run")) {
                    actions.push(Action::RunScripts(key.clone()));
                }
            });
        }
        if crate::snapshots::supported(id) && menu_item(ui, !busy, t("card.snapshots")) {
            actions.push(Action::OpenSnapshots(key.clone()));
        }
        if crate::dumps::dump_extension(id).is_some() && menu_item(ui, !busy, t("card.export_dump"))
        {
            actions.push(Action::ExportDump(key.clone()));
        }
        if !crate::dumps::import_extensions(id).is_empty()
            && menu_item(ui, !busy, t("card.import_dump"))
        {
            actions.push(Action::ImportDump(Some(key.clone()), None));
        }
        if crate::dumps::dump_extension(id).is_some() && menu_item(ui, true, t("card.dumps_folder"))
        {
            actions.push(Action::OpenFolder(self.paths.dumps_dir(key)));
        }
        if menu_item(ui, !busy && self.config.can_add(id), t("card.duplicate")) {
            actions.push(Action::DuplicateDatabase(key.clone()));
        }

        ui.separator();
        let mut enabled = db.settings.enabled;
        if ui
            .add_enabled(!busy, egui::Checkbox::new(&mut enabled, t("card.enabled")))
            .on_hover_text(t("card.enabled_hint"))
            .changed()
        {
            actions.push(Action::SetEnabled(key.clone(), enabled));
            ui.close();
        }
        let (first, last) = self.edges(key);
        if menu_item(ui, !first, t("card.move_earlier")) {
            actions.push(Action::MoveDatabase(key.clone(), -1));
        }
        if menu_item(ui, !last, t("card.move_later")) {
            actions.push(Action::MoveDatabase(key.clone(), 1));
        }

        ui.separator();
        if menu_item(
            ui,
            !busy && status.is_created(),
            RichText::new(t("card.reset")).color(ERROR_COLOR),
        ) {
            actions.push(Action::ConfirmReset(key.clone()));
        }
        if menu_item(
            ui,
            !busy,
            RichText::new(t("card.remove")).color(ERROR_COLOR),
        ) {
            actions.push(Action::ConfirmRemove(key.clone()));
        }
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
    let (rect, _) = ui.allocate_exact_size(Vec2::splat(38.0), egui::Sense::hover());
    paint_engine_badge(ui.painter(), rect, id);
}

/// Smaller badge for the list view.
fn small_badge(ui: &mut egui::Ui, id: EngineId) {
    let (rect, _) = ui.allocate_exact_size(Vec2::splat(26.0), egui::Sense::hover());
    paint_engine_badge(ui.painter(), rect, id);
}

/// "PostgreSQL 17  ·  port 5432  ·  starts with DBDock" under the name. The
/// engine is named unless the name says it.
fn details(db: &Database) -> String {
    let (id, settings) = (db.engine, &db.settings);
    let engine = id.engine();
    let mut details = if !db.group.is_empty() {
        format!("{}  ·  ", db.group)
    } else {
        String::new()
    };
    details += &if db.name == id.display_name() {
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
    if !settings.enabled {
        details.push_str(&format!("  ·  {}", t("card.disabled")));
    }
    details
}

/// True if every word of `filter` is in the name, engine, version, id or
/// port of `db` (ignoring case). An empty filter matches everything.
pub fn matches_filter(db: &Database, filter: &str) -> bool {
    let haystack = format!(
        "{} {} {} {} {} {} {}",
        db.name,
        db.group,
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

    /// "CPU 1.2 %  ·  RAM 45 MB / 2.0 GB" of a running server.
    fn stats_text(&self, db: &Database) -> Option<String> {
        use crate::snapshots::format_size;
        let stats = self.stats.get(db.service())?;
        Some(tf(
            "card.stats",
            &[
                ("cpu", &format!("{:.1}", stats.cpu)),
                ("memory", &format_size(stats.memory)),
                ("limit", &format_size(stats.memory_limit)),
            ],
        ))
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
