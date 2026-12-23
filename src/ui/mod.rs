//! Views, cards, windows and styling.

pub mod cards;
pub mod databases;
pub mod docker_missing;
pub mod dumps;
pub mod images;
pub mod interbase;
pub mod licenses;
pub mod ports;
pub mod settings;
pub mod setup;
pub mod snapshots;
pub mod terms;
pub mod theme;
pub mod toasts;
pub mod windows;

use egui::RichText;

use crate::app::{kind_text, Action, DbDockApp};
use crate::config::{Language, Theme};
use crate::docker::DockerCheck;
use crate::i18n::{self, t, tf};
use theme::{ERROR_COLOR, OK_COLOR};

impl DbDockApp {
    pub(crate) fn top_bar(&self, ui: &mut egui::Ui, actions: &mut Vec<Action>) {
        egui::Panel::top("top-bar").show(ui, |ui| {
            ui.add_space(6.0);
            ui.horizontal_wrapped(|ui| {
                ui.label(RichText::new("DBDock").strong().size(20.0));
                ui.separator();

                let ready = self
                    .docker_check
                    .as_ref()
                    .is_some_and(DockerCheck::is_ready);
                if cards::primary_button(
                    ui,
                    ready,
                    &format!("+  {}", t("top.add_database")),
                    theme::ACCENT_COLOR,
                )
                .on_hover_text(t("top.add_database_hint"))
                .clicked()
                {
                    actions.push(Action::OpenAddDatabase);
                }
                ui.add_space(4.0);
                if ui
                    .add_enabled(ready, egui::Button::new(t("top.start_all")))
                    .clicked()
                {
                    actions.push(Action::StartAllEnabled);
                }
                if ui
                    .add_enabled(ready, egui::Button::new(t("top.stop_all")))
                    .clicked()
                {
                    actions.push(Action::StopAll);
                }

                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    // Everything used now and then: folders, images, look.
                    let more = ui.add(cards::DotsButton).on_hover_text(t("top.more"));
                    egui::Popup::menu(&more).show(|ui| {
                        ui.set_min_width(220.0);
                        if cards::menu_item(ui, true, t("top.open_data_folder")) {
                            actions.push(Action::OpenFolder(self.paths.base().to_path_buf()));
                        }
                        if cards::menu_item(ui, ready, t("top.images")) {
                            actions.push(Action::OpenImages);
                        }
                        if cards::menu_item(ui, true, t("top.export_compose")) {
                            actions.push(Action::ExportCompose);
                        }
                        let export_label = match &self.group_filter {
                            Some(group) => tf("top.export_setup_group", &[("group", group)]),
                            None => t("top.export_setup").to_owned(),
                        };
                        if cards::menu_item(ui, !self.config.databases.is_empty(), export_label) {
                            actions.push(Action::ExportSetup);
                        }
                        if cards::menu_item(ui, true, t("top.import_setup")) {
                            actions.push(Action::ImportSetup);
                        }
                        ui.separator();
                        let mut stop = self.config.stop_on_exit;
                        if ui
                            .checkbox(&mut stop, t("footer.stop_on_exit"))
                            .on_hover_text(t("footer.stop_on_exit_hint"))
                            .changed()
                        {
                            actions.push(Action::SetStopOnExit(stop));
                        }
                        if let Some(mut on) = self.start_with_system {
                            if ui
                                .checkbox(&mut on, t("top.start_with_system"))
                                .on_hover_text(t("top.start_with_system_hint"))
                                .changed()
                            {
                                actions.push(Action::SetStartWithSystem(on));
                            }
                        }
                    });
                    // Sun in the dark theme (switch to light), moon in the
                    // light one.
                    let (hint, next) = match self.config.theme {
                        Theme::Dark => (t("top.theme_light"), Theme::Light),
                        Theme::Light => (t("top.theme_dark"), Theme::Dark),
                    };
                    if ui
                        .add(ThemeButton(self.config.theme))
                        .on_hover_text(hint)
                        .clicked()
                    {
                        actions.push(Action::SetTheme(next));
                    }
                    language_switch(ui, actions);
                    ui.separator();
                    docker_indicator(ui, self.docker_check.as_ref());
                });
            });
            ui.add_space(6.0);
        });
    }

    pub(crate) fn output_window_ui(&mut self, ctx: &egui::Context) {
        let Some(op_id) = self.output_window else {
            return;
        };
        let Some(op) = self.operation(op_id) else {
            self.output_window = None;
            return;
        };
        let title = format!("{} {}", kind_text(op.kind), self.db_names(&op.engines));
        let mut open = true;
        egui::Window::new(t("output.title"))
            .id(egui::Id::unique("op-output"))
            .open(&mut open)
            .default_width(640.0)
            .default_height(360.0)
            .show(ctx, |ui| {
                ui.horizontal(|ui| {
                    ui.label(RichText::new(title).strong());
                    match &op.result {
                        None => {
                            ui.spinner();
                        }
                        Some(Ok(())) => {
                            ui.colored_label(OK_COLOR, t("output.done"));
                        }
                        Some(Err(_)) => {
                            ui.colored_label(ERROR_COLOR, t("output.failed"));
                        }
                    }
                    if ui.button(t("common.copy")).clicked() {
                        ui.ctx().copy_text(op.output.join("\n"));
                    }
                });
                ui.separator();
                egui::ScrollArea::both()
                    .stick_to_bottom(true)
                    .auto_shrink([false; 2])
                    .show(ui, |ui| {
                        for line in &op.output {
                            ui.label(RichText::new(line).monospace());
                        }
                        if let Some(Err(e)) = &op.result {
                            ui.colored_label(ERROR_COLOR, RichText::new(e).monospace());
                        }
                    });
            });
        if !open {
            self.output_window = None;
        }
    }
}

/// Theme switch drawn as a sun (in the dark theme) or a moon (in the light
/// one), so it does not depend on emoji fonts.
struct ThemeButton(Theme);

impl egui::Widget for ThemeButton {
    fn ui(self, ui: &mut egui::Ui) -> egui::Response {
        let size = egui::Vec2::splat(ui.spacing().interact_size.y + 4.0);
        let (rect, response) = ui.allocate_exact_size(size, egui::Sense::click());
        if ui.is_rect_visible(rect) {
            let visuals = ui.style().interact(&response);
            let background = if response.hovered() {
                ui.painter()
                    .rect_filled(rect, egui::CornerRadius::same(6), visuals.bg_fill);
                visuals.bg_fill
            } else {
                ui.visuals().panel_fill
            };
            let color = visuals.fg_stroke.color;
            let c = rect.center();
            let painter = ui.painter();
            match self.0 {
                Theme::Dark => {
                    // Sun: a disc and eight rays.
                    let r = rect.height() * 0.16;
                    painter.circle_filled(c, r, color);
                    for i in 0..8 {
                        let angle = i as f32 * std::f32::consts::TAU / 8.0;
                        let dir = egui::Vec2::angled(angle);
                        painter.line_segment(
                            [c + dir * (r + 2.5), c + dir * (r + 5.5)],
                            egui::Stroke::new(1.6, color),
                        );
                    }
                }
                Theme::Light => {
                    // Moon: a disc with an offset disc of the background cut out.
                    let r = rect.height() * 0.28;
                    painter.circle_filled(c, r, color);
                    painter.circle_filled(
                        c + egui::vec2(r * 0.55, -r * 0.45),
                        r * 0.85,
                        background,
                    );
                }
            }
        }
        response
    }
}

/// EN / PL toggle.
fn language_switch(ui: &mut egui::Ui, actions: &mut Vec<Action>) {
    let current = i18n::language();
    for (language, label) in [(Language::Pl, "PL"), (Language::En, "EN")] {
        if ui
            .selectable_label(current == language, label)
            .on_hover_text(t("top.language"))
            .clicked()
            && current != language
        {
            actions.push(Action::SetLanguage(language));
        }
    }
}

fn docker_indicator(ui: &mut egui::Ui, check: Option<&DockerCheck>) {
    match check {
        None => {
            ui.spinner();
            ui.label("Docker");
        }
        Some(DockerCheck::Ready {
            server_version,
            compose_version,
        }) => {
            ui.label(RichText::new("Docker").color(OK_COLOR))
                .on_hover_text(tf(
                    "top.docker_ok",
                    &[("docker", server_version), ("compose", compose_version)],
                ));
            dot(ui, OK_COLOR);
        }
        Some(_) => {
            ui.label(RichText::new("Docker").color(ERROR_COLOR))
                .on_hover_text(t("top.docker_missing"));
            dot(ui, ERROR_COLOR);
        }
    }
}

/// Small filled circle used as a status light (drawn, so it does not depend
/// on emoji fonts).
pub(crate) fn dot(ui: &mut egui::Ui, color: egui::Color32) {
    let size = ui.text_style_height(&egui::TextStyle::Body);
    let (rect, _) = ui.allocate_exact_size(egui::vec2(size * 0.7, size), egui::Sense::hover());
    ui.painter().circle_filled(rect.center(), size * 0.3, color);
}

/// Repository URL from `Cargo.toml`.
const REPOSITORY: &str = env!("CARGO_PKG_REPOSITORY");

impl DbDockApp {
    /// Bottom bar with the version, an update notice and links to the project.
    pub(crate) fn footer(&self, ui: &mut egui::Ui, actions: &mut Vec<Action>) {
        egui::Panel::bottom("footer").show(ui, |ui| {
            ui.add_space(4.0);
            ui.horizontal_wrapped(|ui| {
                ui.label(
                    RichText::new(format!("DBDock v{}", crate::update::CURRENT_VERSION)).strong(),
                );
                if let Some(release) = &self.update {
                    update_badge(ui, release);
                }
                ui.label(RichText::new(tf("footer.by", &[("author", &"Pascold")])).weak());
                ui.separator();
                ui.hyperlink_to(t("footer.github"), REPOSITORY);
                ui.hyperlink_to(t("footer.releases"), format!("{REPOSITORY}/releases"));
                ui.hyperlink_to(
                    t("footer.report_bug"),
                    format!("{REPOSITORY}/issues/new/choose"),
                );
                ui.hyperlink_to(t("footer.discussions"), format!("{REPOSITORY}/discussions"));
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    if ui.link(t("licenses.title")).clicked() {
                        actions.push(Action::OpenLicenses);
                    }
                    ui.label(RichText::new(t("footer.license")).weak());
                    ui.separator();
                    let mut check = self.config.check_updates;
                    if ui
                        .checkbox(&mut check, t("footer.check_updates"))
                        .on_hover_text(t("footer.check_updates_hint"))
                        .changed()
                    {
                        actions.push(Action::SetCheckUpdates(check));
                    }
                });
            });
            ui.add_space(4.0);
        });
    }
}

/// Red exclamation mark and "Outdated" link to the newest release.
fn update_badge(ui: &mut egui::Ui, release: &crate::update::Release) {
    let size = ui.text_style_height(&egui::TextStyle::Body) + 2.0;
    let (rect, badge) = ui.allocate_exact_size(egui::vec2(size, size), egui::Sense::click());
    ui.painter()
        .circle_filled(rect.center(), size / 2.0, ERROR_COLOR);
    ui.painter().text(
        rect.center(),
        egui::Align2::CENTER_CENTER,
        "!",
        egui::FontId::proportional(size * 0.8),
        egui::Color32::WHITE,
    );
    let link = ui.add(
        egui::Label::new(
            RichText::new(t("footer.outdated"))
                .color(ERROR_COLOR)
                .strong(),
        )
        .sense(egui::Sense::click()),
    );
    let hint = tf(
        "footer.update_hint",
        &[
            ("latest", &release.tag),
            ("current", &format!("v{}", crate::update::CURRENT_VERSION)),
        ],
    );
    let response = badge.union(link).on_hover_text(hint);
    if response.hovered() {
        ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
    }
    if response.clicked() {
        ui.ctx().open_url(egui::OpenUrl::new_tab(&release.url));
    }
}
