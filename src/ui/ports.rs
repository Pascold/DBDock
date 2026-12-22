//! The question shown when databases cannot start because their port is taken.

use egui::RichText;

use crate::app::{Action, DbDockApp};
use crate::config::validate::BusyPort;
use crate::docker::worker::OpKind;
use crate::i18n::{t, tf};

/// Databases that wait for an answer, and what to do with them then.
pub struct PortWindow {
    pub kind: OpKind,
    pub busy: Vec<BusyPort>,
}

impl DbDockApp {
    pub(crate) fn port_window_ui(&mut self, ctx: &egui::Context, actions: &mut Vec<Action>) {
        let config = &self.config;
        let Some(window) = &mut self.port_window else {
            return;
        };
        window.busy.retain(|b| config.database(&b.db).is_some());
        if window.busy.is_empty() {
            self.port_window = None;
            return;
        }
        let mut close = false;
        let modal = egui::Modal::new(egui::Id::unique("busy-ports")).show(ctx, |ui| {
            ui.set_max_width(440.0);
            ui.heading(t("ports.title"));
            ui.add_space(6.0);
            ui.add(egui::Label::new(t("ports.text")).wrap());
            ui.add_space(6.0);
            for busy in &window.busy {
                let name = config
                    .database(&busy.db)
                    .map_or(busy.db.as_str(), |db| db.name.as_str());
                let text = match busy.offer {
                    Some(offer) => tf(
                        "ports.row",
                        &[("name", &name), ("port", &busy.port), ("offer", &offer)],
                    ),
                    None => tf("ports.row_none", &[("name", &name), ("port", &busy.port)]),
                };
                ui.label(RichText::new(text).strong());
            }
            ui.add_space(6.0);
            ui.add(egui::Label::new(RichText::new(t("ports.note")).weak().small()).wrap());
            ui.add_space(10.0);
            ui.horizontal(|ui| {
                let label = match window.busy.as_slice() {
                    [BusyPort {
                        offer: Some(offer), ..
                    }] => tf("ports.use_one", &[("port", offer)]),
                    _ => t("ports.use_all").to_owned(),
                };
                let any = window.busy.iter().any(|b| b.offer.is_some());
                if ui.add_enabled(any, egui::Button::new(label)).clicked() {
                    actions.push(Action::StartOnFreePorts(window.kind, window.busy.clone()));
                    close = true;
                }
                if ui
                    .button(t("ports.anyway"))
                    .on_hover_text(t("ports.anyway_hint"))
                    .clicked()
                {
                    let ids = window.busy.iter().map(|b| b.db.clone()).collect();
                    actions.push(Action::StartAnyway(window.kind, ids));
                    close = true;
                }
                if ui.button(t("common.cancel")).clicked() {
                    close = true;
                }
            });
        });
        if close || modal.should_close() {
            self.port_window = None;
        }
    }
}
