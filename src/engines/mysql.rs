use super::{defaults, mysql_family_connection, ConnectionInfo, Engine, EngineId, Field, Variant};
use crate::compose::{self, ComposeContext, Yaml};
use crate::config::{Database, EngineSettings};
use crate::paths::AppPaths;

pub struct MySql;

impl Engine for MySql {
    fn id(&self) -> EngineId {
        EngineId::MySql
    }

    fn default_settings(&self) -> EngineSettings {
        EngineSettings {
            enabled: true,
            version: "8.4".into(),
            port: 3307,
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
        &["9", "8.4", "8.0"]
    }

    // 8.0 ended in April 2026.
    fn eol_versions(&self) -> &'static [&'static str] {
        &["8.0"]
    }

    fn admin_user(&self) -> Option<&'static str> {
        Some("root")
    }

    fn repository(&self) -> &'static str {
        "mysql"
    }

    fn variants(&self) -> &'static [Variant] {
        &[Variant {
            repository: "percona/percona-server",
            label: "Percona Server",
            tags: &["8.4", "8.0"],
            init_sql: "",
            extensions: &[],
        }]
    }

    fn collation_suggestions(&self) -> &'static [&'static str] {
        &[
            "utf8mb4_0900_ai_ci",
            "utf8mb4_pl_0900_ai_ci",
            "utf8mb4_0900_as_cs",
            "utf8mb4_unicode_ci",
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
                    ("MYSQL_DATABASE", s.database.as_str()),
                    ("MYSQL_USER", s.user.as_str()),
                    ("MYSQL_PASSWORD", s.password.as_str()),
                    ("MYSQL_ROOT_PASSWORD", s.admin_password.as_str()),
                ]),
            )
            .with("ports", compose::ports(s, 3306))
            .with("volumes", Yaml::Seq(volumes))
            .with(
                "healthcheck",
                // The temporary server used for initialisation runs with
                // networking disabled, so TCP succeeds only for the real one.
                compose::healthcheck(
                    "mysqladmin ping -h 127.0.0.1 -u root -p\"$$MYSQL_ROOT_PASSWORD\" --silent",
                    3,
                    40,
                    5,
                ),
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
        let run = "MYSQL_PWD=\"$MYSQL_ROOT_PASSWORD\" mysql -uroot \"$MYSQL_DATABASE\" < \"$f\"";
        Some(super::exec_args(
            db.service(),
            super::scripts_loop(super::INIT_SCRIPTS, run),
        ))
    }

    fn seed_sql(&self) -> Option<&'static str> {
        Some(include_str!("../../assets/seed/mysql.sql"))
    }

    fn console_args(&self, db: &Database) -> Option<Vec<String>> {
        let s = &db.settings;
        Some(super::console_exec(
            db.service(),
            &[("MYSQL_PWD", &s.password)],
            &["mysql", "-u", &s.user, &s.database],
        ))
    }

    fn connection(&self, db: &Database, _paths: &AppPaths) -> ConnectionInfo {
        let s = &db.settings;
        mysql_family_connection("mysql", s)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn connection_strings() {
        let info = MySql.connection(&Database::first(MySql.id()), &AppPaths::new("/x"));
        assert_eq!(
            info.strings,
            vec![
                (
                    "URL",
                    "mysql://tester:tester123@localhost:3307/testdb".to_owned()
                ),
                ("JDBC", "jdbc:mysql://localhost:3307/testdb".to_owned()),
                (
                    "ADO.NET",
                    "Server=localhost;Port=3307;Database=testdb;Uid=tester;Pwd=tester123"
                        .to_owned()
                ),
            ]
        );
    }
}
