//! Drives the real window with `egui_kittest`: clicks and typed text go
//! through the same code as the user's. Docker is not started (unit tests
//! cannot, see [`crate::docker::docker_program`]); results are handed to the
//! app where a test needs one.

use std::path::Path;

use egui_kittest::kittest::Queryable as _;
use egui_kittest::Harness;

use super::*;
use crate::config::Database;

/// The windows open one after another.
static WINDOWS: std::sync::Mutex<()> = std::sync::Mutex::new(());

fn turn() -> std::sync::MutexGuard<'static, ()> {
    WINDOWS.lock().unwrap_or_else(|e| e.into_inner())
}

fn config_with(engines: &[EngineId]) -> AppConfig {
    AppConfig {
        check_updates: false,
        language: Some(Language::En),
        databases: engines.iter().map(|&e| Database::first(e)).collect(),
        ..AppConfig::default()
    }
}

/// The window on the files in `dir`, without a Docker check.
fn window(dir: &Path) -> Harness<'static, DbDockApp> {
    let paths = AppPaths::new(dir);
    let mut harness = Harness::builder()
        .with_size(egui::vec2(1100.0, 900.0))
        .with_max_steps(20)
        .build_eframe(move |cc| DbDockApp::open(cc, paths, Toasts::default(), None));
    ready(&mut harness);
    harness
}

/// Its operations never finish by themselves: their threads stop at the first
/// message, so a test decides when and how they end (see [`finish`]).
fn silent_docker() -> Docker {
    Docker::new(|| loop {
        std::thread::park();
    })
}

/// As if Docker had answered the check.
fn ready(harness: &mut Harness<'static, DbDockApp>) {
    let app = harness.state_mut();
    // Drops the check that runs in the background, and its answer.
    app.docker = silent_docker();
    app.docker_check = Some(DockerCheck::Ready {
        server_version: "1".into(),
        compose_version: "2".into(),
    });
    app.update_statuses();
    harness.run_steps(3);
}

fn window_with(dir: &Path, config: &AppConfig) -> Harness<'static, DbDockApp> {
    config.save(&AppPaths::new(dir).config_file()).unwrap();
    window(dir)
}

fn click(harness: &mut Harness<'static, DbDockApp>, label: &str) {
    harness.get_by_label(label).click();
    harness.run_steps(4);
}

/// The answer of Docker to the newest operation.
fn finish(harness: &mut Harness<'static, DbDockApp>, result: Result<(), String>) {
    let app = harness.state_mut();
    let id = app.operations.last().expect("an operation").id;
    app.on_finished(id, result);
    harness.run_steps(2);
}

fn sqlite_file(harness: &Harness<'static, DbDockApp>) -> PathBuf {
    let app = harness.state();
    let db = app.config.first(EngineId::Sqlite).unwrap();
    crate::engines::sqlite::database_file(db, &app.paths)
}

#[test]
fn a_broken_config_never_replaces_an_earlier_backup() {
    let dir = tempfile::tempdir().unwrap();
    let file = dir.path().join("config.toml");
    for text in ["first [", "second ["] {
        std::fs::write(&file, text).unwrap();
        let (config, unread) = load_config(&AppPaths::new(dir.path()), &mut Toasts::default());
        assert_eq!(config, AppConfig::default());
        assert_eq!(unread, None);
    }
    let read = |name: &str| std::fs::read_to_string(dir.path().join(name)).unwrap();
    assert_eq!(read("config.toml.broken"), "first [");
    assert_eq!(read("config.toml.broken-2"), "second [");
}

#[test]
fn a_config_that_cannot_be_read_is_not_overwritten() {
    let _turn = turn();
    let dir = tempfile::tempdir().unwrap();
    let mut harness = window_with(dir.path(), &config_with(&[EngineId::Redis]));
    harness.state_mut().config_unread = Some("in use".into());
    let before = std::fs::read(dir.path().join("config.toml")).unwrap();
    harness
        .state_mut()
        .apply(&egui::Context::default(), Action::SetStopOnExit(true));
    assert_eq!(
        std::fs::read(dir.path().join("config.toml")).unwrap(),
        before
    );
}

#[test]
fn a_reset_that_cannot_start_keeps_the_sqlite_file() {
    let _turn = turn();
    let dir = tempfile::tempdir().unwrap();
    let mut config = config_with(&[EngineId::Sqlite]);
    config.snapshot_before_reset = false;
    let mut harness = window_with(dir.path(), &config);
    let file = sqlite_file(&harness);
    std::fs::create_dir_all(file.parent().unwrap()).unwrap();
    std::fs::write(&file, "data").unwrap();
    harness.state_mut().docker_check = Some(DockerCheck::NotInstalled);
    assert_eq!(harness.state_mut().reset("sqlite"), None);
    assert!(file.exists(), "deleted although nothing was reset");
    // With Docker it goes.
    ready(&mut harness);
    assert!(harness.state_mut().reset("sqlite").is_some());
    assert!(!file.exists());
}

#[test]
fn a_failed_sqlite_file_can_be_reset() {
    let _turn = turn();
    let dir = tempfile::tempdir().unwrap();
    let mut harness = window_with(dir.path(), &config_with(&[EngineId::Sqlite]));
    // A script failed: the container ended with an error, without a file.
    harness
        .state_mut()
        .statuses
        .insert("sqlite".into(), EngineStatus::Error);
    harness.state_mut().reset("sqlite").unwrap();
    let kind = harness.state().operations.last().unwrap().kind;
    assert_eq!(kind, OpKind::Reset, "there is nothing to snapshot");
}

#[test]
fn renaming_the_sqlite_file_with_a_reset_moves_the_old_one_along() {
    let _turn = turn();
    let dir = tempfile::tempdir().unwrap();
    let config = config_with(&[EngineId::Sqlite]);
    let old = AppPaths::new(dir.path())
        .sqlite_dir("sqlite")
        .join("test.db");
    std::fs::create_dir_all(old.parent().unwrap()).unwrap();
    std::fs::write(&old, "data").unwrap();
    let mut harness = window_with(dir.path(), &config);
    harness.state_mut().apply(
        &egui::Context::default(),
        Action::OpenSettings("sqlite".into()),
    );
    harness
        .state_mut()
        .settings
        .as_mut()
        .unwrap()
        .settings
        .database = "shop.db".into();
    harness.run_steps(3);
    click(&mut harness, "Apply and reset data");
    let app = harness.state();
    assert_eq!(app.operations.last().unwrap().kind, OpKind::SaveSnapshot);
    // The snapshot (of the new name) finds the old data, and the reset
    // deletes it.
    assert_eq!(sqlite_file(&harness).file_name().unwrap(), "shop.db");
    assert!(sqlite_file(&harness).exists());
    assert!(!old.exists());
    finish(&mut harness, Ok(()));
    assert_eq!(
        harness.state().operations.last().unwrap().kind,
        OpKind::Reset
    );
    assert!(!sqlite_file(&harness).exists());
}

#[test]
fn a_snapshot_that_does_not_start_leaves_no_broken_entry() {
    let _turn = turn();
    let dir = tempfile::tempdir().unwrap();
    let mut harness = window_with(dir.path(), &config_with(&[EngineId::Redis]));
    harness.state_mut().docker_check = Some(DockerCheck::NotInstalled);
    harness.state_mut().save_snapshot("redis", "note");
    let app = harness.state();
    let db = app.config.first(EngineId::Redis).unwrap();
    assert!(crate::snapshots::list(&app.paths, db).is_empty());
}

#[test]
fn settings_survive_a_restart() {
    let _turn = turn();
    let dir = tempfile::tempdir().unwrap();
    let mut harness = window_with(dir.path(), &config_with(&[EngineId::Redis]));
    click(&mut harness, "PL");
    assert_eq!(i18n::language(), Language::Pl);
    let ctx = harness.ctx.clone();
    for action in [
        Action::SetTheme(Theme::Light),
        Action::SetView(crate::config::View::List),
        Action::SetStopOnExit(true),
        Action::SetSnapshotBeforeReset(false),
    ] {
        harness.state_mut().apply(&ctx, action);
    }
    harness.run_steps(3);
    let saved = harness.state().config.clone();
    drop(harness);
    let harness = window(dir.path());
    let config = &harness.state().config;
    assert_eq!(*config, saved);
    assert_eq!(config.language, Some(Language::Pl));
    assert_eq!(config.theme, Theme::Light);
    assert!(config.stop_on_exit && !config.snapshot_before_reset);
    assert!(harness.query_by_label("Zatrzymaj wszystkie").is_some());
    i18n::set_language(Language::En);
}

#[test]
fn a_database_is_added_edited_and_removed() {
    let _turn = turn();
    let dir = tempfile::tempdir().unwrap();
    let mut harness = window_with(dir.path(), &config_with(&[EngineId::Postgres]));
    click(&mut harness, "+  Add database");
    click(&mut harness, "Add");
    let app = harness.state();
    assert_eq!(app.config.databases.len(), 2);
    assert_eq!(app.config.databases[1].id, "postgres-2");
    let port = app.config.databases[1].settings.port;
    assert_ne!(port, 5432);
    // Its settings opened; an invalid name cannot be saved.
    {
        let draft = harness.state_mut().settings.as_mut().unwrap();
        draft.name = "Shop".into();
        draft.settings.database = "bad name; drop".into();
    }
    harness.run_steps(2);
    click(&mut harness, "Save");
    assert!(harness.state().settings.is_some(), "saved an invalid name");
    harness
        .state_mut()
        .settings
        .as_mut()
        .unwrap()
        .settings
        .database = "shop".into();
    harness.run_steps(2);
    click(&mut harness, "Save");
    assert!(harness.state().settings.is_none());
    let saved = AppConfig::load(&dir.path().join("config.toml")).unwrap();
    let db = saved.database("postgres-2").unwrap();
    assert_eq!(
        (db.name.as_str(), db.settings.database.as_str()),
        ("Shop", "shop")
    );
    let compose = std::fs::read_to_string(dir.path().join("docker-compose.yml")).unwrap();
    assert!(compose.contains("POSTGRES_DB: \"shop\""));
    // Never created: nothing for Docker to do.
    let ctx = harness.ctx.clone();
    harness
        .state_mut()
        .apply(&ctx, Action::RemoveDatabase("postgres-2".into(), false));
    let saved = AppConfig::load(&dir.path().join("config.toml")).unwrap();
    assert!(saved.database("postgres-2").is_none());
}

#[test]
fn clicking_start_again_and_again_starts_once() {
    let _turn = turn();
    let dir = tempfile::tempdir().unwrap();
    let mut config = config_with(&[EngineId::Redis]);
    config.databases[0].settings.port =
        validate::free_port(&config, "redis", 47_000, validate::is_port_free).unwrap();
    let mut harness = window_with(dir.path(), &config);
    let ctx = harness.ctx.clone();
    for _ in 0..10 {
        harness
            .state_mut()
            .apply(&ctx, Action::Op(OpKind::Start, vec!["redis".into()]));
    }
    assert_eq!(harness.state().operations.len(), 1);
    // The failure of Docker reaches the user, and the card works again.
    finish(&mut harness, Err("line\nno space left on device".into()));
    assert!(harness.state().running_op("redis").is_none());
    assert!(harness
        .query_all_by_label_contains("no space left on device")
        .next()
        .is_some());
}

#[test]
fn every_window_opens_in_both_languages_at_any_size() {
    let _turn = turn();
    let dir = tempfile::tempdir().unwrap();
    let mut harness = window_with(dir.path(), &config_with(&EngineId::ALL));
    let ctx = harness.ctx.clone();
    let mut ids: Vec<DbId> = Vec::new();
    ids.extend(
        harness
            .state()
            .config
            .databases
            .iter()
            .map(|d| d.id.clone()),
    );
    for language in [Language::En, Language::Pl] {
        for size in [egui::vec2(1100.0, 900.0), egui::vec2(400.0, 480.0)] {
            harness.set_size(size);
            harness
                .state_mut()
                .apply(&ctx, Action::SetLanguage(language));
            for view in [crate::config::View::List, crate::config::View::Cards] {
                harness.state_mut().apply(&ctx, Action::SetView(view));
                harness.run_steps(2);
            }
            for id in &ids {
                for action in [
                    Action::OpenSettings(id.clone()),
                    Action::OpenConnection(id.clone()),
                    Action::OpenLogs(id.clone()),
                    Action::OpenSnapshots(id.clone()),
                    Action::ConfirmReset(id.clone()),
                    Action::ConfirmRemove(id.clone()),
                ] {
                    harness.state_mut().apply(&ctx, action);
                    harness.run_steps(2);
                }
                let app = harness.state_mut();
                app.settings = None;
                app.connection_window = None;
                app.logs_window = None;
                app.snapshots_window = None;
                app.confirm_reset = None;
                app.confirm_remove = None;
            }
            harness.state_mut().apply(&ctx, Action::OpenAddDatabase);
            harness.run_steps(2);
            harness.state_mut().add_window = None;
            for check in [
                None,
                Some(DockerCheck::NotInstalled),
                Some(DockerCheck::ComposeMissing),
                Some(DockerCheck::DaemonDown("refused".into())),
            ] {
                harness.state_mut().docker_check = check;
                harness.run_steps(2);
            }
            ready(&mut harness);
        }
    }
    i18n::set_language(Language::En);
}

#[test]
fn a_taken_port_is_offered_another_one() {
    let _turn = turn();
    let dir = tempfile::tempdir().unwrap();
    // Another program on the port.
    let listener = std::net::TcpListener::bind(("127.0.0.1", 0)).unwrap();
    let taken = listener.local_addr().unwrap().port();
    let mut config = config_with(&[EngineId::Redis]);
    config.databases[0].settings.port = taken;
    let mut harness = window_with(dir.path(), &config);
    click(&mut harness, "Start all enabled");
    assert!(harness.state().operations.is_empty(), "started anyway");
    let offer = harness.state().port_window.as_ref().unwrap().busy[0]
        .offer
        .unwrap();
    assert_ne!(offer, taken);
    click(&mut harness, &tf("ports.use_one", &[("port", &offer)]));
    assert_eq!(harness.state().operations.len(), 1);
    let saved = AppConfig::load(&dir.path().join("config.toml")).unwrap();
    assert_eq!(saved.databases[0].settings.port, offer);
}

#[test]
fn databases_are_duplicated_moved_disabled_and_grouped() {
    let _turn = turn();
    let dir = tempfile::tempdir().unwrap();
    let mut config = config_with(&[EngineId::Postgres, EngineId::Redis]);
    config.databases[1].group = "shop".into();
    let mut harness = window_with(dir.path(), &config);
    let ctx = harness.ctx.clone();
    for action in [
        Action::DuplicateDatabase("redis".into()),
        Action::MoveDatabase("redis".into(), -1),
        Action::SetEnabled("postgres".into(), false),
    ] {
        harness.state_mut().apply(&ctx, action);
    }
    harness.run_steps(3);
    let saved = AppConfig::load(&dir.path().join("config.toml")).unwrap();
    assert_eq!(saved.databases[0].id, "redis");
    assert!(!saved.database("postgres").unwrap().settings.enabled);
    let copy = saved.database("redis-2").unwrap();
    assert_eq!(copy.group, "shop");
    assert_ne!(
        copy.settings.port,
        saved.database("redis").unwrap().settings.port
    );
    // The filter hides the other databases.
    let postgres = saved.database("postgres").unwrap().name.clone();
    assert!(harness.query_by_label(&postgres).is_some());
    harness.state_mut().group_filter = Some("shop".into());
    harness.run_steps(3);
    assert!(harness.query_by_label(&postgres).is_none());
}

#[test]
fn a_file_that_is_no_database_setup_adds_nothing() {
    let dir = tempfile::tempdir().unwrap();
    for (name, bytes) in [
        ("empty.toml", &b""[..]),
        ("broken.toml", b"x = ["),
        ("binary.toml", b"\xff\x00\xfe"),
    ] {
        let file = dir.path().join(name);
        std::fs::write(&file, bytes).unwrap();
        assert!(
            crate::setup::read(&file).map_or(true, |entries| entries.is_empty()),
            "{name}"
        );
    }
}

#[test]
fn the_footer_opens_the_licenses() {
    let _turn = turn();
    let dir = tempfile::tempdir().unwrap();
    let mut harness = window_with(dir.path(), &config_with(&[EngineId::Redis]));
    click(&mut harness, "Licenses");
    harness.get_by_label_contains("Copyright (c) 2026");
}

/// A SQL Server container that runs.
fn running_mssql() -> ContainerState {
    serde_json::from_str(
        r#"{"Service":"mssql","State":"running","Health":"healthy","Image":"mcr.microsoft.com/mssql/server:2022-latest"}"#,
    )
    .unwrap()
}

const ACCEPT: &str = "I accept the license terms";

#[test]
fn sql_server_starts_only_after_the_terms_are_accepted() {
    let _turn = turn();
    let dir = tempfile::tempdir().unwrap();
    let mut config = config_with(&[EngineId::MsSql, EngineId::Redis]);
    for db in &mut config.databases {
        db.settings.port = 47_300 + db.engine as u16;
    }
    let mut harness = window_with(dir.path(), &config);
    let compose = harness.state().paths.compose_file();
    let ctx = harness.ctx.clone();
    harness.state_mut().apply(&ctx, Action::StartAllEnabled);
    harness.run_steps(3);
    // Redis does not wait for the answer.
    let app = harness.state();
    assert_eq!(app.operations.len(), 1);
    assert_eq!(app.operations[0].engines, ["redis"]);
    harness.get_by_label("License terms by version and edition (Microsoft)");
    click(&mut harness, "Cancel");
    assert!(harness.state().terms_window.is_none());
    assert_eq!(harness.state().operations.len(), 1);
    assert!(!harness.state().config.mssql_terms_accepted);
    let text = std::fs::read_to_string(&compose).unwrap();
    assert!(text.contains("ACCEPT_EULA: null"), "{text}");

    let start = Action::Op(OpKind::Start, vec!["mssql".into()]);
    harness.state_mut().apply(&ctx, start.clone());
    harness.run_steps(3);
    click(&mut harness, ACCEPT);
    let app = harness.state();
    assert!(app.terms_window.is_none());
    assert_eq!(app.operations.len(), 2);
    assert_eq!(app.operations[1].engines, ["mssql"]);
    let text = std::fs::read_to_string(&compose).unwrap();
    assert!(text.contains("ACCEPT_EULA: \"Y\""), "{text}");
    let saved = AppConfig::load(&AppPaths::new(dir.path()).config_file()).unwrap();
    assert!(saved.mssql_terms_accepted);
}

#[test]
fn no_way_to_start_sql_server_goes_around_the_terms() {
    let _turn = turn();
    let dir = tempfile::tempdir().unwrap();
    let mut config = config_with(&[EngineId::MsSql]);
    config.databases[0].settings.autostart = true;
    config.databases[0].group = "work".into();
    config.snapshot_before_reset = false;
    let mut harness = window_with(dir.path(), &config);
    let ctx = harness.ctx.clone();
    let id = || "mssql".to_owned();
    let app = harness.state_mut();
    // It runs from before an update, with data.
    app.containers = vec![running_mssql()];
    app.update_statuses();
    assert!(app.server_up("mssql"));
    let db = app.db("mssql").unwrap().clone();
    let snapshot = crate::snapshots::prepare(&app.paths, &db, "2022-latest", "", false).unwrap();
    let file = dir.path().join("dump.sql");
    std::fs::write(&file, "select 1").unwrap();
    let actions = [
        Action::StartAllEnabled,
        Action::StartGroup("work".into(), true),
        Action::Op(OpKind::Start, vec![id()]),
        Action::Op(OpKind::Restart, vec![id()]),
        Action::Op(OpKind::Recreate, vec![id()]),
        Action::StartAnyway(OpKind::Start, vec![id()]),
        Action::SaveSnapshot(id(), String::new()),
        Action::RestoreSnapshot(id(), snapshot.name.clone()),
        Action::DuplicateDatabase(id()),
        Action::ExportDump(id()),
        Action::ImportConfirmed(id(), file, false),
    ];
    for action in actions {
        app.apply(&ctx, action.clone());
        assert!(app.terms_window.take().is_some(), "{action:?}");
        assert!(app.operations.is_empty(), "{action:?}");
        assert_eq!(app.config.databases.len(), 1, "{action:?}");
    }
    app.containers.clear();
    app.update_statuses();
    app.autostart();
    assert!(app.terms_window.take().is_some());
    let up = vec![crate::dumps::up_command(&app.paths.compose_file(), &db)];
    assert_eq!(app.start_planned(OpKind::Upgrade, "mssql", up), None);
    assert!(app.terms_window.take().is_some());
    assert!(app.operations.is_empty());

    // Stopping and deleting need no terms.
    app.apply(&ctx, Action::Op(OpKind::Stop, vec![id()]));
    assert!(app.terms_window.is_none());
    assert_eq!(app.operations.len(), 1);
    finish(&mut harness, Ok(()));
    harness
        .state_mut()
        .apply(&ctx, Action::ResetConfirmed(id()));
    assert!(harness.state().terms_window.is_none());
    assert_eq!(harness.state().operations.len(), 2);
}

#[test]
fn settings_that_start_sql_server_wait_for_the_terms() {
    let _turn = turn();
    let dir = tempfile::tempdir().unwrap();
    let mut config = config_with(&[EngineId::MsSql]);
    config.snapshot_before_reset = false;
    let mut harness = window_with(dir.path(), &config);
    let app = harness.state_mut();
    app.containers = vec![running_mssql()];
    app.update_statuses();
    let mut draft = SettingsDraft::new(app.db("mssql").unwrap());
    draft.name = "Shop".into();
    app.settings = Some(draft);
    app.terms_window = Some(TermsWindow::new(Resume::Settings(
        SettingsOutcome::SaveAndReset,
    )));
    harness.run_steps(3);
    // Nothing is saved or deleted while the question is open.
    assert_ne!(harness.state().db("mssql").unwrap().name, "Shop");
    assert!(harness.state().operations.is_empty());
    click(&mut harness, ACCEPT);
    let app = harness.state();
    assert_eq!(app.db("mssql").unwrap().name, "Shop");
    assert_eq!(app.operations[0].kind, OpKind::Reset);
    assert_eq!(app.operations[0].then, [OpKind::Start]);
    assert!(app.settings.is_none());
}

/// Against a real Docker, in a project of its own:
/// `DBDOCK_PROJECT=dbdock-test cargo test -- --ignored with_docker`.
mod with_docker {
    use super::*;

    /// Runs frames until `done`, at most `seconds`.
    fn wait(
        harness: &mut Harness<'static, DbDockApp>,
        seconds: u64,
        what: &str,
        done: impl Fn(&DbDockApp) -> bool,
    ) {
        let deadline = Instant::now() + Duration::from_secs(seconds);
        while !done(harness.state()) {
            let output = harness.state().operations.last().map(|o| o.output.clone());
            assert!(Instant::now() < deadline, "{what}: {output:?}");
            harness.step();
            std::thread::sleep(Duration::from_millis(50));
        }
    }

    /// Applies `action` and waits for the operations it starts.
    fn act(harness: &mut Harness<'static, DbDockApp>, action: Action) -> Result<(), String> {
        let ctx = harness.ctx.clone();
        harness.state_mut().apply(&ctx, action);
        wait(harness, 180, "operation", |app| !app.any_running());
        let last = harness.state().operations.last().unwrap();
        last.result.clone().unwrap()
    }

    fn healthy(harness: &mut Harness<'static, DbDockApp>, id: &str) {
        wait(harness, 120, "healthy", |app| {
            app.status(id) == EngineStatus::Healthy
        });
    }

    fn exec(harness: &Harness<'static, DbDockApp>, service: &str, command: &str) -> String {
        let file = harness.state().paths.compose_file();
        let args =
            crate::docker::compose_args(&file, &["exec", "-T", service, "sh", "-c", command]);
        let out = crate::docker::run(&args, Duration::from_secs(30)).unwrap();
        format!("{}{}", out.stdout, out.stderr).trim().to_owned()
    }

    fn open(dir: &Path, engine: EngineId) -> Harness<'static, DbDockApp> {
        assert_ne!(
            crate::compose::PROJECT,
            "dbdock",
            "set DBDOCK_PROJECT, or this would touch your own databases"
        );
        let mut config = config_with(&[engine]);
        let settings = &mut config.databases[0].settings;
        settings.password = "-p$a$$w%#&!(x)*~=@:/?<>|^,{}[]Z9".into();
        config.databases[0].settings.port =
            validate::free_port(&config, engine.key(), 47_100, validate::is_port_free).unwrap();
        config.save(&AppPaths::new(dir).config_file()).unwrap();
        let paths = AppPaths::new(dir);
        let mut harness = Harness::builder()
            .with_size(egui::vec2(1100.0, 900.0))
            .build_eframe(move |cc| DbDockApp::open(cc, paths, Toasts::default(), None));
        wait(&mut harness, 60, "Docker", |app| {
            app.docker_check.as_ref().is_some_and(DockerCheck::is_ready)
        });
        harness
    }

    #[test]
    #[ignore = "needs Docker and DBDOCK_PROJECT"]
    fn snapshots_resets_and_removal_of_redis() {
        let _turn = turn();
        let root = tempfile::tempdir().unwrap();
        // Everything a folder name may hold on Windows.
        let dir = root.path().join("zażółć $HOME, 1");
        let mut harness = open(&dir, EngineId::Redis);
        let id = || "redis".to_owned();
        act(&mut harness, Action::Op(OpKind::Start, vec![id()])).unwrap();
        healthy(&mut harness, "redis");
        exec(&harness, "redis", "redis-cli set k before");
        act(&mut harness, Action::SaveSnapshot(id(), "note".into())).unwrap();
        healthy(&mut harness, "redis");
        exec(&harness, "redis", "redis-cli set k after");

        // A damaged archive does not cost the current data.
        let db = harness.state().db("redis").unwrap().clone();
        let paths = harness.state().paths.clone();
        let snapshot = crate::snapshots::list(&paths, &db).remove(0);
        let archive = snapshot.dir.join("redis-data.tar.gz");
        let good = std::fs::read(&archive).unwrap();
        std::fs::write(&archive, &good[..good.len() / 2]).unwrap();
        let restore = Action::RestoreSnapshot(id(), snapshot.name.clone());
        act(&mut harness, restore.clone()).unwrap_err();
        assert_eq!(exec(&harness, "redis", "redis-cli get k"), "after");
        std::fs::write(&archive, good).unwrap();
        act(&mut harness, restore).unwrap();
        healthy(&mut harness, "redis");
        assert_eq!(exec(&harness, "redis", "redis-cli get k"), "before");

        // A reset saves a snapshot, then deletes this volume only.
        act(&mut harness, Action::ResetConfirmed(id())).unwrap();
        assert_eq!(crate::snapshots::list(&paths, &db).len(), 2);
        act(&mut harness, Action::Op(OpKind::Start, vec![id()])).unwrap();
        healthy(&mut harness, "redis");
        assert_eq!(exec(&harness, "redis", "redis-cli get k"), "");
        act(&mut harness, Action::RemoveDatabase(id(), true)).unwrap();
        assert!(harness.state().db("redis").is_none());
        assert!(!paths.snapshots_dir("redis").exists());
    }

    #[test]
    #[ignore = "needs Docker and DBDOCK_PROJECT"]
    fn an_imported_firebird_backup_belongs_to_the_user() {
        let _turn = turn();
        let dir = tempfile::tempdir().unwrap();
        let mut harness = open(dir.path(), EngineId::Firebird);
        let id = || "firebird".to_owned();
        act(&mut harness, Action::Op(OpKind::Start, vec![id()])).unwrap();
        healthy(&mut harness, "firebird");
        let state = harness.state();
        let db = state.db("firebird").unwrap().clone();
        let (paths, file) = (state.paths.clone(), dir.path().join("dump.fbk"));
        let export =
            crate::dumps::export_commands(&paths, &paths.compose_file(), &db, &file).unwrap();
        for args in export {
            let out = crate::docker::run(&args, Duration::from_secs(60)).unwrap();
            assert!(out.success, "{}", out.error_text());
        }
        act(&mut harness, Action::ImportConfirmed(id(), file, true)).unwrap();
        let sql = "echo 'create table t (a int); commit; insert into t values (7); \
                   select a from t;' | /opt/firebird/bin/isql -b -q -user \"$FIREBIRD_USER\" \
                   -password \"$FIREBIRD_PASSWORD\" localhost:/var/lib/firebird/data/testdb.fdb";
        let out = exec(&harness, "firebird", sql);
        assert!(out.contains('7') && !out.contains("permission"), "{out}");
        act(&mut harness, Action::RemoveDatabase(id(), true)).unwrap();
    }
}
