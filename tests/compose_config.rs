//! Validates generated compose files with the real Docker CLI.
//!
//! Ignored by default because it needs Docker with the Compose plugin:
//! `cargo test -- --ignored`

use std::process::Command;

use dbdock::compose::{self, ComposeContext, MANUAL_PROFILE};
use dbdock::config::AppConfig;
use dbdock::engines::EngineId;
use dbdock::paths::AppPaths;

fn docker_compose_available() -> bool {
    Command::new("docker")
        .args(["compose", "version"])
        .output()
        .is_ok_and(|o| o.status.success())
}

fn assert_valid(config: &AppConfig) {
    let dir = tempfile::tempdir().expect("temp dir");
    let paths = AppPaths::new(dir.path());
    let file = compose::write_files(config, &ComposeContext::for_host(&paths)).expect("write");
    let output = Command::new("docker")
        .args(["compose", "-p", compose::PROJECT, "-f"])
        .arg(&file)
        .args(["--profile", MANUAL_PROFILE, "config", "-q"])
        .output()
        .expect("run docker compose");
    assert!(
        output.status.success(),
        "docker compose config failed:\n{}\n{}",
        String::from_utf8_lossy(&output.stderr),
        std::fs::read_to_string(&file).unwrap_or_default()
    );
}

#[test]
#[ignore = "requires Docker"]
fn generated_compose_files_are_valid() {
    if !docker_compose_available() {
        eprintln!("docker compose not available, skipping");
        return;
    }

    let mut config = AppConfig::default();
    assert_valid(&config);

    for db in &mut config.databases {
        db.settings.enabled = true;
        match db.engine {
            EngineId::Postgres => {
                db.settings.version = "18".into();
                db.settings.password = "pa$word:#x".into();
            }
            EngineId::MsSql | EngineId::Sqlite => db.settings.seed = false,
            _ => {}
        }
    }
    assert_valid(&config);

    // A second database of every engine that allows one.
    for id in EngineId::ALL {
        if config.can_add(id) {
            let db = config.new_database(id);
            config.databases.push(db);
        }
    }
    assert_valid(&config);
}
