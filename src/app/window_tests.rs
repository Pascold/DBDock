//! Drives the real window with `egui_kittest`: clicks and typed text go
//! through the same code as the user's. Docker is not started (unit tests
//! cannot, see [`crate::docker::docker_program`]); results are handed to the
//! app where a test needs one.

use std::path::Path;

use egui_kittest::kittest::Queryable as _;
use egui_kittest::Harness;

use super::*;
use crate::config::Database;

/// The language is global, so tests that look for texts take turns.
static LANGUAGE: std::sync::Mutex<()> = std::sync::Mutex::new(());

fn turn() -> std::sync::MutexGuard<'static, ()> {
    LANGUAGE.lock().unwrap_or_else(|e| e.into_inner())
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

/// As if Docker had answered the check.
fn ready(harness: &mut Harness<'static, DbDockApp>) {
    let app = harness.state_mut();
    // Drops the check that runs in the background, and its answer.
    app.docker = Docker::new(|| {});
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
    app.docker = Docker::new(|| {});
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
