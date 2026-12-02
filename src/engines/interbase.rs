use super::{defaults, ConnectionInfo, Engine, EngineId, Field, HOST};
use crate::compose::{self, ComposeContext, Yaml, MANUAL_PROFILE};
use crate::config::{Database, EngineSettings};
use crate::paths::AppPaths;

pub struct InterBase;

/// Installation folder; also where databases should live, because it is a
/// persistent volume.
pub const HOME: &str = "/opt/interbase";

/// Path to `isql` inside the container.
pub const ISQL: &str = "/opt/interbase/bin/isql";

/// Interactive license manager of the image.
pub const LICENSE_MANAGER: &str = "/opt/interbase/bin/LicenseManagerLauncher";

/// Exit code of the container when no license is registered (`EX_CONFIG`).
/// Without it the image's `ibstart.sh` would sit in the license manager
/// menu, which looks like a running server that refuses every connection.
pub const LICENSE_MISSING_EXIT: i64 = 78;
/// Volume with the registered license. It has a fixed name, so the license
/// survives "Reset data" and removing and adding the database again.
pub const LICENSE_VOLUME: &str = "interbase-license";

/// Starts the server only if the license manager saved a registered license
/// (`.<serial>.slip`, the same test `ibstart.sh` makes).
fn start_command() -> String {
    format!(
        "if ls -a {HOME}/license/.[0-9]*.slip >/dev/null 2>&1; then exec ./ibstart.sh; fi; \
         echo 'DBDock: no InterBase license is registered, use Set up license in DBDock.' >&2; \
         exit {LICENSE_MISSING_EXIT}"
    )
}

/// Path of the database file inside the container.
pub fn database_path(s: &EngineSettings) -> String {
    format!("{HOME}/{}.ib", s.database)
}

impl Engine for InterBase {
    fn id(&self) -> EngineId {
        EngineId::InterBase
    }

    fn default_settings(&self) -> EngineSettings {
        EngineSettings {
            // Needs a (free) license registered interactively first.
            enabled: false,
            version: "2020.4".into(),
            port: 3051,
            database: defaults::DATABASE.into(),
            user: String::new(),
            password: String::new(),
            admin_password: defaults::SYSDBA_PASSWORD.into(),
            seed: false,
            lan_access: false,
            autostart: false,
            memory_mb: 0,
            ..EngineSettings::default()
        }
    }

    fn fields(&self) -> &'static [Field] {
        &[
            Field::Version,
            Field::Port,
            Field::Database,
            Field::AdminPassword,
            Field::LanAccess,
            Field::Memory,
            Field::Autostart,
        ]
    }

    fn version_suggestions(&self) -> &'static [&'static str] {
        &["2020.4", "2020", "latest"]
    }

    fn admin_user(&self) -> Option<&'static str> {
        Some("SYSDBA")
    }

    fn repository(&self) -> &'static str {
        "radstudio/interbase"
    }

    fn services(&self, db: &Database, _ctx: &ComposeContext<'_>) -> Vec<(String, Yaml)> {
        let s = &db.settings;
        let service = compose::service(self.image(s))
            .with("platform", "linux/amd64")
            // Never started by a plain `docker compose up`: the license
            // manager has to run interactively first.
            .with("profiles", Yaml::strings([MANUAL_PROFILE]))
            .with(
                "command",
                Yaml::strings(["/bin/sh".to_owned(), "-c".into(), start_command()]),
            )
            .with("ports", compose::ports(s, 3050))
            .with(
                "volumes",
                Yaml::Seq(vec![
                    compose::volume(&db.volumes()[0], HOME),
                    compose::volume(LICENSE_VOLUME, "/opt/interbase/license"),
                ]),
            )
            .with("stdin_open", true)
            .with("tty", true)
            // Healthy once the server accepts connections on its port.
            .with(
                "healthcheck",
                compose::healthcheck("bash -c '</dev/tcp/127.0.0.1/3050'", 3, 20, 5),
            );
        vec![(db.id.clone(), service)]
    }

    fn volume_suffixes(&self) -> &'static [&'static str] {
        &["data"]
    }

    fn kept_volumes(&self) -> &'static [&'static str] {
        &[LICENSE_VOLUME]
    }

    // One license, one server: the wizard and the license volume are shared.
    fn max_databases(&self) -> Option<usize> {
        Some(1)
    }

    // No init mechanism: databases are created by hand with isql.
    fn custom_scripts(&self) -> bool {
        false
    }

    fn amd64_only(&self) -> bool {
        true
    }

    fn console_args(&self, db: &Database) -> Option<Vec<String>> {
        // Starts without a database: the user connects or creates one.
        Some(super::console_exec(
            db.service(),
            &[],
            &[
                ISQL,
                "-user",
                "SYSDBA",
                "-password",
                &db.settings.admin_password,
            ],
        ))
    }

    fn connection(&self, db: &Database, _paths: &AppPaths) -> ConnectionInfo {
        let s = &db.settings;
        let path = database_path(s);
        ConnectionInfo::server(s, path.clone(), "SYSDBA", &s.admin_password)
            .with("InterBase", format!("{HOST}/{}:{path}", s.port))
            .with(
                "JDBC (InterClient)",
                format!("jdbc:interbase://{HOST}:{}/{path}", s.port),
            )
    }
}
