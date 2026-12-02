use super::{defaults, mysql_family_connection, ConnectionInfo, Engine, EngineId, Field};
use crate::compose::{self, ComposeContext, Yaml};
use crate::config::{Database, EngineSettings};
use crate::paths::AppPaths;

pub struct MariaDb;

impl Engine for MariaDb {
    fn id(&self) -> EngineId {
        EngineId::MariaDb
    }

    fn default_settings(&self) -> EngineSettings {
        EngineSettings {
            enabled: true,
            version: "11.4".into(),
            port: 3306,
            database: defaults::DATABASE.into(),
            user: defaults::USER.into(),
            password: defaults::PASSWORD.into(),
            admin_password: defaults::ROOT_PASSWORD.into(),
            seed: true,
            lan_access: false,
            autostart: false,
            memory_mb: 0,
            ..EngineSettings::default()
        }
    }

    fn fields(&self) -> &'static [Field] {
        &[
            Field::Image,
            Field::Version,
            Field::Port,
            Field::Database,
            Field::User,
            Field::Password,
            Field::AdminPassword,
            Field::Seed,
            Field::LanAccess,
            Field::Memory,
            Field::Autostart,
            Field::Timezone,
            Field::Collation,
            Field::Parameters,
        ]
    }

    fn version_suggestions(&self) -> &'static [&'static str] {
        &["11.8", "11.4", "10.11", "10.6"]
    }

    // 10.6 ended in July 2026.
    fn eol_versions(&self) -> &'static [&'static str] {
        &["10.6"]
    }

    fn admin_user(&self) -> Option<&'static str> {
        Some("root")
    }

    fn repository(&self) -> &'static str {
        "mariadb"
    }

    fn collation_suggestions(&self) -> &'static [&'static str] {
        &[
            "utf8mb4_uca1400_ai_ci",
            "utf8mb4_polish_ci",
            "utf8mb4_unicode_ci",
            "utf8mb4_general_ci",
            "utf8mb4_bin",
        ]
    }

    fn parameters_example(&self) -> &'static str {
        "max_connections=300"
    }

    fn server_args(&self, s: &EngineSettings) -> Vec<String> {
        super::mysql_family_args(s)
    }

    fn services(&self, db: &Database, ctx: &ComposeContext<'_>) -> Vec<(String, Yaml)> {
        let s = &db.settings;
        // Seed and the user's scripts, see `compose::write_files`.
        let volumes = vec![
            compose::volume(&db.volumes()[0], "/var/lib/mysql"),
            compose::bind(
                &ctx.paths.init_dir(&db.id),
                "/docker-entrypoint-initdb.d",
                true,
            ),
        ];
        let service = compose::service(self.image(s))
            .with(
                "environment",
                compose::environment([
                    ("MARIADB_DATABASE", s.database.as_str()),
                    ("MARIADB_USER", s.user.as_str()),
                    ("MARIADB_PASSWORD", s.password.as_str()),
                    ("MARIADB_ROOT_PASSWORD", s.admin_password.as_str()),
                ]),
            )
            .with("ports", compose::ports(s, 3306))
            .with("volumes", Yaml::Seq(volumes))
            .with(
                "healthcheck",
                compose::healthcheck("healthcheck.sh --connect --innodb_initialized", 3, 40, 5),
            );
        vec![(db.id.clone(), service)]
    }

    fn volume_suffixes(&self) -> &'static [&'static str] {
        &["data"]
    }

    fn uses_initdb_dir(&self) -> bool {
        true
    }

    fn run_scripts_args(&self, db: &Database) -> Option<Vec<String>> {
        let run =
            "MYSQL_PWD=\"$MARIADB_ROOT_PASSWORD\" mariadb -uroot \"$MARIADB_DATABASE\" < \"$f\"";
        Some(super::exec_args(
            db.service(),
            super::scripts_loop(super::INIT_SCRIPTS, run),
        ))
    }

    fn seed_sql(&self) -> Option<&'static str> {
        Some(include_str!("../../assets/seed/mariadb.sql"))
    }

    fn console_args(&self, db: &Database) -> Option<Vec<String>> {
        let s = &db.settings;
        Some(super::console_exec(
            db.service(),
            &[("MYSQL_PWD", &s.password)],
            &["mariadb", "-u", &s.user, &s.database],
        ))
    }

    fn connection(&self, db: &Database, _paths: &AppPaths) -> ConnectionInfo {
        let s = &db.settings;
        mysql_family_connection("mariadb", s)
    }
}
