//! Application state and the glue between the UI and the Docker worker.

use std::collections::BTreeMap;
use std::path::PathBuf;
use std::time::{Duration, Instant};

use crate::compose::{self, ComposeContext};
use crate::config::validate::{self, Severity};
use crate::config::{AppConfig, Database, DbId, Language, Theme};
use crate::docker::status::{engine_status, holds_own_port, ContainerState, EngineStatus};
use crate::docker::worker::{Docker, Event, OpId, OpKind};
use crate::docker::DockerCheck;
use crate::engines::EngineId;
use crate::i18n::{self, t, tf};
use crate::paths::AppPaths;
use crate::ui::settings::{issue_text, SettingsDraft, SettingsOutcome};
use crate::ui::terms::{Resume, TermsWindow};
use crate::ui::toasts::Toasts;
use crate::ui::windows::LogsWindow;
use crate::update::{self, Release};

/// How many finished operations are remembered for the output window.
const KEPT_OPERATIONS: usize = 20;
/// How often CPU and memory are read.
const STATS_INTERVAL: Duration = Duration::from_secs(5);
/// How often DBDock asks GitHub for a new release while it stays open.
const UPDATE_INTERVAL: Duration = Duration::from_secs(24 * 60 * 60);
/// How often the disk usage shown on the cards is read again.
const USAGE_INTERVAL: Duration = Duration::from_secs(60);
/// "Delete old snapshots" keeps this many of the newest.
pub(crate) const KEPT_SNAPSHOTS: usize = 3;

/// Result of an export or import, which run on a background thread.
pub(crate) enum FileJob {
    Exported(PathBuf),
    Imported(DbId),
    Failed(String),
}

/// A Docker operation started from the UI.
pub struct Operation {
    pub id: OpId,
    pub kind: OpKind,
    /// Databases it works on; empty means all (Stop all).
    pub engines: Vec<DbId>,
    pub output: Vec<String>,
    /// `None` while running.
    pub result: Option<Result<(), String>>,
    /// Database to disable once the operation succeeds.
    pub disable_after: Option<DbId>,
    /// Database to remove from the list once the operation succeeds, and
    /// whether its scripts and snapshots go too.
    pub remove_after: Option<(DbId, bool)>,
    /// Operations to start, one after the other, on the same engines once
    /// this one succeeds.
    pub then: Vec<OpKind>,
    /// Download progress while the operation pulls images.
    pub pull: Option<crate::docker::progress::PullProgress>,
    /// Replaces the usual success message (says where a dump went).
    pub done_message: Option<String>,
    /// Where the data is if a "move data" fails, for the error message.
    pub upgrade: Option<UpgradeNote>,
}

/// What a "move data" leaves behind: the dump of the old version and the
/// snapshot taken before it (its folder name).
pub struct UpgradeNote {
    pub dump: PathBuf,
    pub snapshot: Option<String>,
    /// Version and image the data came from ("PostGIS 17-3.7").
    pub old_version: String,
}

impl Operation {
    pub fn is_running(&self) -> bool {
        self.result.is_none()
    }

    pub fn affects(&self, id: &str) -> bool {
        self.engines.is_empty() || self.engines.iter().any(|e| e == id)
    }
}

/// Something the user asked for while the UI was drawn. Applied after the
/// frame's UI code so drawing only needs shared access to the state.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Action {
    Op(OpKind, Vec<DbId>),
    /// Switch these databases to the offered free ports, then start them.
    StartOnFreePorts(OpKind, Vec<validate::BusyPort>),
    /// Start although their ports look taken.
    StartAnyway(OpKind, Vec<DbId>),
    StartAllEnabled,
    StopAll,
    SetEnabled(DbId, bool),
    ShowOutput(OpId),
    OpenSettings(DbId),
    OpenConnection(DbId),
    OpenLogs(DbId),
    /// Run the user's scripts on the existing database.
    RunScripts(DbId),
    OpenSnapshots(DbId),
    /// Save a snapshot with this description (may be empty).
    SaveSnapshot(DbId, String),
    /// Change the description of a snapshot: database, snapshot, text.
    SetSnapshotNote(DbId, String, String),
    /// Engine and snapshot name.
    RestoreSnapshot(DbId, String),
    DeleteSnapshot(DbId, String),
    ExportSnapshot(DbId, String),
    /// Pick an exported snapshot and add it to this database.
    ImportSnapshot(DbId),
    /// Delete all but the newest snapshots.
    PruneSnapshots(DbId),
    /// Copy text to the clipboard.
    Copy(String),
    /// Copy the main connection string of an engine.
    CopyConnection(DbId),
    /// Ask before deleting data.
    ConfirmReset(DbId),
    ResetConfirmed(DbId),
    OpenFolder(PathBuf),
    ExportCompose,
    OpenInterBaseWizard,
    /// Run a command in a new terminal window.
    OpenTerminal(String),
    InterBaseLicensed,
    /// The user accepts Microsoft's license terms for SQL Server.
    AcceptMssqlTerms,
    RecheckDocker,
    SetTheme(Theme),
    SetView(crate::config::View),
    SetLanguage(Language),
    SetCheckUpdates(bool),
    SetSnapshotBeforeReset(bool),
    /// Open the window of the Docker images of the databases.
    OpenImages,
    /// Remove these images (`postgres:16`).
    RemoveImages(Vec<String>),
    /// Open the licenses of DBDock and the libraries in it.
    OpenLicenses,
    /// Open the window to add a database.
    OpenAddDatabase,
    /// Add a database of this engine (with the given version and name).
    AddDatabase(EngineId, String, String, String),
    /// Ask before removing a database.
    ConfirmRemove(DbId),
    /// Remove a database; with `true` also its data, scripts and snapshots.
    RemoveDatabase(DbId, bool),
    /// A new database with the settings and a copy of the data of this one.
    DuplicateDatabase(DbId),
    /// Move a database one place earlier (-1) or later (1).
    MoveDatabase(DbId, isize),
    /// Open the command-line client of a database in a terminal.
    OpenConsole(DbId),
    /// Write a dump of a database to a file the user picks.
    ExportDump(DbId),
    /// Pick a file (or take this one) and ask before reading it into the
    /// database (`None`: the user picks the database).
    ImportDump(Option<DbId>, Option<PathBuf>),
    /// Read the file into the database; `true` empties it first.
    ImportConfirmed(DbId, PathBuf, bool),
    SetStopOnExit(bool),
    /// Start DBDock with the system (hidden in the tray).
    SetStartWithSystem(bool),
    /// Start (`true`) or stop the enabled databases of a group.
    StartGroup(String, bool),
    /// Save the databases (of the shown group) to a setup file.
    ExportSetup,
    /// Pick a setup file and show its databases.
    ImportSetup,
    /// Add the ticked databases of the setup window.
    AddSetup,
}

pub struct DbDockApp {
    pub(crate) paths: AppPaths,
    pub(crate) config: AppConfig,
    /// Why `config.toml` could be neither read nor set aside. It is then not
    /// written either, or the defaults would replace the user's databases.
    config_unread: Option<String>,
    pub(crate) docker: Docker,
    /// `None` while the check runs.
    pub(crate) docker_check: Option<DockerCheck>,
    pub(crate) containers: Vec<ContainerState>,
    pub(crate) statuses: BTreeMap<DbId, EngineStatus>,
    /// Set when the last status refresh failed.
    pub(crate) status_error: Option<String>,
    pub(crate) operations: Vec<Operation>,
    pub(crate) toasts: Toasts,
    /// Operation shown in the output window.
    pub(crate) output_window: Option<OpId>,
    pub(crate) settings: Option<SettingsDraft>,
    pub(crate) connection_window: Option<DbId>,
    pub(crate) logs_window: Option<LogsWindow>,
    pub(crate) snapshots_window: Option<crate::ui::snapshots::SnapshotsWindow>,
    pub(crate) images_window: Option<crate::ui::images::ImagesWindow>,
    pub(crate) confirm_reset: Option<DbId>,
    /// Databases not started because something listens on their port.
    pub(crate) port_window: Option<crate::ui::ports::PortWindow>,
    pub(crate) licenses_window: bool,
    /// Asks about the license terms of SQL Server before it may start.
    pub(crate) terms_window: Option<TermsWindow>,
    pub(crate) add_window: Option<crate::ui::databases::AddDatabase>,
    pub(crate) setup_window: Option<crate::ui::setup::SetupWindow>,
    pub(crate) confirm_remove: Option<crate::ui::databases::RemoveDatabase>,
    /// A file waiting to be read into a database (dropped or picked).
    pub(crate) import_window: Option<crate::ui::dumps::ImportWindow>,
    /// Card under the pointer while files are dragged over the window.
    pub(crate) drop_target: std::cell::RefCell<Option<DbId>>,
    pub(crate) interbase_wizard: bool,
    /// Kept alive: on X11 the clipboard content disappears with its owner.
    clipboard: Option<arboard::Clipboard>,
    /// Result of the background update check, received once.
    update_rx: Option<std::sync::mpsc::Receiver<Option<Release>>>,
    /// When the last update check started; repeated every
    /// [`UPDATE_INTERVAL`] while DBDock stays open.
    update_checked: Option<Instant>,
    /// A newer release, if one exists.
    pub(crate) update: Option<Release>,
    /// Disk space of every database, read on a background thread.
    pub(crate) usage: crate::docker::usage::Usage,
    usage_rx: Option<std::sync::mpsc::Receiver<crate::docker::usage::Usage>>,
    /// CPU and memory of the running containers, by service.
    pub(crate) stats: crate::docker::stats::Stats,
    stats_rx: Option<std::sync::mpsc::Receiver<crate::docker::stats::Stats>>,
    stats_checked: Option<Instant>,
    /// The databases set to start with DBDock are started after the first
    /// status read (once per run).
    autostart_pending: bool,
    /// Text of the filter above the databases (not saved).
    pub(crate) filter: String,
    /// Group shown alone, if one is picked (not saved).
    pub(crate) group_filter: Option<String>,
    /// Icon in the system tray.
    tray: Option<crate::tray::Tray>,
    /// Started with the system on Linux: hide the window when the tray
    /// icon shows, until this time.
    hide_into_tray: Option<std::time::Instant>,
    /// Whether DBDock starts with the system (`None`: unknown here).
    pub(crate) start_with_system: Option<bool>,
    usage_checked: Option<Instant>,
    /// Read the usage again as soon as the running read finishes.
    usage_stale: bool,
    /// Export or import of a snapshot in progress.
    pub(crate) file_job: Option<std::sync::mpsc::Receiver<FileJob>>,
}

impl DbDockApp {
    pub fn new(cc: &eframe::CreationContext<'_>) -> Self {
        let mut toasts = Toasts::default();
        let paths = AppPaths::detect().unwrap_or_else(|| {
            toasts.error(t("app.no_config_dir"));
            AppPaths::new("DBDock")
        });
        let tray = crate::tray::Tray::new(&cc.egui_ctx, APP_ICON, "DBDock");
        Self::open(cc, paths, toasts, tray)
    }

    /// The app on the files in `paths` (tests use a temporary folder and no
    /// tray icon).
    fn open(
        cc: &eframe::CreationContext<'_>,
        paths: AppPaths,
        mut toasts: Toasts,
        tray: Option<crate::tray::Tray>,
    ) -> Self {
        let ctx = cc.egui_ctx.clone();
        let (config, config_unread) = load_config(&paths, &mut toasts);
        // Started hidden by the system but without a tray icon: show the
        // window, or nothing could bring it back.
        let hidden = std::env::args().any(|a| a == crate::tray::autostart::HIDDEN_ARG);
        if hidden && tray.is_none() {
            cc.egui_ctx
                .send_viewport_cmd(egui::ViewportCommand::Visible(true));
        }
        // Linux: the window opens, and goes to the tray once a tray host has
        // taken the icon (if one does soon).
        let hide_into_tray = (hidden && cfg!(target_os = "linux") && tray.is_some())
            .then(|| std::time::Instant::now() + std::time::Duration::from_secs(10));
        i18n::set_language(config.language.unwrap_or_else(i18n::system_language));
        let update_rx = config
            .check_updates
            .then(|| spawn_update_check(&cc.egui_ctx));

        let docker = Docker::new(move || ctx.request_repaint());
        docker.check();

        let app = Self {
            paths,
            config,
            config_unread,
            docker,
            docker_check: None,
            containers: Vec::new(),
            statuses: BTreeMap::new(),
            status_error: None,
            operations: Vec::new(),
            toasts,
            output_window: None,
            settings: None,
            connection_window: None,
            logs_window: None,
            snapshots_window: None,
            images_window: None,
            confirm_reset: None,
            port_window: None,
            licenses_window: false,
            terms_window: None,
            add_window: None,
            setup_window: None,
            confirm_remove: None,
            import_window: None,
            drop_target: std::cell::RefCell::new(None),
            interbase_wizard: false,
            clipboard: None,
            update_checked: update_rx.as_ref().map(|_| Instant::now()),
            update_rx,
            update: None,
            usage: BTreeMap::new(),
            usage_rx: None,
            stats: Default::default(),
            stats_rx: None,
            stats_checked: None,
            autostart_pending: true,
            filter: String::new(),
            group_filter: None,
            tray,
            hide_into_tray,
            start_with_system: crate::tray::autostart::enabled(),
            usage_checked: None,
            usage_stale: false,
            file_job: None,
        };
        crate::ui::theme::apply_style(&cc.egui_ctx);
        app.apply_theme(&cc.egui_ctx);
        app
    }

    pub(crate) fn status(&self, id: &str) -> EngineStatus {
        self.statuses
            .get(id)
            .copied()
            .unwrap_or(EngineStatus::NotCreated)
    }

    /// The running operation affecting database `id`, if any.
    pub(crate) fn running_op(&self, id: &str) -> Option<&Operation> {
        self.operations
            .iter()
            .rev()
            .find(|op| op.is_running() && op.affects(id))
    }

    /// The database `id`, if it still exists.
    pub(crate) fn db(&self, id: &str) -> Option<&Database> {
        self.config.database(id)
    }

    pub(crate) fn operation(&self, id: OpId) -> Option<&Operation> {
        self.operations.iter().find(|op| op.id == id)
    }

    pub(crate) fn any_running(&self) -> bool {
        self.operations.iter().any(Operation::is_running)
    }

    fn apply_theme(&self, ctx: &egui::Context) {
        ctx.set_theme(match self.config.theme {
            Theme::Dark => egui::Theme::Dark,
            Theme::Light => egui::Theme::Light,
        });
    }

    pub(crate) fn save_config(&mut self) {
        if let Some(reason) = &self.config_unread {
            self.toasts
                .error(tf("app.save_failed", &[("error", reason)]));
            return;
        }
        if let Err(e) = self.config.save(&self.paths.config_file()) {
            self.toasts.error(tf("app.save_failed", &[("error", &e)]));
        }
    }

    /// Writes the compose file and its helper files.
    fn start_update_check(&mut self, ctx: &egui::Context) {
        self.update_rx = Some(spawn_update_check(ctx));
        self.update_checked = Some(Instant::now());
    }

    /// Checks for a new release again once a day while DBDock stays open.
    fn recheck_updates(&mut self, ctx: &egui::Context) {
        if !self.config.check_updates || self.update_rx.is_some() {
            return;
        }
        match self.update_checked.map(|at| at.elapsed()) {
            Some(elapsed) if elapsed >= UPDATE_INTERVAL => self.start_update_check(ctx),
            // Wake up for the next check even if nothing else repaints.
            Some(elapsed) => ctx.request_repaint_after(UPDATE_INTERVAL - elapsed),
            None => {}
        }
    }

    /// Reads the disk usage again every [`USAGE_INTERVAL`], and right away
    /// after [`Self::refresh_usage`].
    /// Reads CPU and memory of the running containers every few seconds,
    /// while the window is shown and a server runs.
    fn recheck_stats(&mut self, ctx: &egui::Context) {
        if let Some(rx) = &self.stats_rx {
            match rx.try_recv() {
                Ok(stats) => {
                    self.stats = stats;
                    self.stats_rx = None;
                }
                Err(std::sync::mpsc::TryRecvError::Disconnected) => self.stats_rx = None,
                Err(std::sync::mpsc::TryRecvError::Empty) => return,
            }
        }
        let any_up = self.statuses.values().any(|s| s.is_up());
        let visible = ctx.input(|i| i.viewport().minimized != Some(true));
        if !any_up || !visible {
            self.stats.clear();
            return;
        }
        if let Some(at) = self.stats_checked {
            if at.elapsed() < STATS_INTERVAL {
                ctx.request_repaint_after(STATS_INTERVAL.saturating_sub(at.elapsed()));
                return;
            }
        }
        self.stats_checked = Some(Instant::now());
        let (tx, rx) = std::sync::mpsc::channel();
        let ctx = ctx.clone();
        std::thread::spawn(move || {
            if let Ok(stats) = crate::docker::stats::read() {
                let _ = tx.send(stats);
            }
            ctx.request_repaint();
        });
        self.stats_rx = Some(rx);
    }

    fn recheck_usage(&mut self, ctx: &egui::Context) {
        if let Some(rx) = &self.usage_rx {
            match rx.try_recv() {
                Ok(usage) => {
                    self.usage = usage;
                    self.usage_rx = None;
                }
                Err(std::sync::mpsc::TryRecvError::Disconnected) => self.usage_rx = None,
                Err(std::sync::mpsc::TryRecvError::Empty) => return,
            }
        }
        if !self
            .docker_check
            .as_ref()
            .is_some_and(DockerCheck::is_ready)
        {
            return;
        }
        let due = self
            .usage_checked
            .is_none_or(|at| at.elapsed() >= USAGE_INTERVAL);
        if !(due || self.usage_stale) {
            if let Some(at) = self.usage_checked {
                ctx.request_repaint_after(USAGE_INTERVAL.saturating_sub(at.elapsed()));
            }
            return;
        }
        self.usage_stale = false;
        self.usage_checked = Some(Instant::now());
        let (tx, rx) = std::sync::mpsc::channel();
        let paths = self.paths.clone();
        let config = self.config.clone();
        let ctx = ctx.clone();
        std::thread::spawn(move || {
            let _ = tx.send(crate::docker::usage::read(&paths, &config));
            ctx.request_repaint();
        });
        self.usage_rx = Some(rx);
    }

    /// Asks for fresh disk usage (after data or snapshots changed).
    pub(crate) fn refresh_usage(&mut self) {
        self.usage_stale = true;
    }

    pub(crate) fn write_compose(&mut self) -> Option<PathBuf> {
        let ctx = ComposeContext::for_host(&self.paths);
        match compose::write_files(&self.config, &ctx) {
            Ok(path) => Some(path),
            Err(e) => {
                self.toasts
                    .error(tf("app.compose_failed", &[("error", &e)]));
                None
            }
        }
    }

    // -----------------------------------------------------------------------
    // Events from the Docker worker
    // -----------------------------------------------------------------------

    pub(crate) fn process_events(&mut self) {
        if let Some(rx) = &self.update_rx {
            match rx.try_recv() {
                Ok(release) => {
                    // A failed later check keeps the notice already shown.
                    if release.is_some() {
                        self.update = release;
                    }
                    self.update_rx = None;
                }
                Err(std::sync::mpsc::TryRecvError::Disconnected) => self.update_rx = None,
                Err(std::sync::mpsc::TryRecvError::Empty) => {}
            }
        }
        if let Some(rx) = &self.file_job {
            match rx.try_recv() {
                Ok(job) => {
                    self.file_job = None;
                    self.on_file_job(job);
                }
                Err(std::sync::mpsc::TryRecvError::Disconnected) => self.file_job = None,
                Err(std::sync::mpsc::TryRecvError::Empty) => {}
            }
        }
        for event in self.docker.drain() {
            match event {
                Event::Checked(check) => self.on_docker_checked(check),
                Event::Status(Ok(containers)) => {
                    self.containers = containers;
                    self.status_error = None;
                    self.update_statuses();
                    if std::mem::take(&mut self.autostart_pending) {
                        self.autostart();
                    }
                }
                Event::Status(Err(e)) => self.status_error = Some(e),
                Event::Output { op, line } => {
                    if let Some(op) = self.operations.iter_mut().find(|o| o.id == op) {
                        op.output.push(line);
                    }
                }
                Event::Pull { op, progress } => {
                    if let Some(op) = self.operations.iter_mut().find(|o| o.id == op) {
                        op.pull = progress;
                    }
                }
                Event::Finished { op, result } => self.on_finished(op, result),
                Event::Logs { db, result } => {
                    if let Some(logs) = self.logs_window.as_mut().filter(|l| l.db == db) {
                        logs.text = Some(result);
                        logs.loading = false;
                        logs.fetched_at = Some(std::time::Instant::now());
                    }
                }
            }
        }
    }

    fn on_docker_checked(&mut self, check: DockerCheck) {
        if check.is_ready() {
            if let Some(file) = self.write_compose() {
                self.docker.start_polling(file);
            }
        }
        self.docker_check = Some(check);
    }

    /// Starts the enabled databases marked "Start with DBDock" that are not
    /// running yet.
    fn autostart(&mut self) {
        let ids = autostart_ids(&self.config, &self.statuses);
        if ids.is_empty() {
            return;
        }
        self.toasts
            .info(tf("app.autostarting", &[("names", &self.db_names(&ids))]));
        self.start_checked(OpKind::Start, ids);
    }

    pub(crate) fn update_statuses(&mut self) {
        self.statuses = self
            .config
            .databases
            .iter()
            .map(|db| {
                let file_exists = db.engine == EngineId::Sqlite
                    && crate::engines::sqlite::database_file(db, &self.paths).is_file();
                (
                    db.id.clone(),
                    engine_status(db, &self.containers, file_exists),
                )
            })
            .collect();
    }

    fn on_finished(&mut self, id: OpId, result: Result<(), String>) {
        let Some(index) = self.operations.iter().position(|o| o.id == id) else {
            return;
        };
        let op = &mut self.operations[index];
        op.result = Some(result.clone());
        let disable = op.disable_after.take();
        let remove = op.remove_after.take();
        let then = std::mem::take(&mut op.then);
        let done_message = op.done_message.take();
        let upgrade = op.upgrade.take();
        let engines = op.engines.clone();
        let kind = op.kind;
        let names = self.db_names(&engines);

        match result {
            Ok(()) => {
                if let Some(db) = disable {
                    if let Some(db) = self.config.database_mut(&db) {
                        db.settings.enabled = false;
                    }
                    self.save_config();
                    if !self.any_running() {
                        self.write_compose();
                    }
                }
                if let Some((db, everything)) = remove {
                    self.forget_database(&db, everything);
                } else if let Some((&next, rest)) = then.split_first() {
                    self.continue_with(next, engines, rest.to_vec());
                } else if let Some(message) = done_message {
                    self.toasts.success(message);
                } else {
                    self.toasts
                        .success(tf(done_key(kind), &[("names", &names)]));
                }
            }
            Err(e) => {
                let error = last_line(&e);
                let text = match (&upgrade, engines.first()) {
                    (Some(note), Some(db)) => self.upgrade_failed(db, note, error),
                    _ => tf("op.failed", &[("names", &names), ("error", &error)]),
                };
                self.toasts.error_with_output(text, id);
            }
        }
        // Forget old finished operations.
        let finished = self.operations.iter().filter(|o| !o.is_running()).count();
        if finished > KEPT_OPERATIONS {
            if let Some(oldest) = self.operations.iter().position(|o| !o.is_running()) {
                self.operations.remove(oldest);
            }
        }
        self.update_statuses();
        // The compose file of the old version is only needed while moving.
        let succeeded = self
            .operations
            .iter()
            .any(|o| o.id == id && matches!(o.result, Some(Ok(()))));
        if kind == OpKind::Upgrade && succeeded {
            let _ =
                std::fs::remove_file(self.paths.base().join(crate::ui::dumps::PREVIOUS_COMPOSE));
        }
        if matches!(kind, OpKind::SaveSnapshot | OpKind::RestoreSnapshot) {
            self.refresh_snapshots();
        }
        self.refresh_usage();
    }

    /// Starts the next step of a chain (see [`Operation::then`]).
    fn continue_with(&mut self, kind: OpKind, engines: Vec<DbId>, rest: Vec<OpKind>) {
        let op = match (kind, engines.as_slice()) {
            // A reset also deletes the SQLite file; the snapshot before it
            // was the previous step.
            (OpKind::Reset, [id]) => self.reset_now(&id.clone()),
            _ => self.start_op(kind, engines, None),
        };
        if let Some(op) = op.and_then(|op| self.operations.iter_mut().find(|o| o.id == op)) {
            op.then = rest;
        }
    }

    /// Card names of `ids` for messages ("PostgreSQL, Shop").
    pub(crate) fn db_names(&self, ids: &[DbId]) -> String {
        if ids.is_empty() {
            return t("app.all_databases").to_owned();
        }
        ids.iter()
            .map(|id| self.db(id).map_or(id.as_str(), |db| db.name.as_str()))
            .collect::<Vec<_>>()
            .join(", ")
    }

    // -----------------------------------------------------------------------
    // Actions
    // -----------------------------------------------------------------------

    pub(crate) fn apply(&mut self, ctx: &egui::Context, action: Action) {
        if self.waits_for_terms(&action) {
            self.terms_window = Some(TermsWindow::new(Resume::Action(action)));
            return;
        }
        match action {
            Action::OpenLicenses => self.licenses_window = true,
            Action::AcceptMssqlTerms => self.accept_mssql_terms(ctx),
            Action::Op(kind, engines) => self.start_checked(kind, engines),
            Action::StartOnFreePorts(kind, busy) => self.start_on_free_ports(kind, &busy),
            Action::StartAnyway(kind, ids) => {
                self.start_op(kind, ids, None);
            }
            Action::StartAllEnabled => {
                // InterBase is enabled by its wizard before the license exists.
                let licensed = self.config.interbase_licensed;
                let engines: Vec<DbId> = compose::enabled(&self.config)
                    .filter(|db| db.engine != EngineId::InterBase || licensed)
                    .map(|db| db.id.clone())
                    .collect();
                if engines.is_empty() {
                    self.toasts.info(t("app.none_enabled"));
                } else {
                    self.start_checked(OpKind::Start, engines);
                }
            }
            Action::StopAll => {
                self.start_op(OpKind::Stop, Vec::new(), None);
            }
            Action::SetEnabled(id, enabled) => self.set_enabled(&id, enabled),
            Action::ShowOutput(op) => self.output_window = Some(op),
            Action::OpenConnection(id) => self.connection_window = Some(id),
            Action::OpenLogs(id) => self.logs_window = Some(LogsWindow::new(id)),
            Action::RunScripts(id) => self.run_scripts(&id),
            Action::OpenSnapshots(id) => {
                if let Some(db) = self.db(&id) {
                    self.snapshots_window =
                        Some(crate::ui::snapshots::SnapshotsWindow::new(db, &self.paths));
                }
            }
            Action::SaveSnapshot(id, note) => self.save_snapshot(&id, &note),
            Action::SetSnapshotNote(id, name, note) => {
                if let Some(snapshot) = self.find_snapshot(&id, &name) {
                    if let Err(e) = crate::snapshots::set_note(&snapshot, &note) {
                        self.toasts.error(e.to_string());
                    }
                }
                self.refresh_snapshots();
            }
            Action::RestoreSnapshot(id, name) => self.restore_snapshot(&id, &name),
            Action::DeleteSnapshot(id, name) => self.delete_snapshot(&id, &name),
            Action::ExportSnapshot(id, name) => self.export_snapshot(ctx, &id, &name),
            Action::ImportSnapshot(id) => self.import_snapshot(ctx, &id),
            Action::PruneSnapshots(id) => self.prune_snapshots(&id),
            Action::OpenImages => self.open_images(ctx),
            Action::RemoveImages(references) => self.remove_images(ctx, references),
            Action::OpenAddDatabase => {
                let mut window = crate::ui::databases::AddDatabase::new(&self.config);
                // The group shown above the cards is the likely one.
                window.group = self.group_filter.clone().unwrap_or_default();
                self.add_window = Some(window);
            }
            Action::AddDatabase(engine, version, name, group) => {
                self.add_database(engine, version, name, group)
            }
            Action::ConfirmRemove(id) => {
                self.confirm_remove = Some(crate::ui::databases::RemoveDatabase::new(id));
            }
            Action::RemoveDatabase(id, everything) => self.remove_database(&id, everything),
            Action::SetSnapshotBeforeReset(enabled) => {
                self.config.snapshot_before_reset = enabled;
                self.save_config();
            }
            Action::Copy(text) => self.copy(ctx, text),
            Action::CopyConnection(id) => {
                if let Some(db) = self.db(&id) {
                    let info = db.engine.engine().connection(db, &self.paths);
                    if let Some((_, value)) = info.strings.into_iter().next() {
                        self.copy(ctx, value);
                    }
                }
            }
            Action::ConfirmReset(id) => self.confirm_reset = Some(id),
            Action::ResetConfirmed(id) => {
                self.reset(&id);
            }
            Action::OpenFolder(path) => self.open_folder(&path),
            Action::ExportCompose => self.export_compose(),
            Action::ExportSetup => self.export_setup(),
            Action::ImportSetup => self.import_setup(),
            Action::AddSetup => self.add_setup(),
            Action::OpenInterBaseWizard => self.apply_interbase_wizard(),
            Action::OpenTerminal(command) => {
                if let Err(e) = crate::terminal::open_with_command(&command) {
                    self.toasts
                        .error(tf("app.terminal_failed", &[("error", &e)]));
                }
            }
            Action::InterBaseLicensed => {
                self.config.interbase_licensed = true;
                self.save_config();
                self.interbase_wizard = false;
                if let Some(db) = self.config.first(EngineId::InterBase) {
                    let id = db.id.clone();
                    self.start_checked(OpKind::Start, vec![id]);
                }
            }
            Action::OpenSettings(id) => {
                if let Some(db) = self.db(&id) {
                    self.settings = Some(SettingsDraft::new(db));
                }
            }
            Action::RecheckDocker => {
                self.docker_check = None;
                self.docker.check();
            }
            Action::SetCheckUpdates(enabled) => {
                self.config.check_updates = enabled;
                self.save_config();
                if !enabled {
                    self.update = None;
                    self.update_rx = None;
                } else if self.update.is_none() && self.update_rx.is_none() {
                    self.start_update_check(ctx);
                }
            }
            Action::SetLanguage(language) => {
                self.config.language = Some(language);
                i18n::set_language(language);
                self.save_config();
            }
            Action::DuplicateDatabase(id) => self.duplicate_database(&id),
            Action::MoveDatabase(id, step) => {
                if self.config.move_database(&id, step) {
                    self.save_config();
                }
            }
            Action::OpenConsole(id) => self.open_console(&id),
            Action::ExportDump(id) => self.export_dump(&id),
            Action::ImportDump(id, file) => self.ask_import(id, file),
            Action::ImportConfirmed(id, file, clean) => self.import_dump(&id, &file, clean),
            Action::SetStartWithSystem(on) => match crate::tray::autostart::set(on) {
                Ok(()) => self.start_with_system = Some(on),
                Err(e) => self
                    .toasts
                    .error(tf("app.start_with_system_failed", &[("error", &e)])),
            },
            Action::StartGroup(group, start) => {
                let licensed = self.config.interbase_licensed;
                let ids: Vec<DbId> = self
                    .config
                    .databases
                    .iter()
                    .filter(|db| db.group == group)
                    .filter(|db| !start || db.settings.enabled)
                    .filter(|db| !start || db.engine != EngineId::InterBase || licensed)
                    .map(|db| db.id.clone())
                    .collect();
                if ids.is_empty() {
                    self.toasts.info(t("app.none_enabled"));
                } else {
                    let kind = if start { OpKind::Start } else { OpKind::Stop };
                    self.start_checked(kind, ids);
                }
            }
            Action::SetStopOnExit(stop) => {
                self.config.stop_on_exit = stop;
                self.save_config();
            }
            Action::SetView(view) => {
                self.config.view = view;
                self.save_config();
            }
            Action::SetTheme(theme) => {
                self.config.theme = theme;
                self.apply_theme(ctx);
                self.save_config();
            }
        }
    }

    /// Enables InterBase (its service must be in the compose file for the
    /// registration command) and opens the license wizard.
    fn apply_interbase_wizard(&mut self) {
        let Some(db) = self
            .config
            .databases
            .iter_mut()
            .find(|db| db.engine == EngineId::InterBase)
        else {
            return;
        };
        if !db.settings.enabled {
            db.settings.enabled = true;
            self.save_config();
        }
        self.write_compose();
        self.interbase_wizard = true;
    }

    fn set_enabled(&mut self, id: &str, enabled: bool) {
        let Some(engine) = self.db(id).map(|db| db.engine) else {
            return;
        };
        if !enabled && self.status(id).is_created() {
            // Remove the containers while the service is still in the
            // compose file; the data volume is kept.
            self.start_op(OpKind::Remove, vec![id.to_owned()], Some(id.to_owned()));
            return;
        }
        if enabled && engine == EngineId::InterBase && !self.config.interbase_licensed {
            // InterBase cannot start before its license is registered.
            self.apply_interbase_wizard();
            return;
        }
        if let Some(db) = self.config.database_mut(id) {
            db.settings.enabled = enabled;
        }
        self.save_config();
    }

    // -----------------------------------------------------------------------
    // Adding and removing databases
    // -----------------------------------------------------------------------

    fn add_database(&mut self, engine: EngineId, version: String, name: String, group: String) {
        if !self.config.can_add(engine) {
            return;
        }
        let mut db = self.config.new_database(engine);
        validate::avoid_busy_port(&self.config, &mut db, validate::is_port_free);
        if !version.trim().is_empty() {
            db.settings.version = version.trim().to_owned();
        }
        if !name.trim().is_empty() {
            db.name = name.trim().to_owned();
        }
        db.group = group.trim().to_owned();
        // InterBase needs its wizard before it may start.
        if engine == EngineId::InterBase {
            db.settings.enabled = false;
        }
        let id = db.id.clone();
        let display = db.name.clone();
        self.config.databases.push(db);
        self.save_config();
        if !self.any_running() {
            self.write_compose();
        }
        self.update_statuses();
        self.refresh_usage();
        self.add_window = None;
        self.toasts
            .success(tf("databases.added", &[("name", &display)]));
        // Show the new card's settings: name, port and passwords.
        if let Some(db) = self.db(&id) {
            self.settings = Some(SettingsDraft::new(db));
        }
    }

    /// Adds a database with the settings of `id` right after it and copies
    /// the data into it (through a snapshot kept in the new database's
    /// snapshots). The original is stopped for the copy and starts again,
    /// and the copy then runs too.
    fn duplicate_database(&mut self, id: &str) {
        let Some(source) = self.db(id).cloned() else {
            return;
        };
        let name = tf("databases.copy_name", &[("name", &source.name)]);
        let Some(mut copy) = self.config.duplicate(id, name) else {
            self.toasts.info(t("databases.only_one"));
            return;
        };
        if self.running_op(id).is_some() {
            self.toasts
                .info(tf("app.busy", &[("engine", &source.name)]));
            return;
        }
        validate::avoid_busy_port(&self.config, &mut copy, validate::is_port_free);
        let has_data = self.status(id).is_created();
        let index = self
            .config
            .databases
            .iter()
            .position(|db| db.id == id)
            .map_or(self.config.databases.len(), |i| i + 1);
        let copy_id = copy.id.clone();
        let display = copy.name.clone();
        self.config.databases.insert(index, copy.clone());
        self.save_config();
        self.update_statuses();
        self.toasts
            .success(tf("databases.duplicated", &[("name", &display)]));
        if !has_data {
            if !self.any_running() {
                self.write_compose();
            }
            return;
        }
        let version = crate::docker::status::data_version(&source, &self.containers);
        let image = crate::docker::status::data_image(&source, &self.containers);
        let snapshot = match crate::snapshots::prepare(&self.paths, &copy, &version, &image, false)
        {
            Ok(snapshot) => snapshot,
            Err(e) => {
                self.toasts.error(tf(
                    "app.create_dir_failed",
                    &[
                        ("path", &self.paths.snapshots_dir(&copy_id).display()),
                        ("error", &e),
                    ],
                ));
                return;
            }
        };
        let owner = ComposeContext::for_host(&self.paths).owner;
        let was_up = self.server_up(id);
        let mut commands =
            crate::snapshots::save_commands(&self.paths, &source, &snapshot, was_up, true, owner);
        commands.extend(crate::snapshots::restore_commands(
            &self.paths,
            &copy,
            &snapshot,
            was_up,
            owner,
        ));
        let op = self.begin_op(
            OpKind::Duplicate,
            vec![id.to_owned(), copy_id],
            None,
            Some(commands),
        );
        if op.is_none() {
            let _ = crate::snapshots::delete(&snapshot);
        }
    }

    /// Opens the command-line client of `id` in a new terminal window.
    fn open_console(&mut self, id: &str) {
        let Some(db) = self.db(id) else {
            return;
        };
        let Some(args) = db.engine.engine().console_args(db) else {
            return;
        };
        let ready = match db.engine {
            EngineId::Sqlite => self.status(id) == EngineStatus::Healthy,
            _ => self.status(id).is_up(),
        };
        if !ready {
            let name = db.name.clone();
            self.toasts
                .info(tf("app.console_not_running", &[("engine", &name)]));
            return;
        }
        let args: Vec<&str> = args.iter().map(String::as_str).collect();
        let command = crate::docker::shell_command(&crate::docker::compose_args(
            &self.paths.compose_file(),
            &args,
        ));
        if let Err(e) = crate::terminal::open_with_command(&command) {
            self.toasts
                .error(tf("app.terminal_failed", &[("error", &e)]));
        }
    }

    /// Removes the containers of `id` (and with `everything` its data
    /// volumes, scripts and snapshots), then the database from the list.
    fn remove_database(&mut self, id: &str, everything: bool) {
        self.confirm_remove = None;
        let Some(db) = self.db(id) else {
            return;
        };
        let created = self.status(id).is_created();
        let has_volumes = !db.volumes().is_empty();
        if !created && !(everything && has_volumes) {
            self.forget_database(id, everything);
            return;
        }
        let kind = if everything {
            OpKind::Reset
        } else {
            OpKind::Remove
        };
        // The compose file still has the services, so Docker finds them.
        if let Some(op) = self.start_op(kind, vec![id.to_owned()], None) {
            if let Some(op) = self.operations.iter_mut().find(|o| o.id == op) {
                op.remove_after = Some((id.to_owned(), everything));
            }
        }
    }

    /// Takes `id` off the list (its containers are gone), optionally with
    /// its files.
    fn forget_database(&mut self, id: &str, everything: bool) {
        let Some(db) = self.db(id).cloned() else {
            return;
        };
        if everything {
            let mut dirs = vec![
                self.paths.scripts_dir(&db.id),
                self.paths.init_dir(&db.id),
                self.paths.snapshots_dir(&db.id),
                self.paths.dumps_dir(&db.id),
            ];
            if db.engine == EngineId::Sqlite {
                dirs.push(self.paths.sqlite_dir(&db.id));
            }
            for dir in dirs {
                if let Err(e) = std::fs::remove_dir_all(&dir) {
                    if e.kind() != std::io::ErrorKind::NotFound {
                        self.toasts.error(tf(
                            "app.delete_failed",
                            &[("path", &dir.display()), ("error", &e)],
                        ));
                    }
                }
            }
        }
        self.config.remove_database(&db.id);
        self.save_config();
        if !self.any_running() {
            self.write_compose();
        }
        for window in [&mut self.connection_window, &mut self.confirm_reset] {
            if window.as_deref() == Some(db.id.as_str()) {
                *window = None;
            }
        }
        if self.logs_window.as_ref().is_some_and(|l| l.db == db.id) {
            self.logs_window = None;
        }
        if self
            .snapshots_window
            .as_ref()
            .is_some_and(|w| w.db == db.id)
        {
            self.snapshots_window = None;
        }
        if self.settings.as_ref().is_some_and(|s| s.db == db.id) {
            self.settings = None;
        }
        self.update_statuses();
        self.refresh_usage();
        self.toasts
            .success(tf("databases.removed", &[("name", &db.name)]));
    }

    fn settings_window_ui(&mut self, ctx: &egui::Context) {
        let Some(mut draft) = self.settings.take() else {
            return;
        };
        let id = draft.db.clone();
        let status = self.status(&id);
        let outcome = draft.show(ctx, &self.config, status);
        if outcome == SettingsOutcome::Open {
            self.settings = Some(draft);
            return;
        }
        if outcome == SettingsOutcome::Cancel {
            return;
        }
        let starts = matches!(
            outcome,
            SettingsOutcome::SaveAndRecreate
                | SettingsOutcome::SaveAndReset
                | SettingsOutcome::SaveAndUpgrade
        );
        if starts && self.lacks_terms(&id) {
            self.settings = Some(draft);
            self.terms_window = Some(TermsWindow::new(Resume::Settings(outcome)));
            return;
        }
        self.save_settings(draft, outcome);
    }

    /// Saves the settings of a closed settings window and does what the user
    /// picked with them.
    fn save_settings(&mut self, draft: SettingsDraft, outcome: SettingsOutcome) {
        let id = draft.db.clone();
        let old = self.db(&id).cloned();
        let Some(db) = self.config.database_mut(&id) else {
            return;
        };
        // The enabled switch lives on the card; keep its current value.
        let mut settings = draft.settings;
        settings.enabled = db.settings.enabled;
        db.settings = settings;
        let name = draft.name.trim();
        db.name = if name.is_empty() {
            db.engine.display_name().to_owned()
        } else {
            name.to_owned()
        };
        db.group = draft.group.trim().to_owned();
        let display = db.name.clone();
        self.save_config();
        if let (SettingsOutcome::SaveAndReset, Some(old)) = (outcome, &old) {
            self.rename_sqlite_file(old);
        }
        match outcome {
            SettingsOutcome::SaveAndRecreate => self.start_checked(OpKind::Recreate, vec![id]),
            SettingsOutcome::SaveAndReset => self.reset_and_start(&id),
            SettingsOutcome::SaveAndUpgrade => {
                if let Some(old) = old {
                    self.upgrade_with_data(old);
                }
            }
            _ => {
                // A new name shows on the card right away.
                if !self.any_running() {
                    self.write_compose();
                }
                self.toasts
                    .success(tf("app.settings_saved", &[("engine", &display)]));
            }
        }
    }

    fn copy(&mut self, ctx: &egui::Context, text: String) {
        if self.clipboard.is_none() {
            self.clipboard = arboard::Clipboard::new().ok();
        }
        let copied = self
            .clipboard
            .as_mut()
            .is_some_and(|c| c.set_text(text.clone()).is_ok());
        if !copied {
            // Fall back to the clipboard integration of the window backend.
            ctx.copy_text(text);
        }
        self.toasts.info(t("app.copied"));
    }

    fn open_folder(&mut self, path: &std::path::Path) {
        if let Err(e) = std::fs::create_dir_all(path) {
            self.toasts.error(tf(
                "app.create_dir_failed",
                &[("path", &path.display()), ("error", &e)],
            ));
            return;
        }
        if let Err(e) = open::that_detached(path) {
            self.toasts.error(tf(
                "app.open_failed",
                &[("path", &path.display()), ("error", &e)],
            ));
        }
    }

    /// Copies the generated compose file to a place the user picks (the
    /// Downloads folder by default) so it can be used without DBDock.
    fn export_compose(&mut self) {
        let Some(file) = self.write_compose() else {
            return;
        };
        let mut dialog = rfd::FileDialog::new()
            .set_title(t("top.export_compose_title"))
            .set_file_name("dbdock-docker-compose.yml")
            .add_filter("YAML", &["yml", "yaml"]);
        if let Some(dir) = directories::UserDirs::new()
            .and_then(|d| d.download_dir().map(std::path::Path::to_path_buf))
        {
            dialog = dialog.set_directory(dir);
        }
        let Some(target) = dialog.save_file() else {
            return;
        };
        match std::fs::copy(&file, &target) {
            Ok(_) => self.toasts.success(tf(
                "app.exported",
                &[
                    ("path", &target.display()),
                    ("seeds", &self.paths.seed_dir().display()),
                ],
            )),
            Err(e) => self.toasts.error(tf(
                "app.export_failed",
                &[("path", &target.display()), ("error", &e)],
            )),
        }
    }

    /// Before a reset with a new SQLite file name: gives the file of `old` the
    /// new name, so the reset saves and deletes the data that is there.
    fn rename_sqlite_file(&mut self, old: &Database) {
        let Some(new) = self.db(&old.id).filter(|_| old.engine == EngineId::Sqlite) else {
            return;
        };
        let from = crate::engines::sqlite::database_file(old, &self.paths);
        let to = crate::engines::sqlite::database_file(new, &self.paths);
        if from == to || to.exists() || !from.is_file() {
            return;
        }
        if let Err(e) = std::fs::rename(&from, &to) {
            self.toasts.error(tf(
                "app.delete_failed",
                &[("path", &from.display()), ("error", &e)],
            ));
        }
    }

    /// Deletes the data of `id` and starts it again with the current settings.
    pub(crate) fn reset_and_start(&mut self, id: &str) {
        if let Some(op) = self.reset(id) {
            if let Some(op) = self.operations.iter_mut().find(|o| o.id == op) {
                op.then.push(OpKind::Start);
            }
        }
    }

    /// Removes the container and data of `id`, after saving a snapshot of the
    /// data if that is switched on. Returns the first operation of the chain.
    pub(crate) fn reset(&mut self, id: &str) -> Option<OpId> {
        let db = self.db(id)?.clone();
        let has_data = match db.engine {
            // Its container may have failed before there was a file.
            EngineId::Sqlite => crate::engines::sqlite::database_file(&db, &self.paths).is_file(),
            _ => self.status(id).is_created(),
        };
        if !(self.config.snapshot_before_reset
            && has_data
            && crate::snapshots::supported(db.engine))
        {
            return self.reset_now(id);
        }
        let version = crate::docker::status::data_version(&db, &self.containers);
        let image = crate::docker::status::data_image(&db, &self.containers);
        let snapshot = match crate::snapshots::prepare(&self.paths, &db, &version, &image, true) {
            Ok(snapshot) => snapshot,
            Err(e) => {
                self.toasts.error(tf(
                    "app.create_dir_failed",
                    &[
                        ("path", &self.paths.snapshots_dir(id).display()),
                        ("error", &e),
                    ],
                ));
                return None;
            }
        };
        let owner = ComposeContext::for_host(&self.paths).owner;
        // No need to start the server again: the reset removes it.
        let commands = crate::snapshots::save_commands(
            &self.paths,
            &db,
            &snapshot,
            self.server_up(id),
            false,
            owner,
        );
        let op = self.start_planned(OpKind::SaveSnapshot, id, commands);
        match op.and_then(|op| self.operations.iter_mut().find(|o| o.id == op)) {
            Some(running) => running.then.push(OpKind::Reset),
            // Not started: the empty folder would look like a broken snapshot.
            None => {
                let _ = crate::snapshots::delete(&snapshot);
            }
        }
        self.refresh_snapshots();
        op
    }

    /// Removes the container and data of `id` right away.
    fn reset_now(&mut self, id: &str) -> Option<OpId> {
        // Before the file is gone.
        if !self.can_begin(std::slice::from_ref(&id.to_owned())) {
            return None;
        }
        let db = self.db(id)?;
        if db.engine == EngineId::Sqlite {
            let file = crate::engines::sqlite::database_file(db, &self.paths);
            if let Err(e) = std::fs::remove_file(&file) {
                if e.kind() != std::io::ErrorKind::NotFound {
                    self.toasts.error(tf(
                        "app.delete_failed",
                        &[("path", &file.display()), ("error", &e)],
                    ));
                    return None;
                }
            }
        }
        self.start_op(OpKind::Reset, vec![id.to_owned()], None)
    }

    /// Whether `id` is a SQL Server and the user has not accepted Microsoft's
    /// license terms yet.
    fn lacks_terms(&self, id: &str) -> bool {
        !self.config.mssql_terms_accepted
            && self.db(id).is_some_and(|db| db.engine == EngineId::MsSql)
    }

    /// Whether `action` would start a SQL Server along the way although the
    /// terms are not accepted. Plain starts are held in
    /// [`Self::start_checked`], so the other databases start meanwhile.
    fn waits_for_terms(&self, action: &Action) -> bool {
        match action {
            // These start a server again that they stopped.
            Action::SaveSnapshot(id, _) | Action::RestoreSnapshot(id, _) => {
                self.server_up(id) && self.lacks_terms(id)
            }
            // Without data only the settings are copied.
            Action::DuplicateDatabase(id) => self.status(id).is_created() && self.lacks_terms(id),
            Action::ExportDump(id) | Action::ImportConfirmed(id, ..) => self.lacks_terms(id),
            _ => false,
        }
    }

    /// The user accepts the terms: remembers it and goes on with what waited.
    fn accept_mssql_terms(&mut self, ctx: &egui::Context) {
        self.config.mssql_terms_accepted = true;
        self.save_config();
        if !self.any_running() {
            self.write_compose();
        }
        match self.terms_window.take().map(|w| w.resume) {
            Some(Resume::Action(action)) => self.apply(ctx, action),
            Some(Resume::Settings(outcome)) => {
                if let Some(draft) = self.settings.take() {
                    self.save_settings(draft, outcome);
                }
            }
            Some(Resume::Nothing) | None => {}
        }
    }

    /// Starts `kind` like [`Self::start_op`], but asks first about databases
    /// whose port another program uses and about the license terms of SQL
    /// Server; the others start right away.
    fn start_checked(&mut self, kind: OpKind, mut ids: Vec<DbId>) {
        if starts_server(kind, None) {
            let (waiting, others): (Vec<DbId>, Vec<DbId>) =
                ids.into_iter().partition(|id| self.lacks_terms(id));
            if !waiting.is_empty() {
                let action = Action::Op(kind, waiting);
                self.terms_window = Some(TermsWindow::new(Resume::Action(action)));
                if others.is_empty() {
                    return;
                }
            }
            ids = others;
        }
        let ready = self
            .docker_check
            .as_ref()
            .is_some_and(DockerCheck::is_ready);
        let checked = matches!(kind, OpKind::Start | OpKind::Recreate)
            && ready
            && !ids.iter().any(|id| self.running_op(id).is_some());
        let busy = if checked {
            validate::busy_ports(
                &self.config,
                &ids,
                |db| holds_own_port(db, &self.containers),
                validate::is_port_free,
            )
        } else {
            Vec::new()
        };
        if busy.is_empty() {
            self.start_op(kind, ids, None);
            return;
        }
        let free: Vec<DbId> = ids
            .into_iter()
            .filter(|id| busy.iter().all(|b| b.db != *id))
            .collect();
        if !free.is_empty() {
            self.start_op(kind, free, None);
        }
        self.port_window = Some(crate::ui::ports::PortWindow { kind, busy });
    }

    /// Switches the databases to the ports offered for them and starts them.
    /// Checks again, as an offered port may be taken by now.
    fn start_on_free_ports(&mut self, kind: OpKind, busy: &[validate::BusyPort]) {
        for item in busy {
            let Some(offer) = item.offer else {
                continue;
            };
            if let Some(db) = self.config.database_mut(&item.db) {
                db.settings.port = offer;
            }
            // Open settings would write the old port back.
            if let Some(draft) = self.settings.as_mut().filter(|s| s.db == item.db) {
                draft.port_moved(item.port, offer);
            }
        }
        self.save_config();
        self.start_checked(kind, busy.iter().map(|b| b.db.clone()).collect());
    }

    /// Validates, writes the compose file and starts the operation.
    pub(crate) fn start_op(
        &mut self,
        kind: OpKind,
        engines: Vec<DbId>,
        disable_after: Option<DbId>,
    ) -> Option<OpId> {
        self.begin_op(kind, engines, disable_after, None)
    }

    /// Starts an operation whose Docker invocations the caller prepared
    /// (see [`OpKind::is_planned`]).
    fn start_planned(
        &mut self,
        kind: OpKind,
        id: &str,
        commands: Vec<Vec<String>>,
    ) -> Option<OpId> {
        self.begin_op(kind, vec![id.to_owned()], None, Some(commands))
    }

    /// Whether an operation on `ids` can start now; says why not.
    fn can_begin(&mut self, ids: &[DbId]) -> bool {
        if !self
            .docker_check
            .as_ref()
            .is_some_and(DockerCheck::is_ready)
        {
            self.toasts.error(t("app.docker_unavailable"));
            return false;
        }
        if let Some(busy) = ids.iter().find(|id| self.running_op(id).is_some()) {
            let name = self.db_names(std::slice::from_ref(busy));
            self.toasts.info(tf("app.busy", &[("engine", &name)]));
            return false;
        }
        true
    }

    pub(crate) fn begin_op(
        &mut self,
        kind: OpKind,
        engines: Vec<DbId>,
        disable_after: Option<DbId>,
        plan: Option<Vec<Vec<String>>>,
    ) -> Option<OpId> {
        if !self.can_begin(&engines) {
            return None;
        }
        // Every way to a running server ends here. Those the user can take
        // asked before; this is for one that was missed.
        if starts_server(kind, plan.as_deref()) && engines.iter().any(|id| self.lacks_terms(id)) {
            self.terms_window = Some(TermsWindow::new(Resume::Nothing));
            return None;
        }
        if matches!(kind, OpKind::Start | OpKind::Recreate | OpKind::Restart) {
            let errors: Vec<String> = validate::validate_enabled(&self.config)
                .into_iter()
                .filter(|(id, issue)| engines.contains(id) && issue.severity() == Severity::Error)
                .map(|(id, issue)| {
                    let name = self.db_names(std::slice::from_ref(&id));
                    format!("{name}: {}", issue_text(&issue))
                })
                .collect();
            if !errors.is_empty() {
                self.toasts
                    .error(tf("app.fix_settings", &[("issues", &errors.join("\n"))]));
                return None;
            }
        }
        // Also refreshes the init folders that "Run now" reads.
        let file = self.write_compose()?;
        let id = match plan {
            Some(commands) => self.docker.run_commands(commands),
            None => {
                let dbs: Vec<&Database> = engines
                    .iter()
                    .filter_map(|id| self.config.database(id))
                    .collect();
                self.docker.run_op(kind, &file, &dbs)
            }
        };
        self.operations.push(Operation {
            id,
            kind,
            engines,
            output: Vec::new(),
            result: None,
            disable_after,
            remove_after: None,
            then: Vec::new(),
            pull: None,
            done_message: None,
            upgrade: None,
        });
        Some(id)
    }

    // -----------------------------------------------------------------------
    // Scripts and snapshots
    // -----------------------------------------------------------------------

    fn run_scripts(&mut self, id: &str) {
        let Some(db) = self.db(id) else {
            return;
        };
        let Some(args) = db.engine.engine().run_scripts_args(db) else {
            return;
        };
        let (engine, name) = (db.engine, db.name.clone());
        let extension = db.engine.engine().script_extension();
        if crate::compose::user_scripts(&self.paths, db).is_empty() {
            self.toasts.info(tf(
                "app.no_scripts",
                &[
                    ("ext", &extension),
                    ("path", &self.paths.scripts_dir(id).display()),
                ],
            ));
            return;
        }
        // SQLite needs its file, servers need to run.
        let ready = match engine {
            EngineId::Sqlite => self.status(id) == EngineStatus::Healthy,
            _ => self.status(id).is_up(),
        };
        if !ready {
            self.toasts
                .info(tf("app.scripts_not_running", &[("engine", &name)]));
            return;
        }
        let args: Vec<&str> = args.iter().map(String::as_str).collect();
        let command = crate::docker::compose_args(&self.paths.compose_file(), &args);
        if let Some(op) = self.start_planned(OpKind::RunScripts, id, vec![command]) {
            // The output of the scripts is what the user wants to see.
            self.output_window = Some(op);
        }
    }

    /// Databases with a server that runs now; snapshots stop and restart it.
    pub(crate) fn server_up(&self, id: &str) -> bool {
        self.db(id).is_some_and(|db| db.engine != EngineId::Sqlite) && self.status(id).is_up()
    }

    fn save_snapshot(&mut self, id: &str, note: &str) {
        let Some(db) = self.db(id).cloned() else {
            return;
        };
        let version = crate::docker::status::data_version(&db, &self.containers);
        let image = crate::docker::status::data_image(&db, &self.containers);
        let snapshot = match crate::snapshots::prepare(&self.paths, &db, &version, &image, false) {
            Ok(snapshot) => snapshot,
            Err(e) => {
                self.toasts.error(tf(
                    "app.create_dir_failed",
                    &[
                        ("path", &self.paths.snapshots_dir(id).display()),
                        ("error", &e),
                    ],
                ));
                return;
            }
        };
        if !note.trim().is_empty() {
            if let Err(e) = crate::snapshots::set_note(&snapshot, note) {
                self.toasts.error(e.to_string());
            }
        }
        let owner = ComposeContext::for_host(&self.paths).owner;
        let commands = crate::snapshots::save_commands(
            &self.paths,
            &db,
            &snapshot,
            self.server_up(id),
            true,
            owner,
        );
        if self
            .start_planned(OpKind::SaveSnapshot, id, commands)
            .is_none()
        {
            // Not started: the empty folder would look like a broken snapshot.
            let _ = crate::snapshots::delete(&snapshot);
        }
        self.refresh_snapshots();
    }

    /// The snapshot `name` of database `id`, if both exist.
    fn find_snapshot(&self, id: &str, name: &str) -> Option<crate::snapshots::Snapshot> {
        let db = self.db(id)?;
        crate::snapshots::list(&self.paths, db)
            .into_iter()
            .find(|s| s.name == name)
    }

    fn restore_snapshot(&mut self, id: &str, name: &str) {
        let Some(db) = self.db(id).cloned() else {
            return;
        };
        let Some(snapshot) = self.find_snapshot(id, name) else {
            self.refresh_snapshots();
            return;
        };
        if !snapshot.complete || !snapshot.fits(&db) {
            return;
        }
        let owner = ComposeContext::for_host(&self.paths).owner;
        let commands = crate::snapshots::restore_commands(
            &self.paths,
            &db,
            &snapshot,
            self.server_up(id),
            owner,
        );
        self.start_planned(OpKind::RestoreSnapshot, id, commands);
    }

    fn delete_snapshot(&mut self, id: &str, name: &str) {
        if let Some(snapshot) = self.find_snapshot(id, name) {
            if let Err(e) = crate::snapshots::delete(&snapshot) {
                self.toasts.error(tf(
                    "app.delete_failed",
                    &[("path", &snapshot.dir.display()), ("error", &e)],
                ));
            }
        }
        self.refresh_snapshots();
        self.refresh_usage();
    }

    /// Deletes all but the [`KEPT_SNAPSHOTS`] newest snapshots of `id`.
    fn prune_snapshots(&mut self, id: &str) {
        let Some(db) = self.db(id) else {
            return;
        };
        let list = crate::snapshots::list(&self.paths, db);
        for snapshot in crate::snapshots::older_than(&list, KEPT_SNAPSHOTS) {
            if let Err(e) = crate::snapshots::delete(snapshot) {
                self.toasts.error(tf(
                    "app.delete_failed",
                    &[("path", &snapshot.dir.display()), ("error", &e)],
                ));
                break;
            }
        }
        self.refresh_snapshots();
        self.refresh_usage();
    }

    /// Asks where to save the snapshot and writes the zip in the background.
    fn export_snapshot(&mut self, ctx: &egui::Context, id: &str, name: &str) {
        if self.file_job.is_some() {
            return;
        }
        let Some(db) = self.db(id) else {
            return;
        };
        let engine = db.engine;
        let Some(snapshot) = self.find_snapshot(id, name).filter(|s| s.complete) else {
            self.refresh_snapshots();
            return;
        };
        let mut dialog = rfd::FileDialog::new()
            .set_title(t("snapshots.export_title"))
            .set_file_name(crate::snapshots::export_file_name(db, &snapshot))
            .add_filter("ZIP", &["zip"]);
        if let Some(dir) = directories::UserDirs::new()
            .and_then(|d| d.download_dir().map(std::path::Path::to_path_buf))
        {
            dialog = dialog.set_directory(dir);
        }
        let Some(target) = dialog.save_file() else {
            return;
        };
        self.spawn_file_job(ctx, move || {
            match crate::snapshots::export(&snapshot, engine, &target) {
                Ok(()) => FileJob::Exported(target),
                Err(e) => FileJob::Failed(tf(
                    "snapshots.export_failed",
                    &[("path", &target.display()), ("error", &e)],
                )),
            }
        });
    }

    /// Asks for an exported snapshot and adds it to database `id`.
    fn import_snapshot(&mut self, ctx: &egui::Context, id: &str) {
        if self.file_job.is_some() {
            return;
        }
        let Some(db) = self.db(id).cloned() else {
            return;
        };
        let Some(file) = rfd::FileDialog::new()
            .set_title(t("snapshots.import_title"))
            .add_filter("ZIP", &["zip"])
            .pick_file()
        else {
            return;
        };
        let paths = self.paths.clone();
        self.spawn_file_job(ctx, move || {
            match crate::snapshots::import(&paths, &file, &db) {
                Ok(_) => FileJob::Imported(db.id),
                Err(e) => FileJob::Failed(tf(
                    "snapshots.import_failed",
                    &[("path", &file.display()), ("error", &e)],
                )),
            }
        });
    }

    fn spawn_file_job(
        &mut self,
        ctx: &egui::Context,
        job: impl FnOnce() -> FileJob + Send + 'static,
    ) {
        let (tx, rx) = std::sync::mpsc::channel();
        let ctx = ctx.clone();
        std::thread::spawn(move || {
            let _ = tx.send(job());
            ctx.request_repaint();
        });
        self.file_job = Some(rx);
    }

    fn on_file_job(&mut self, job: FileJob) {
        match job {
            FileJob::Exported(path) => {
                self.toasts
                    .success(tf("snapshots.exported", &[("path", &path.display())]));
            }
            FileJob::Imported(id) => {
                let name = self.db_names(std::slice::from_ref(&id));
                self.toasts
                    .success(tf("snapshots.imported", &[("engine", &name)]));
                self.refresh_snapshots();
                self.refresh_usage();
            }
            FileJob::Failed(message) => self.toasts.error(message),
        }
    }
}

/// The window icon, also used in the tray.
const APP_ICON: &[u8] = include_bytes!("../assets/icon/dbdock.png");

impl DbDockApp {
    /// Closing the window hides it while there is a tray icon.
    fn tray_close(&self, ctx: &egui::Context) {
        let Some(tray) = &self.tray else {
            return;
        };
        if ctx.input(|i| i.viewport().close_requested()) && !tray.quitting() && tray.available() {
            ctx.send_viewport_cmd(egui::ViewportCommand::CancelClose);
            tray.hide_window(ctx);
        }
    }

    /// Tray work, also while the window is hidden: menu commands run, and
    /// the menu follows the databases.
    fn tray_frame(&mut self, ctx: &egui::Context) {
        let Some(tray) = &mut self.tray else {
            return;
        };
        if let Some(deadline) = self.hide_into_tray {
            if tray.available() {
                tray.hide_window(ctx);
                self.hide_into_tray = None;
            } else if std::time::Instant::now() > deadline {
                self.hide_into_tray = None;
            } else {
                ctx.request_repaint_after(std::time::Duration::from_millis(200));
            }
        }
        let entries: Vec<crate::tray::TrayEntry> = self
            .config
            .databases
            .iter()
            .map(|db| crate::tray::TrayEntry {
                id: db.id.clone(),
                name: db.name.clone(),
                running: self.statuses.get(&db.id).is_some_and(|s| s.is_up()),
                enabled: db.settings.enabled && db.engine != EngineId::Sqlite,
            })
            .collect();
        let texts = crate::tray::TrayTexts {
            show: t("tray.show").to_owned(),
            start_all: t("top.start_all").to_owned(),
            stop_all: t("top.stop_all").to_owned(),
            quit: t("tray.quit").to_owned(),
            tooltip: t("tray.tooltip").to_owned(),
        };
        tray.update(&entries, &texts);
        for command in tray.commands() {
            let action = match command {
                crate::tray::TrayCommand::StartAll => Action::StartAllEnabled,
                crate::tray::TrayCommand::StopAll => Action::StopAll,
                crate::tray::TrayCommand::Toggle(id) => {
                    let kind = if self.status(&id).is_up() {
                        OpKind::Stop
                    } else {
                        OpKind::Start
                    };
                    Action::Op(kind, vec![id])
                }
            };
            self.apply(ctx, action);
        }
        // The question must not wait unseen in a hidden window.
        if let Some(window) = self.terms_window.as_mut().filter(|w| !w.raised) {
            window.raised = true;
            self.hide_into_tray = None;
            ctx.send_viewport_cmd(egui::ViewportCommand::Visible(true));
            ctx.send_viewport_cmd(egui::ViewportCommand::Minimized(false));
            ctx.send_viewport_cmd(egui::ViewportCommand::Focus);
        }
    }
}

impl eframe::App for DbDockApp {
    /// Only the window size and position are persisted (by eframe, in
    /// `window.ron`); the UI state always starts fresh.
    fn persist_egui_memory(&self) -> bool {
        false
    }

    /// With "Stop databases on exit", asks Docker to stop the project. The
    /// command keeps running after DBDock has closed.
    fn on_exit(&mut self, _gl: Option<&eframe::glow::Context>) {
        let ready = self
            .docker_check
            .as_ref()
            .is_some_and(DockerCheck::is_ready);
        if self.config.stop_on_exit && ready {
            let args = crate::docker::compose_args(&self.paths.compose_file(), &["stop"]);
            if let Err(e) = crate::docker::docker_command().args(&args).spawn() {
                eprintln!("DBDock: could not stop the databases: {e}");
            }
        }
    }

    /// Runs before every frame and, unlike [`Self::ui`], also while the
    /// window is hidden in the tray: Docker results come in, tray commands
    /// run and the daily update check keeps its schedule.
    fn logic(&mut self, ctx: &egui::Context, _frame: &mut eframe::Frame) {
        self.process_events();
        self.tray_frame(ctx);
        self.recheck_updates(ctx);
    }

    fn ui(&mut self, ui: &mut egui::Ui, _frame: &mut eframe::Frame) {
        let ctx = ui.ctx().clone();
        self.tray_close(&ctx);
        self.recheck_usage(&ctx);
        self.recheck_stats(&ctx);
        self.poll_images(&ctx);
        let mut actions = Vec::new();

        self.top_bar(ui, &mut actions);
        self.footer(ui, &mut actions);
        if self
            .docker_check
            .as_ref()
            .is_some_and(DockerCheck::is_ready)
        {
            self.cards(ui, &mut actions);
        } else {
            crate::ui::docker_missing::show(ui, self.docker_check.as_ref(), &mut actions);
        }
        self.settings_window_ui(&ctx);
        self.connection_window_ui(&ctx, &mut actions);
        self.logs_window_ui(&ctx);
        self.snapshots_window_ui(&ctx, &mut actions);
        self.images_window_ui(&ctx, &mut actions);
        self.add_database_ui(&ctx, &mut actions);
        self.remove_database_ui(&ctx, &mut actions);
        self.import_window_ui(&ctx, &mut actions);
        self.setup_window_ui(&ctx, &mut actions);
        self.take_dropped_files(&ctx, &mut actions);
        self.reset_confirm_ui(&ctx, &mut actions);
        self.port_window_ui(&ctx, &mut actions);
        self.terms_window_ui(&ctx, &mut actions);
        self.interbase_wizard_ui(&ctx, &mut actions);
        self.output_window_ui(&ctx);
        self.licenses_window_ui(&ctx);
        self.toasts.show(&ctx, &mut actions);

        for action in actions {
            self.apply(&ctx, action);
        }
    }
}

/// Loads the configuration. A broken file is kept as `config.toml.broken`
/// and replaced by defaults so the app still starts. Also returns the error
/// if the file is still in its place and must not be overwritten.
fn load_config(paths: &AppPaths, toasts: &mut Toasts) -> (AppConfig, Option<String>) {
    let file = paths.config_file();
    match AppConfig::load(&file) {
        Ok(config) => (config, None),
        Err(e) => {
            // Never over an earlier broken file.
            let backup = (1..)
                .map(|n| match n {
                    1 => file.with_extension("toml.broken"),
                    n => file.with_extension(format!("toml.broken-{n}")),
                })
                .find(|path| !path.exists())
                .unwrap_or_else(|| file.with_extension("toml.broken"));
            let kept = std::fs::rename(&file, &backup).is_ok();
            toasts.error(if kept {
                tf(
                    "app.config_broken_backup",
                    &[("error", &e), ("path", &backup.display())],
                )
            } else {
                tf("app.config_broken", &[("error", &e)])
            });
            (AppConfig::default(), (!kept).then(|| e.to_string()))
        }
    }
}

/// Present-participle label of a running operation ("Starting").
pub(crate) fn kind_text(kind: OpKind) -> &'static str {
    t(match kind {
        OpKind::Start => "op.running.start",
        OpKind::Stop => "op.running.stop",
        OpKind::Restart => "op.running.restart",
        OpKind::Recreate => "op.running.recreate",
        OpKind::Reset => "op.running.reset",
        OpKind::Remove => "op.running.remove",
        OpKind::RunScripts => "op.running.run_scripts",
        OpKind::SaveSnapshot => "op.running.save_snapshot",
        OpKind::RestoreSnapshot => "op.running.restore_snapshot",
        OpKind::Duplicate => "op.running.duplicate",
        OpKind::ExportDump => "op.running.export_dump",
        OpKind::ImportDump => "op.running.import_dump",
        OpKind::Upgrade => "op.running.upgrade",
    })
}

/// Translation key of the success message (with `{names}`).
fn done_key(kind: OpKind) -> &'static str {
    match kind {
        OpKind::Start => "op.done.start",
        OpKind::Stop => "op.done.stop",
        OpKind::Restart => "op.done.restart",
        OpKind::Recreate => "op.done.recreate",
        OpKind::Reset => "op.done.reset",
        OpKind::Remove => "op.done.remove",
        OpKind::RunScripts => "op.done.run_scripts",
        OpKind::SaveSnapshot => "op.done.save_snapshot",
        OpKind::RestoreSnapshot => "op.done.restore_snapshot",
        OpKind::Duplicate => "op.done.duplicate",
        OpKind::ExportDump => "op.done.export_dump",
        OpKind::ImportDump => "op.done.import_dump",
        OpKind::Upgrade => "op.done.upgrade",
    }
}

fn last_line(text: &str) -> &str {
    text.lines()
        .rev()
        .find(|l| !l.trim().is_empty())
        .unwrap_or(text)
        .trim()
}

/// Checks GitHub for a newer release on a background thread.
fn spawn_update_check(ctx: &egui::Context) -> std::sync::mpsc::Receiver<Option<Release>> {
    let (tx, rx) = std::sync::mpsc::channel();
    let ctx = ctx.clone();
    std::thread::spawn(move || {
        let _ = tx.send(update::check());
        ctx.request_repaint();
    });
    rx
}

/// Whether an operation may leave a server running: `plan` holds its Docker
/// invocations if the app prepared them.
fn starts_server(kind: OpKind, plan: Option<&[Vec<String>]>) -> bool {
    match plan {
        Some(commands) => commands
            .iter()
            .flatten()
            .any(|arg| matches!(arg.as_str(), "up" | "start" | "restart")),
        None => matches!(kind, OpKind::Start | OpKind::Restart | OpKind::Recreate),
    }
}

/// Databases to start when DBDock opens: enabled, marked "Start with
/// DBDock", not running yet and (InterBase) licensed.
pub(crate) fn autostart_ids(
    config: &crate::config::AppConfig,
    statuses: &BTreeMap<DbId, EngineStatus>,
) -> Vec<DbId> {
    config
        .databases
        .iter()
        .filter(|db| db.settings.enabled && db.settings.autostart)
        .filter(|db| db.engine.engine().uses(crate::engines::Field::Autostart))
        .filter(|db| db.engine != EngineId::InterBase || config.interbase_licensed)
        .filter(|db| {
            !statuses
                .get(&db.id)
                .is_some_and(|status| status.is_up() || *status == EngineStatus::LicenseRequired)
        })
        .map(|db| db.id.clone())
        .collect()
}

#[cfg(test)]
mod window_tests;

#[cfg(test)]
mod tests {
    use super::*;
    use crate::config::AppConfig;

    #[test]
    fn autostart_picks_marked_enabled_databases_that_are_down() {
        let mut config = AppConfig::default();
        for id in ["postgres", "mysql", "mariadb", "sqlite", "interbase"] {
            let db = config.database_mut(id).unwrap();
            db.settings.autostart = true;
            db.settings.enabled = true;
        }
        config.database_mut("mariadb").unwrap().settings.enabled = false;
        let mut statuses = BTreeMap::new();
        statuses.insert("postgres".to_owned(), EngineStatus::Stopped);
        statuses.insert("mysql".to_owned(), EngineStatus::Healthy);
        // MySQL already runs, MariaDB is off, SQLite has no server and
        // InterBase has no license yet.
        assert_eq!(autostart_ids(&config, &statuses), ["postgres"]);
        config.interbase_licensed = true;
        assert_eq!(autostart_ids(&config, &statuses), ["postgres", "interbase"]);
        statuses.insert("interbase".to_owned(), EngineStatus::LicenseRequired);
        assert_eq!(autostart_ids(&config, &statuses), ["postgres"]);
    }
}
