use super::{defaults, ConnectionInfo, Engine, EngineId, Field, HOST};
use crate::compose::{self, ComposeContext, Yaml};
use crate::config::{Database, EngineSettings};
use crate::paths::AppPaths;

pub struct Firebird;

const DATA_DIR: &str = "/var/lib/firebird/data";

/// Path of the database file inside the container.
pub fn database_path(s: &EngineSettings) -> String {
    format!("{DATA_DIR}/{}.fdb", s.database)
}

const DATABASES_CONF: &str = "/opt/firebird/databases.conf";

/// Entrypoint that registers the database name as an alias, so clients can
/// connect to `testdb` instead of the full file path, then runs the image's
/// own entrypoint. `databases.conf` is not in a volume: the alias is added
/// once per container. The name is a validated identifier, safe in shell.
fn entrypoint(s: &EngineSettings) -> Yaml {
    let alias = format!("{} = {}", s.database, database_path(s));
    let script = format!(
        "grep -qx '{alias}' {DATABASES_CONF} || echo '{alias}' >> {DATABASES_CONF}; \
         exec entrypoint.sh firebird"
    );
    Yaml::strings([
        "tini".to_owned(),
        "--".into(),
        "sh".into(),
        "-c".into(),
        script,
    ])
}

impl Engine for Firebird {
    fn id(&self) -> EngineId {
        EngineId::Firebird
    }

    fn default_settings(&self) -> EngineSettings {
        EngineSettings {
            enabled: true,
            version: "5".into(),
            port: 3050,
            database: defaults::DATABASE.into(),
            user: defaults::USER.into(),
            password: defaults::PASSWORD.into(),
            admin_password: defaults::SYSDBA_PASSWORD.into(),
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
        ]
    }

    fn version_suggestions(&self) -> &'static [&'static str] {
        &["5", "4", "3"]
    }

    fn admin_user(&self) -> Option<&'static str> {
        Some("SYSDBA")
    }

    fn repository(&self) -> &'static str {
        "firebirdsql/firebird"
    }

    fn services(&self, db: &Database, ctx: &ComposeContext<'_>) -> Vec<(String, Yaml)> {
        let s = &db.settings;
        let file_name = format!("{}.fdb", s.database);
        // Seed and the user's scripts, see `compose::write_files`.
        let volumes = vec![
            compose::volume(&db.volumes()[0], DATA_DIR),
            compose::bind(
                &ctx.paths.init_dir(&db.id),
                "/docker-entrypoint-initdb.d",
                true,
            ),
        ];
        let health = format!(
            "echo 'SELECT 1 FROM RDB$$DATABASE;' | /opt/firebird/bin/isql -b -q \
             -user SYSDBA -password \"$$FIREBIRD_ROOT_PASSWORD\" {HOST}:{}",
            compose::escape(&database_path(s))
        );
        let service = compose::service(self.image(s))
            .with("entrypoint", entrypoint(s))
            .with(
                "environment",
                compose::environment([
                    ("FIREBIRD_ROOT_PASSWORD", s.admin_password.as_str()),
                    ("FIREBIRD_USER", s.user.as_str()),
                    ("FIREBIRD_PASSWORD", s.password.as_str()),
                    ("FIREBIRD_DATABASE", file_name.as_str()),
                    ("FIREBIRD_DATABASE_DEFAULT_CHARSET", "UTF8"),
                    ("FIREBIRD_CONF_WireCrypt", "Enabled"),
                ]),
            )
            .with("ports", compose::ports(s, 3050))
            .with("volumes", Yaml::Seq(volumes))
            .with("healthcheck", compose::healthcheck(&health, 3, 40, 5));
        vec![(db.id.clone(), service)]
    }

    fn volume_suffixes(&self) -> &'static [&'static str] {
        &["data"]
    }

    fn uses_initdb_dir(&self) -> bool {
        true
    }

    // As the database owner, like the init scripts of the image.
    fn run_scripts_args(&self, db: &Database) -> Option<Vec<String>> {
        let s = &db.settings;
        let run = format!(
            "/opt/firebird/bin/isql -b -q -user \"$FIREBIRD_USER\" \
             -password \"$FIREBIRD_PASSWORD\" -i \"$f\" {HOST}:{}",
            database_path(s)
        );
        Some(super::exec_args(
            db.service(),
            super::scripts_loop(super::INIT_SCRIPTS, &run),
        ))
    }

    fn seed_sql(&self) -> Option<&'static str> {
        Some(include_str!("../../assets/seed/firebird.sql"))
    }

    fn console_args(&self, db: &Database) -> Option<Vec<String>> {
        let s = &db.settings;
        let database = format!("localhost:{}", database_path(s));
        Some(super::console_exec(
            db.service(),
            &[],
            &[
                "/opt/firebird/bin/isql",
                "-user",
                &s.user,
                "-password",
                &s.password,
                &database,
            ],
        ))
    }

    fn connection(&self, db: &Database, _paths: &AppPaths) -> ConnectionInfo {
        let s = &db.settings;
        let path = database_path(s);
        ConnectionInfo::server(s, path.clone(), &s.user, &s.password)
            .with("Firebird", format!("{HOST}/{}:{path}", s.port))
            .with(
                "Firebird (alias)",
                format!("{HOST}/{}:{}", s.port, s.database),
            )
            .with(
                "JDBC (Jaybird)",
                format!("jdbc:firebird://{HOST}:{}/{path}", s.port),
            )
            .with(
                "ADO.NET",
                format!(
                    "DataSource={HOST};Port={};Database={path};User={};Password={};Charset=UTF8",
                    s.port, s.user, s.password
                ),
            )
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn connection_strings() {
        let info = Firebird.connection(&Database::first(Firebird.id()), &AppPaths::new("/x"));
        assert_eq!(info.database, "/var/lib/firebird/data/testdb.fdb");
        assert_eq!(
            info.strings[0].1,
            "localhost/3050:/var/lib/firebird/data/testdb.fdb"
        );
        assert_eq!(info.strings[1].1, "localhost/3050:testdb");
        assert_eq!(
            info.strings[2].1,
            "jdbc:firebird://localhost:3050//var/lib/firebird/data/testdb.fdb"
        );
    }

    #[test]
    fn alias_for_the_database_name() {
        let mut s = Firebird.default_settings();
        s.database = "shop_db".into();
        let Yaml::Seq(items) = entrypoint(&s) else {
            panic!("entrypoint is a list");
        };
        let script = format!("{items:?}");
        assert!(script.contains("shop_db = /var/lib/firebird/data/shop_db.fdb"));
        assert!(script.contains("exec entrypoint.sh firebird"));
    }
}
