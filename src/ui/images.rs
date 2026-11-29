//! The images window: Docker images of the databases and removal of the
//! ones DBDock no longer uses.

use std::collections::BTreeSet;
use std::sync::mpsc::{Receiver, TryRecvError};

use egui::RichText;

use super::theme::WARNING_COLOR;
use crate::app::{Action, DbDockApp};
use crate::docker::images::{self, ImageInfo};
use crate::i18n::{t, tf};
use crate::snapshots::format_size;

/// Results of the background work of the window.
pub enum ImagesEvent {
    Listed(Result<Vec<ImageInfo>, String>),
    /// Images that could not be removed, with the reason.
    Removed {
        removed: usize,
        failed: Vec<(String, String)>,
    },
}

#[derive(Default)]
pub struct ImagesWindow {
    /// `None` while the list is read.
    pub list: Option<Result<Vec<ImageInfo>, String>>,
    /// References ticked for removal.
    pub selected: BTreeSet<String>,
    pub confirm: bool,
    /// Listing or removing runs.
    pub rx: Option<Receiver<ImagesEvent>>,
}

impl DbDockApp {
    pub(crate) fn open_images(&mut self, ctx: &egui::Context) {
        let mut window = ImagesWindow::default();
        let config = self.config.clone();
        window.rx = Some(spawn(ctx, move || {
            ImagesEvent::Listed(images::list(&config))
        }));
        self.images_window = Some(window);
    }

    pub(crate) fn remove_images(&mut self, ctx: &egui::Context, references: Vec<String>) {
        let Some(window) = &mut self.images_window else {
            return;
        };
        if window.rx.is_some() || references.is_empty() {
            return;
        }
        window.confirm = false;
        window.rx = Some(spawn(ctx, move || {
            let failed = images::remove(&references);
            ImagesEvent::Removed {
                removed: references.len() - failed.len(),
                failed,
            }
        }));
    }

    /// Receives the results of the background work.
    pub(crate) fn poll_images(&mut self, ctx: &egui::Context) {
        let Some(window) = &mut self.images_window else {
            return;
        };
        let Some(rx) = &window.rx else {
            return;
        };
        let event = match rx.try_recv() {
            Ok(event) => event,
            Err(TryRecvError::Empty) => return,
            Err(TryRecvError::Disconnected) => {
                window.rx = None;
                return;
            }
        };
        window.rx = None;
        match event {
            ImagesEvent::Listed(list) => {
                // Unused images are ticked: they are what the window is for.
                window.selected = list
                    .as_ref()
                    .map(|l| {
                        l.iter()
                            .filter(|i| i.unused())
                            .map(|i| i.reference.clone())
                            .collect()
                    })
                    .unwrap_or_default();
                window.list = Some(list);
            }
            ImagesEvent::Removed { removed, failed } => {
                if removed > 0 {
                    self.toasts
                        .success(tf("images.removed", &[("count", &removed)]));
                }
                for (reference, error) in failed {
                    self.toasts.error(tf(
                        "images.remove_failed",
                        &[("image", &reference), ("error", &first_line(&error))],
                    ));
                }
                self.refresh_usage();
                self.open_images(ctx);
            }
        }
    }

    pub(crate) fn images_window_ui(&mut self, ctx: &egui::Context, actions: &mut Vec<Action>) {
        let Some(window) = &mut self.images_window else {
            return;
        };
        let mut open = true;
        let working = window.rx.is_some();
        egui::Window::new(t("images.title"))
            .id(egui::Id::unique("images-window"))
            .open(&mut open)
            .collapsible(false)
            .default_width(560.0)
            .show(ctx, |ui| {
                ui.add(egui::Label::new(t("images.intro")).wrap());
                ui.add_space(6.0);
                let list = match &window.list {
                    None => {
                        ui.horizontal(|ui| {
                            ui.spinner();
                            ui.label(t("images.loading"));
                        });
                        return;
                    }
                    Some(Err(error)) => {
                        ui.colored_label(
                            WARNING_COLOR,
                            tf("images.list_failed", &[("error", &first_line(error))]),
                        );
                        return;
                    }
                    Some(Ok(list)) => list,
                };
                if list.is_empty() {
                    ui.label(RichText::new(t("images.empty")).weak());
                    return;
                }
                egui::ScrollArea::vertical()
                    .max_height(340.0)
                    .show(ui, |ui| {
                        egui::Grid::new("images-grid")
                            .num_columns(3)
                            .spacing([16.0, 6.0])
                            .striped(true)
                            .show(ui, |ui| {
                                for image in list {
                                    row(ui, image, &mut window.selected, working);
                                    ui.end_row();
                                }
                            });
                    });
                ui.separator();

                let chosen: Vec<&ImageInfo> = list
                    .iter()
                    .filter(|i| i.unused() && window.selected.contains(&i.reference))
                    .collect();
                let size: u64 = chosen.iter().map(|i| i.size).sum();
                ui.horizontal_wrapped(|ui| {
                    if working {
                        ui.spinner();
                    }
                    if window.confirm {
                        ui.colored_label(
                            WARNING_COLOR,
                            tf("images.confirm", &[("count", &chosen.len())]),
                        );
                        if ui
                            .add_enabled(!working, egui::Button::new(t("images.remove")))
                            .clicked()
                        {
                            actions.push(Action::RemoveImages(
                                chosen.iter().map(|i| i.reference.clone()).collect(),
                            ));
                        }
                        if ui.button(t("common.cancel")).clicked() {
                            window.confirm = false;
                        }
                    } else if ui
                        .add_enabled(
                            !working && !chosen.is_empty(),
                            egui::Button::new(tf(
                                "images.remove_selected",
                                &[("count", &chosen.len()), ("size", &format_size(size))],
                            )),
                        )
                        .on_hover_text(t("images.remove_hint"))
                        .clicked()
                    {
                        window.confirm = true;
                    }
                });
                ui.label(RichText::new(t("images.shared_note")).small().weak());
            });
        if !open {
            self.images_window = None;
        }
    }
}

fn row(ui: &mut egui::Ui, image: &ImageInfo, selected: &mut BTreeSet<String>, working: bool) {
    let unused = image.unused();
    let mut ticked = unused && selected.contains(&image.reference);
    let check = ui.add_enabled(
        unused && !working,
        egui::Checkbox::new(&mut ticked, RichText::new(&image.reference).monospace()),
    );
    if check.changed() {
        if ticked {
            selected.insert(image.reference.clone());
        } else {
            selected.remove(&image.reference);
        }
    }
    ui.label(format_size(image.size));
    if !image.used_by.is_empty() {
        ui.label(tf(
            "images.configured",
            &[("engine", &image.used_by.join(", "))],
        ));
    } else if !unused {
        ui.label(t("images.in_use"))
            .on_hover_text(t("images.in_use_hint"));
    } else {
        ui.label(RichText::new(t("images.unused")).weak());
    }
}

fn spawn(
    ctx: &egui::Context,
    job: impl FnOnce() -> ImagesEvent + Send + 'static,
) -> Receiver<ImagesEvent> {
    let (tx, rx) = std::sync::mpsc::channel();
    let ctx = ctx.clone();
    std::thread::spawn(move || {
        let _ = tx.send(job());
        ctx.request_repaint();
    });
    rx
}

fn first_line(text: &str) -> &str {
    text.lines()
        .find(|l| !l.trim().is_empty())
        .unwrap_or(text)
        .trim()
}
