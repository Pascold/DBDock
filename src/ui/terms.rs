//! The question about Microsoft's license terms, shown before SQL Server may
//! start for the first time.

use egui::RichText;

use crate::app::{Action, DbDockApp};
use crate::i18n::t;
use crate::ui::settings::SettingsOutcome;

/// Microsoft's page with the terms of every version and edition. The SQL
/// Server images name it too.
pub const MSSQL_TERMS_URL: &str = "https://aka.ms/useterms";
/// The Developer edition terms linked from the page of the image.
const DEVELOPER_TERMS_URL: &str = "https://go.microsoft.com/fwlink/?linkid=857698";
const PRIVACY_URL: &str = "https://go.microsoft.com/fwlink/?LinkId=521839";

/// What goes on once the user accepts the terms.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Resume {
    Action(Action),
    /// Save the open settings window this way.
    Settings(SettingsOutcome),
    /// Nothing: the user clicks again.
    Nothing,
}

pub struct TermsWindow {
    pub resume: Resume,
    /// Brought to the front, in case DBDock is hidden in the tray.
    pub raised: bool,
}

impl TermsWindow {
    pub fn new(resume: Resume) -> Self {
        Self {
            resume,
            raised: false,
        }
    }
}

impl DbDockApp {
    pub(crate) fn terms_window_ui(&mut self, ctx: &egui::Context, actions: &mut Vec<Action>) {
        if self.terms_window.is_none() {
            return;
        }
        let mut close = false;
        let modal = egui::Modal::new(egui::Id::unique("mssql-terms")).show(ctx, |ui| {
            ui.set_max_width(460.0);
            ui.heading(t("terms.title"));
            ui.add_space(6.0);
            for text in ["terms.text", "terms.developer", "terms.telemetry"] {
                ui.add(egui::Label::new(t(text)).wrap());
                ui.add_space(6.0);
            }
            ui.hyperlink_to(t("terms.link"), MSSQL_TERMS_URL);
            ui.hyperlink_to(t("terms.link_developer"), DEVELOPER_TERMS_URL);
            ui.hyperlink_to(t("terms.link_privacy"), PRIVACY_URL);
            ui.add_space(6.0);
            ui.add(egui::Label::new(RichText::new(t("terms.note")).weak().small()).wrap());
            ui.add_space(10.0);
            ui.horizontal(|ui| {
                if ui.button(t("terms.accept")).clicked() {
                    actions.push(Action::AcceptMssqlTerms);
                }
                if ui.button(t("common.cancel")).clicked() {
                    close = true;
                }
            });
        });
        if close || modal.should_close() {
            self.terms_window = None;
        }
    }
}
