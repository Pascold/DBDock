//! Settings window of one database.

use egui::RichText;

use super::theme::{ERROR_COLOR, WARNING_COLOR};
use crate::config::validate::{self, Issue, Problem, Severity};
use crate::config::{AppConfig, Database, DbId, EngineSettings};
use crate::docker::status::EngineStatus;
use crate::engines::{EngineId, Field};
use crate::i18n::{t, tf};

/// Unsaved edits of one database.
pub struct SettingsDraft {
    pub db: DbId,
    pub engine: EngineId,
    /// Name shown on the card.
    pub name: String,
    /// Group or project, see [`Database::group`].
    pub group: String,
    original_group: String,
    pub settings: EngineSettings,
    /// Name and settings as they were when the window opened.
    original_name: String,
    original: EngineSettings,
    port_text: String,
    /// Memory limit as typed; empty means no limit.
    memory_text: String,
    show_password: bool,
    show_admin_password: bool,
    /// Cached result of the last port probe: (port, free).
    port_probe: Option<(u16, bool)>,
    /// Cached free port offered when the port is taken: (port, offer).
    port_offer: Option<(u16, Option<u16>)>,
    /// After picking an image without a tag of the current major version:
    /// the tag picked instead and why. Shown while that tag is set.
    image_fallback: Option<(String, String)>,
}

/// What the user decided in the settings window this frame.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SettingsOutcome {
    Open,
    Cancel,
    /// Save without touching the container.
    Save,
    /// Save and recreate the container.
    SaveAndRecreate,
    /// Save, delete the data and start fresh.
    SaveAndReset,
    /// Save and move the data to the new version through a dump.
    SaveAndUpgrade,
}

impl SettingsDraft {
    pub fn new(db: &Database) -> Self {
        Self {
            db: db.id.clone(),
            engine: db.engine,
            name: db.name.clone(),
            group: db.group.clone(),
            original_group: db.group.clone(),
            settings: db.settings.clone(),
            original_name: db.name.clone(),
            original: db.settings.clone(),
            port_text: db.settings.port.to_string(),
            memory_text: memory_text(db.settings.memory_mb),
            show_password: false,
            show_admin_password: false,
            port_probe: None,
            port_offer: None,
            image_fallback: None,
        }
    }

    /// The saved port changed from `old` to `new` while the window is open.
    pub fn port_moved(&mut self, old: u16, new: u16) {
        self.original.port = new;
        if self.settings.port == old {
            self.settings.port = new;
            self.port_text = new.to_string();
        }
    }

    fn port_free(&mut self, status: EngineStatus) -> bool {
        let port = self.settings.port;
        // While our own container publishes the saved port, it is busy by
        // definition, so only other ports are probed.
        if status.is_up() && port == self.original.port {
            return true;
        }
        match self.port_probe {
            Some((probed, free)) if probed == port => free,
            _ => {
                let free = validate::is_port_free(port);
                self.port_probe = Some((port, free));
                free
            }
        }
    }

    /// While the port is taken by another database or program, finds the
    /// next free one to offer (probed once per typed port, not every frame).
    fn update_port_offer(&mut self, config: &AppConfig, issues: &[Issue]) {
        let taken = issues.iter().any(|i| {
            i.field == Field::Port
                && matches!(i.problem, Problem::PortConflict(_) | Problem::PortInUse)
        });
        let port = self.settings.port;
        if !taken {
            self.port_offer = None;
        } else if self.port_offer.map(|(p, _)| p) != Some(port) {
            let offer = validate::free_port(config, &self.db, port, validate::is_port_free);
            self.port_offer = Some((port, offer));
        }
    }

    /// Draws the window. `status` is the current engine status.
    pub fn show(
        &mut self,
        ctx: &egui::Context,
        config: &AppConfig,
        status: EngineStatus,
    ) -> SettingsOutcome {
        let id = self.engine;
        let engine = id.engine();
        let free = self.port_free(status);
        let db = config
            .database(&self.db)
            .cloned()
            .unwrap_or_else(|| Database::new(id, self.db.clone(), self.name.clone()));
        let issues = validate::validate_engine(config, &db, &self.settings, |_| free);
        self.update_port_offer(config, &issues);
        let has_errors = issues.iter().any(|i| i.severity() == Severity::Error);
        let name_changed =
            self.name.trim() != self.original_name || self.group.trim() != self.original_group;
        let changed = self.settings != self.original || name_changed;
        let credentials_changed = self.settings.credentials_differ(&self.original);
        // Existing data may not open in another version (always so for a
        // different PostgreSQL major or a downgrade). SQLite keeps a plain
        // file that any version reads.
        let version_changed = id != EngineId::Sqlite
            && !engine.data_compatible(&self.original.version, &self.settings.version);
        // Leaving PostGIS (or another variant with an extension) for an
        // image without it: the dump creates the extension, so moving the
        // data would fail after the old data is gone.
        let lost = engine.lost_variant(&self.original, &self.settings);

        let mut outcome = SettingsOutcome::Open;
        let mut open = true;
        egui::Window::new(tf("settings.title", &[("engine", &self.original_name)]))
            .id(egui::Id::unique(("settings", self.db.as_str())))
            .open(&mut open)
            .collapsible(false)
            .resizable(false)
            .default_width(460.0)
            .anchor(egui::Align2::CENTER_CENTER, [0.0, 0.0])
            .show(ctx, |ui| {
                let max_height = (ctx.content_rect().height() - 170.0).max(200.0);
                egui::ScrollArea::vertical()
                    .max_height(max_height)
                    .auto_shrink([false, true])
                    .show(ui, |ui| {
                        egui::Grid::new("settings-grid")
                            .num_columns(2)
                            .spacing([12.0, 8.0])
                            .show(ui, |ui| {
                                ui.label(t("settings.field.name"));
                                ui.vertical(|ui| {
                                    ui.add(
                                        egui::TextEdit::singleline(&mut self.name)
                                            .hint_text(id.display_name())
                                            .desired_width(220.0),
                                    );
                                    ui.label(
                                        RichText::new(tf(
                                            "settings.engine_id",
                                            &[("engine", &id.display_name()), ("id", &self.db)],
                                        ))
                                        .weak()
                                        .small(),
                                    );
                                });
                                ui.end_row();
                                ui.label(t("settings.field.group"));
                                ui.horizontal(|ui| {
                                    ui.add(
                                        egui::TextEdit::singleline(&mut self.group)
                                            .hint_text(t("settings.group_hint"))
                                            .desired_width(160.0),
                                    );
                                    let groups = config.groups();
                                    if !groups.is_empty() {
                                        egui::ComboBox::from_id_salt("settings-group")
                                            .selected_text(t("settings.suggestions"))
                                            .show_ui(ui, |ui| {
                                                for group in groups {
                                                    ui.selectable_value(
                                                        &mut self.group,
                                                        group.clone(),
                                                        group,
                                                    );
                                                }
                                            });
                                    }
                                });
                                ui.end_row();
                                for &field in engine.fields() {
                                    if !Field::SERVER.contains(&field) {
                                        self.field_row(ui, field, &issues);
                                    }
                                }
                            });
                        let server: Vec<Field> = Field::SERVER
                            .into_iter()
                            .filter(|&f| engine.uses(f))
                            .collect();
                        if !server.is_empty() {
                            ui.add_space(4.0);
                            let s = &self.original;
                            let used = !(s.timezone.is_empty()
                                && s.collation.is_empty()
                                && s.parameters.is_empty());
                            egui::CollapsingHeader::new(t("settings.server"))
                                .id_salt(("settings-server", self.db.as_str()))
                                .default_open(used)
                                .show(ui, |ui| {
                                    egui::Grid::new("settings-server-grid")
                                        .num_columns(2)
                                        .spacing([12.0, 8.0])
                                        .show(ui, |ui| {
                                            for field in server {
                                                self.field_row(ui, field, &issues);
                                            }
                                        });
                                });
                        }

                        ui.add_space(8.0);
                        ui.label(RichText::new(t("settings.recreate_note")).weak());
                        if credentials_changed && status.is_created() {
                            ui.add_space(4.0);
                            ui.colored_label(WARNING_COLOR, t("settings.reset_warning"));
                        }
                        if version_changed && status.is_created() {
                            ui.add_space(4.0);
                            ui.colored_label(WARNING_COLOR, t("settings.version_warning"));
                        }
                        if let Some(variant) = lost.filter(|_| status.is_created()) {
                            ui.add_space(4.0);
                            let key = if version_changed {
                                "settings.variant_lost_move"
                            } else {
                                "settings.variant_lost"
                            };
                            ui.add(
                                egui::Label::new(
                                    RichText::new(tf(key, &[("image", &variant.label)]))
                                        .color(WARNING_COLOR),
                                )
                                .wrap(),
                            );
                        }
                        ui.label(RichText::new(t("settings.plain_text")).weak().small());
                    });

                ui.separator();
                ui.horizontal_wrapped(|ui| {
                    if ui.button(t("settings.restore_defaults")).clicked() {
                        // The port stays: another database may use the default.
                        let previous = self.settings.clone();
                        self.settings = engine.default_settings();
                        self.settings.enabled = previous.enabled;
                        self.settings.port = previous.port;
                        self.settings.autostart = previous.autostart;
                        self.port_text = self.settings.port.to_string();
                        self.memory_text = memory_text(self.settings.memory_mb);
                    }
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        let can_save = changed && !has_errors;
                        if status.is_created() {
                            if version_changed
                                && crate::dumps::dump_extension(id).is_some()
                                && ui
                                    .add_enabled(
                                        can_save && lost.is_none(),
                                        egui::Button::new(t("settings.apply_upgrade")),
                                    )
                                    .on_hover_text(t("settings.apply_upgrade_hint"))
                                    .on_disabled_hover_text(match lost {
                                        Some(variant) => tf(
                                            "settings.apply_upgrade_lost",
                                            &[("image", &variant.label)],
                                        ),
                                        None => t("settings.apply_upgrade_hint").to_owned(),
                                    })
                                    .clicked()
                            {
                                outcome = SettingsOutcome::SaveAndUpgrade;
                            }
                            if (credentials_changed || version_changed)
                                && ui
                                    .add_enabled(
                                        can_save,
                                        egui::Button::new(t("settings.apply_reset")),
                                    )
                                    .on_hover_text(t("settings.apply_reset_hint"))
                                    .clicked()
                            {
                                outcome = SettingsOutcome::SaveAndReset;
                            }
                            if ui
                                .add_enabled(
                                    can_save,
                                    egui::Button::new(t("settings.apply_restart")),
                                )
                                .clicked()
                            {
                                outcome = SettingsOutcome::SaveAndRecreate;
                            }
                        }
                        if ui
                            .add_enabled(can_save, egui::Button::new(t("settings.save")))
                            .clicked()
                        {
                            outcome = SettingsOutcome::Save;
                        }
                        if ui.button(t("common.cancel")).clicked() {
                            outcome = SettingsOutcome::Cancel;
                        }
                    });
                });
            });
        if !open {
            outcome = SettingsOutcome::Cancel;
        }
        outcome
    }

    fn field_row(&mut self, ui: &mut egui::Ui, field: Field, issues: &[Issue]) {
        let id = self.engine;
        ui.label(field_label(id, field));
        ui.vertical(|ui| {
            match field {
                Field::Version => {
                    ui.horizontal(|ui| {
                        ui.add(
                            egui::TextEdit::singleline(&mut self.settings.version)
                                .desired_width(160.0),
                        );
                        egui::ComboBox::from_id_salt("version-suggestions")
                            .selected_text(t("settings.suggestions"))
                            .show_ui(ui, |ui| {
                                let official = id.engine().variant(&self.settings).is_none();
                                for &tag in id.engine().tag_suggestions(&self.settings) {
                                    if official && id.engine().is_eol(tag) {
                                        let label = format!("{tag}   {}", t("settings.eol"));
                                        ui.selectable_value(
                                            &mut self.settings.version,
                                            tag.to_owned(),
                                            label,
                                        )
                                        .on_hover_text(t("settings.eol_hint"));
                                    } else {
                                        ui.selectable_value(
                                            &mut self.settings.version,
                                            tag.to_owned(),
                                            tag,
                                        );
                                    }
                                }
                            });
                        if id.engine().variant(&self.settings).is_none()
                            && id.engine().is_eol(&self.settings.version)
                        {
                            ui.label(RichText::new(t("settings.eol")).color(WARNING_COLOR))
                                .on_hover_text(t("settings.eol_hint"));
                        }
                    });
                    ui.label(
                        RichText::new(tf(
                            "settings.image",
                            &[("image", &id.engine().image(&self.settings))],
                        ))
                        .weak()
                        .small(),
                    );
                }
                Field::Port => {
                    ui.horizontal(|ui| {
                        let response = ui.add(
                            egui::TextEdit::singleline(&mut self.port_text).desired_width(80.0),
                        );
                        if response.changed() {
                            self.settings.port = self.port_text.trim().parse().unwrap_or(0);
                        }
                        if let Some((_, Some(offer))) = self.port_offer {
                            if ui
                                .button(tf("settings.use_port", &[("port", &offer)]))
                                .on_hover_text(t("settings.use_port_hint"))
                                .clicked()
                            {
                                self.settings.port = offer;
                                self.port_text = offer.to_string();
                            }
                        }
                    });
                }
                Field::Database => {
                    ui.add(
                        egui::TextEdit::singleline(&mut self.settings.database)
                            .desired_width(220.0),
                    );
                }
                Field::User => {
                    ui.add(
                        egui::TextEdit::singleline(&mut self.settings.user).desired_width(220.0),
                    );
                }
                Field::Password => {
                    password_input(ui, &mut self.settings.password, &mut self.show_password);
                }
                Field::AdminPassword => {
                    password_input(
                        ui,
                        &mut self.settings.admin_password,
                        &mut self.show_admin_password,
                    );
                }
                Field::Seed => {
                    ui.checkbox(&mut self.settings.seed, t("settings.seed_label"));
                }
                Field::Memory => {
                    ui.horizontal(|ui| {
                        let response = ui.add(
                            egui::TextEdit::singleline(&mut self.memory_text)
                                .hint_text(t("settings.memory_none"))
                                .desired_width(80.0),
                        );
                        if response.changed() {
                            // Unreadable text counts as too low, so it shows an error.
                            let text = self.memory_text.trim();
                            self.settings.memory_mb = if text.is_empty() {
                                0
                            } else {
                                text.parse().unwrap_or(1)
                            };
                        }
                        ui.label("MB");
                    });
                    ui.label(RichText::new(t("settings.memory_hint")).weak().small());
                }
                Field::Image => self.image_row(ui),
                Field::Timezone => {
                    ui.horizontal(|ui| {
                        ui.add(
                            egui::TextEdit::singleline(&mut self.settings.timezone)
                                .hint_text("UTC")
                                .desired_width(160.0),
                        );
                        suggestions(
                            ui,
                            "timezone-suggestions",
                            &mut self.settings.timezone,
                            &crate::engines::TIMEZONE_SUGGESTIONS,
                        );
                    });
                    ui.label(RichText::new(t("settings.timezone_hint")).weak().small());
                }
                Field::Collation => {
                    ui.horizontal(|ui| {
                        ui.add(
                            egui::TextEdit::singleline(&mut self.settings.collation)
                                .hint_text(t("settings.image_default"))
                                .desired_width(220.0),
                        );
                        suggestions(
                            ui,
                            "collation-suggestions",
                            &mut self.settings.collation,
                            id.engine().collation_suggestions(),
                        );
                    });
                    let hint = if id == EngineId::Postgres {
                        "settings.collation_hint_postgres"
                    } else {
                        "settings.collation_hint"
                    };
                    ui.add(egui::Label::new(RichText::new(t(hint)).weak().small()).wrap());
                }
                Field::Parameters => {
                    ui.add(
                        egui::TextEdit::multiline(&mut self.settings.parameters)
                            .hint_text(id.engine().parameters_example())
                            .desired_rows(3)
                            .desired_width(280.0)
                            .font(egui::TextStyle::Monospace),
                    );
                    ui.label(RichText::new(t("settings.parameters_hint")).weak().small());
                }
                Field::Autostart => {
                    ui.checkbox(&mut self.settings.autostart, t("settings.autostart_label"))
                        .on_hover_text(t("settings.autostart_hint"));
                }
                Field::LanAccess => {
                    ui.checkbox(&mut self.settings.lan_access, t("settings.lan_label"));
                    if self.settings.lan_access {
                        ui.add(
                            egui::Label::new(
                                RichText::new(t("settings.lan_warning")).color(WARNING_COLOR),
                            )
                            .wrap(),
                        );
                        if id == EngineId::InterBase {
                            ui.add(
                                egui::Label::new(
                                    RichText::new(t("settings.lan_interbase")).color(WARNING_COLOR),
                                )
                                .wrap(),
                            );
                        }
                    }
                }
            }
            for issue in issues.iter().filter(|i| i.field == field) {
                let color = match issue.severity() {
                    Severity::Error => ERROR_COLOR,
                    Severity::Warning => WARNING_COLOR,
                };
                ui.colored_label(color, issue_text(issue));
            }
        });
        ui.end_row();
    }
}

impl SettingsDraft {
    /// The image: the official one, a variant (PostGIS, pgvector, …) or any
    /// repository the user types.
    fn image_row(&mut self, ui: &mut egui::Ui) {
        let engine = self.engine.engine();
        ui.horizontal(|ui| {
            ui.add(
                egui::TextEdit::singleline(&mut self.settings.image)
                    .hint_text(engine.repository())
                    .desired_width(200.0),
            );
            let mut picked = None;
            egui::ComboBox::from_id_salt("image-suggestions")
                .selected_text(t("settings.suggestions"))
                .show_ui(ui, |ui| {
                    let current = self.settings.image.trim().to_owned();
                    let official = format!(
                        "{}  ({})",
                        t("settings.image_official"),
                        engine.repository()
                    );
                    if ui.selectable_label(current.is_empty(), official).clicked() {
                        picked = Some(String::new());
                    }
                    for variant in engine.variants() {
                        let label = format!("{}  ({})", variant.label, variant.repository);
                        if ui
                            .selectable_label(current == variant.repository, label)
                            .clicked()
                        {
                            picked = Some(variant.repository.to_owned());
                        }
                    }
                });
            if let Some(image) = picked {
                self.switch_image(image);
            }
        });
        let note = match engine.variant(&self.settings) {
            Some(variant) => variant.label.to_owned(),
            None if self.settings.image.trim().is_empty() => {
                t("settings.image_official").to_owned()
            }
            None => t("settings.image_custom").to_owned(),
        };
        ui.label(RichText::new(note).weak().small());
        if let Some((tag, text)) = &self.image_fallback {
            if self.settings.version.trim() == tag {
                ui.add(egui::Label::new(RichText::new(text).color(WARNING_COLOR)).wrap());
            }
        }
    }

    /// Switches to another image and to a tag of it, keeping the major
    /// version where the new image has one.
    fn switch_image(&mut self, image: String) {
        let engine = self.engine.engine();
        let previous = self.settings.version.trim().to_owned();
        self.settings.image = image;
        self.image_fallback = None;
        let tags = engine.tag_suggestions(&self.settings);
        if tags.contains(&previous.as_str()) {
            return;
        }
        let major = if self.engine == EngineId::Postgres {
            crate::engines::postgres::major_version(&previous)
        } else {
            None
        };
        let same_major = tags
            .iter()
            .find(|tag| major.is_some() && crate::engines::postgres::major_version(tag) == major);
        if let Some(tag) = same_major.or(tags.first()) {
            self.settings.version = (*tag).to_owned();
            // The image has no tag of this major version (TimescaleDB
            // before it supports a new PostgreSQL): say so, not only that
            // the version changes.
            if let (None, Some(major)) = (same_major, major) {
                let image = match engine.variant(&self.settings) {
                    Some(variant) => variant.label.to_owned(),
                    None => engine.image_repository(&self.settings),
                };
                let text = tf(
                    "settings.image_no_major",
                    &[
                        ("image", &image as &dyn std::fmt::Display),
                        ("major", &major),
                        ("tag", tag),
                    ],
                );
                self.image_fallback = Some(((*tag).to_owned(), text));
            }
        }
    }
}

/// A "Suggestions" menu that fills `value`.
fn suggestions(ui: &mut egui::Ui, salt: &str, value: &mut String, items: &[&str]) {
    if items.is_empty() {
        return;
    }
    egui::ComboBox::from_id_salt(salt)
        .selected_text(t("settings.suggestions"))
        .show_ui(ui, |ui| {
            for &item in items {
                ui.selectable_value(value, item.to_owned(), item);
            }
        });
}

fn password_input(ui: &mut egui::Ui, value: &mut String, show: &mut bool) {
    ui.horizontal(|ui| {
        ui.add(
            egui::TextEdit::singleline(value)
                .password(!*show)
                .desired_width(180.0),
        );
        let label = if *show {
            t("settings.hide")
        } else {
            t("settings.show")
        };
        if ui.button(label).clicked() {
            *show = !*show;
        }
    });
}

fn field_label(id: EngineId, field: Field) -> String {
    match field {
        Field::Version => t("settings.field.version").into(),
        Field::Port => t("settings.field.port").into(),
        Field::Database if id == EngineId::Sqlite => t("settings.field.file_name").into(),
        Field::Database => t("settings.field.database").into(),
        Field::User => t("settings.field.user").into(),
        Field::Password => t("settings.field.password").into(),
        Field::AdminPassword => tf(
            "settings.field.admin_password",
            &[("user", &id.engine().admin_user().unwrap_or("admin"))],
        ),
        Field::Seed => t("settings.field.seed").into(),
        Field::LanAccess => t("settings.field.lan").into(),
        Field::Autostart => t("settings.field.autostart").into(),
        Field::Memory => t("settings.field.memory").into(),
        Field::Image => t("settings.field.image").into(),
        Field::Timezone => t("settings.field.timezone").into(),
        Field::Collation => t("settings.field.collation").into(),
        Field::Parameters => t("settings.field.parameters").into(),
    }
}

/// Human readable description of a validation issue.
pub fn issue_text(issue: &Issue) -> String {
    match &issue.problem {
        Problem::Empty => t("issue.empty").into(),
        Problem::InvalidPort => t("issue.invalid_port").into(),
        Problem::PortConflict(other) => tf("issue.port_conflict", &[("engine", other)]),
        Problem::PortInUse => t("issue.port_in_use").into(),
        Problem::WeakMssqlPassword => t("issue.weak_mssql_password").into(),
        Problem::UnsupportedCharacters => t("issue.unsupported_characters").into(),
        Problem::InvalidIdentifier => t("issue.invalid_identifier").into(),
        Problem::InvalidFileName => t("issue.invalid_file_name").into(),
        Problem::InvalidTag => t("issue.invalid_tag").into(),
        Problem::ReservedUser => t("issue.reserved_user").into(),
        Problem::MemoryTooLow(min) => tf("issue.memory_too_low", &[("min", min)]),
        Problem::InvalidImage => t("issue.invalid_image").into(),
        Problem::InvalidValue => t("issue.invalid_value").into(),
        Problem::InvalidParameter(name) => tf("issue.invalid_parameter", &[("name", name)]),
        Problem::NeedsVersion(version) => tf("issue.needs_version", &[("version", version)]),
    }
}

/// The memory field shows nothing for "no limit".
fn memory_text(memory_mb: u32) -> String {
    if memory_mb == 0 {
        String::new()
    } else {
        memory_mb.to_string()
    }
}
