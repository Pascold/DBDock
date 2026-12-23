use super::{defaults, ConnectionInfo, Engine, EngineId, Field, HOST};
use crate::compose::{self, ComposeContext, Yaml};
use crate::config::{Database, EngineSettings};
use crate::paths::AppPaths;

pub struct MsSql;

/// Creates the database, the login and the user. Runs on every start, so
/// password changes are applied to an existing login too.
const INIT_SQL: &str = include_str!("../../assets/seed/mssql-init.sql");

/// Accepts Microsoft's license terms when set, whatever its value.
pub const TERMS_VARIABLE: &str = "ACCEPT_EULA";

const SQLCMD: &str = "/opt/mssql-tools18/bin/sqlcmd";

impl Engine for MsSql {
    fn id(&self) -> EngineId {
        EngineId::MsSql
    }

    fn default_settings(&self) -> EngineSettings {
        EngineSettings {
            enabled: true,
            version: "2022-latest".into(),
            port: 1433,
            database: defaults::DATABASE.into(),
            user: defaults::USER.into(),
            password: defaults::PASSWORD.into(),
            admin_password: defaults::SA_PASSWORD.into(),
            seed: true,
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
            Field::User,
            Field::Password,
            Field::AdminPassword,
            Field::Seed,
            Field::LanAccess,
            Field::Memory,
            Field::Autostart,
            Field::Timezone,
            Field::Collation,
        ]
    }

    fn version_suggestions(&self) -> &'static [&'static str] {
        &["2025-latest", "2022-latest", "2019-latest"]
    }

    fn admin_user(&self) -> Option<&'static str> {
        Some("sa")
    }

    fn repository(&self) -> &'static str {
        "mcr.microsoft.com/mssql/server"
    }

    fn collation_suggestions(&self) -> &'static [&'static str] {
        &[
            "SQL_Latin1_General_CP1_CI_AS",
            "Polish_CI_AS",
            "Latin1_General_100_CI_AS_SC_UTF8",
            "Polish_100_CI_AS_SC_UTF8",
        ]
    }

    fn server_env(&self, s: &EngineSettings) -> Vec<(&'static str, String)> {
        let mut env = Vec::new();
        for (name, value) in [("TZ", &s.timezone), ("MSSQL_COLLATION", &s.collation)] {
            if !value.trim().is_empty() {
                env.push((name, value.trim().to_owned()));
            }
        }
        env
    }

    fn services(&self, db: &Database, ctx: &ComposeContext<'_>) -> Vec<(String, Yaml)> {
        let s = &db.settings;
        let server = compose::service(self.image(s))
            .with("platform", "linux/amd64")
            .with(
                "environment",
                // Without a value Compose passes the variable of the shell on,
                // or none at all, and SQL Server refuses to start. An empty
                // value would count as accepted. See `compose::generate`.
                Yaml::map()
                    .with(TERMS_VARIABLE, Yaml::Null)
                    .with("MSSQL_PID", "Developer")
                    .with("MSSQL_SA_PASSWORD", compose::escape(&s.admin_password)),
            )
            .with("ports", compose::ports(s, 1433))
            .with(
                "volumes",
                Yaml::Seq(vec![compose::volume(&db.volumes()[0], "/var/opt/mssql")]),
            )
            .with(
                "healthcheck",
                compose::healthcheck(
                    &format!(
                        "{SQLCMD} -S localhost -U sa -P \"$$MSSQL_SA_PASSWORD\" -C -b \
                         -Q \"SELECT 1\" -o /dev/null"
                    ),
                    5,
                    60,
                    15,
                ),
            );

        // SQL Server images have no init-script folder, so a one-shot
        // container creates the database and the user once the server is up.
        let server_name = db.service();
        let sqlcmd =
            format!("{SQLCMD} -S {server_name} -U sa -P \"$$MSSQL_SA_PASSWORD\" -C -b -f 65001");
        // This container runs on every start. The user's scripts run only
        // when it has just created the database, like the initdb folders of
        // the other images. The name is a validated identifier.
        let mut script = format!(
            "set -e\n\
             existed=$$({sqlcmd} -h -1 -W -Q \"SET NOCOUNT ON; \
             SELECT COUNT(*) FROM sys.databases WHERE name = N'$$DBDOCK_DB'\" | tr -d '[:space:]')\n\
             {sqlcmd} -i /dbdock/mssql-init.sql\n"
        );
        if s.seed {
            script.push_str(&format!(
                "{sqlcmd} -d \"$$DBDOCK_DB\" -i /dbdock/mssql.sql\n"
            ));
        }
        script.push_str(&format!(
            "if [ \"$$existed\" = 0 ]; then\n  \
               for f in /dbdock-scripts/*.sql; do\n    \
                 [ -e \"$$f\" ] || continue\n    \
                 echo \"DBDock: running $$f\"\n    \
                 {sqlcmd} -d \"$$DBDOCK_DB\" -i \"$$f\"\n  \
               done\n\
             fi\n"
        ));
        script.push_str("echo \"DBDock: database $$DBDOCK_DB is ready\"\n");

        let init = compose::service(self.image(s))
            .with("platform", "linux/amd64")
            .with(
                "environment",
                compose::environment([
                    ("MSSQL_SA_PASSWORD", s.admin_password.as_str()),
                    ("DBDOCK_DB", s.database.as_str()),
                    ("DBDOCK_USER", s.user.as_str()),
                    ("DBDOCK_PASSWORD", s.password.as_str()),
                ]),
            )
            .with(
                "volumes",
                Yaml::Seq(vec![
                    compose::bind(&ctx.paths.seed_dir(), "/dbdock", true),
                    compose::bind(&ctx.paths.scripts_dir(&db.id), "/dbdock-scripts", true),
                ]),
            )
            .with("entrypoint", Yaml::strings(["/bin/bash", "-c", &script]))
            .with(
                "depends_on",
                Yaml::map().with(
                    db.service(),
                    Yaml::map().with("condition", "service_healthy"),
                ),
            )
            .with("restart", "no");

        let services = db.services();
        vec![(services[0].clone(), server), (services[1].clone(), init)]
    }

    fn volume_suffixes(&self) -> &'static [&'static str] {
        &["data"]
    }

    // The init container has the scripts mounted and reaches the server.
    fn run_scripts_args(&self, db: &Database) -> Option<Vec<String>> {
        let run = format!(
            "{SQLCMD} -S {} -U sa -P \"$MSSQL_SA_PASSWORD\" -C -b -f 65001 \
             -d \"$DBDOCK_DB\" -i \"$f\"",
            db.service()
        );
        Some(super::run_args(
            &db.services()[1],
            "/bin/bash",
            super::scripts_loop("/dbdock-scripts/*.sql", &run),
        ))
    }

    fn service_suffixes(&self) -> &'static [&'static str] {
        &["", "-init"]
    }

    fn seed_sql(&self) -> Option<&'static str> {
        Some(include_str!("../../assets/seed/mssql.sql"))
    }

    fn helper_files(&self) -> &'static [(&'static str, &'static str)] {
        &[("mssql-init.sql", INIT_SQL)]
    }

    fn amd64_only(&self) -> bool {
        true
    }

    fn console_args(&self, db: &Database) -> Option<Vec<String>> {
        let s = &db.settings;
        Some(super::console_exec(
            db.service(),
            &[],
            &[
                SQLCMD,
                "-C",
                "-S",
                "localhost",
                "-U",
                &s.user,
                "-P",
                &s.password,
                "-d",
                &s.database,
            ],
        ))
    }

    fn min_memory_mb(&self) -> u32 {
        2048
    }

    fn connection(&self, db: &Database, _paths: &AppPaths) -> ConnectionInfo {
        let s = &db.settings;
        ConnectionInfo::server(s, s.database.clone(), &s.user, &s.password)
            .with(
                "ADO.NET",
                format!(
                    "Server={HOST},{};Database={};User Id={};Password={};TrustServerCertificate=True",
                    s.port, s.database, s.user, s.password
                ),
            )
            .with(
                "JDBC",
                format!(
                    "jdbc:sqlserver://{HOST}:{};databaseName={};encrypt=true;trustServerCertificate=true",
                    s.port, s.database
                ),
            )
            .with(
                "sqlcmd",
                format!(
                    "sqlcmd -S {HOST},{} -d {} -U {} -P \"{}\" -C",
                    s.port, s.database, s.user, s.password
                ),
            )
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ado_net_string_trusts_the_certificate() {
        let info = MsSql.connection(&Database::first(MsSql.id()), &AppPaths::new("/x"));
        assert_eq!(
            info.strings[0].1,
            "Server=localhost,1433;Database=testdb;User Id=tester;Password=tester123;\
             TrustServerCertificate=True"
        );
    }
}
