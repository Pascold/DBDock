//! Database engines supported by DBDock.
//!
//! Each engine lives in its own module and implements [`Engine`].

pub mod firebird;
pub mod interbase;
mod mariadb;
mod mongodb;
pub mod mssql;
mod mysql;
pub mod postgres;
mod redis;
pub mod sqlite;

use serde::{Deserialize, Serialize};

use crate::compose::{ComposeContext, Yaml};
use crate::config::{Database, EngineSettings};
use crate::paths::AppPaths;

/// Identifier of a supported engine. Also used as the compose service and
/// profile name and as the key in `config.toml`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum EngineId {
    Postgres,
    MariaDb,
    MySql,
    MsSql,
    Firebird,
    InterBase,
    Sqlite,
    MongoDb,
    Redis,
}

impl EngineId {
    /// All engines in display order.
    pub const ALL: [EngineId; 9] = [
        EngineId::Postgres,
        EngineId::MariaDb,
        EngineId::MySql,
        EngineId::MsSql,
        EngineId::Firebird,
        EngineId::InterBase,
        EngineId::Sqlite,
        EngineId::MongoDb,
        EngineId::Redis,
    ];

    /// Stable lowercase key (config key, compose service and profile name).
    pub fn key(self) -> &'static str {
        match self {
            EngineId::Postgres => "postgres",
            EngineId::MariaDb => "mariadb",
            EngineId::MySql => "mysql",
            EngineId::MsSql => "mssql",
            EngineId::Firebird => "firebird",
            EngineId::InterBase => "interbase",
            EngineId::Sqlite => "sqlite",
            EngineId::MongoDb => "mongodb",
            EngineId::Redis => "redis",
        }
    }

    /// Human readable product name.
    pub fn display_name(self) -> &'static str {
        match self {
            EngineId::Postgres => "PostgreSQL",
            EngineId::MariaDb => "MariaDB",
            EngineId::MySql => "MySQL",
            EngineId::MsSql => "MS SQL Server",
            EngineId::Firebird => "Firebird",
            EngineId::InterBase => "InterBase",
            EngineId::Sqlite => "SQLite",
            EngineId::MongoDb => "MongoDB",
            EngineId::Redis => "Redis",
        }
    }

    /// Parses a [`Self::key`] back into an id.
    pub fn from_key(key: &str) -> Option<EngineId> {
        EngineId::ALL.into_iter().find(|id| id.key() == key)
    }

    /// The engine implementation.
    pub fn engine(self) -> &'static dyn Engine {
        match self {
            EngineId::Postgres => &postgres::Postgres,
            EngineId::MariaDb => &mariadb::MariaDb,
            EngineId::MySql => &mysql::MySql,
            EngineId::MsSql => &mssql::MsSql,
            EngineId::Firebird => &firebird::Firebird,
            EngineId::InterBase => &interbase::InterBase,
            EngineId::Sqlite => &sqlite::Sqlite,
            EngineId::MongoDb => &mongodb::MongoDb,
            EngineId::Redis => &redis::Redis,
        }
    }
}

/// A user-editable setting. Engines declare which of them they use.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Field {
    Version,
    Port,
    Database,
    User,
    Password,
    AdminPassword,
    Seed,
    LanAccess,
    Memory,
    Autostart,
    /// Another image of the same engine (PostGIS, pgvector, …).
    Image,
    Timezone,
    /// Collation the data is created with.
    Collation,
    /// Server parameters, `name=value` per line.
    Parameters,
}

impl Field {
    /// Fields shown under "Server" in the settings, below the others.
    pub const SERVER: [Field; 3] = [Field::Timezone, Field::Collation, Field::Parameters];
}

/// Another image of an engine that works with the same settings: the
/// official image with extensions (PostGIS, pgvector) or a compatible build.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Variant {
    /// Repository, e.g. `postgis/postgis`.
    pub repository: &'static str,
    /// Short description shown next to it.
    pub label: &'static str,
    /// Suggested tags, newest first.
    pub tags: &'static [&'static str],
    /// SQL run first when the data is created, e.g. to enable the
    /// extension: DBDock mounts its own init folder over the image's, so
    /// the image's own init scripts do not run.
    pub init_sql: &'static str,
    /// Extensions only this image has; a dump that creates one of them
    /// needs it.
    pub extensions: &'static [&'static str],
}

/// Time zones offered as suggestions.
pub const TIMEZONE_SUGGESTIONS: [&str; 8] = [
    "UTC",
    "Europe/Warsaw",
    "Europe/London",
    "Europe/Berlin",
    "America/New_York",
    "America/Los_Angeles",
    "Asia/Tokyo",
    "Australia/Sydney",
];

/// Behaviour shared by all engines.
pub trait Engine: Sync {
    fn id(&self) -> EngineId;

    /// Factory defaults for this engine.
    fn default_settings(&self) -> EngineSettings;

    /// Settings shown in the UI and validated for this engine.
    fn fields(&self) -> &'static [Field];

    /// Suggested image tags, newest first.
    fn version_suggestions(&self) -> &'static [&'static str];

    /// Suggested tags whose version no longer gets updates from the vendor
    /// (end of life). They stay available for testing older applications.
    fn eol_versions(&self) -> &'static [&'static str] {
        &[]
    }

    /// True if data written by image tag `a` opens with tag `b`. By default
    /// only the same tag is trusted; PostgreSQL compares the major version,
    /// so `17`, `17-3.7` (PostGIS) and `pg17` (pgvector) share their data.
    fn data_compatible(&self, a: &str, b: &str) -> bool {
        a.trim() == b.trim()
    }

    /// True if `version` is an end-of-life tag or a more specific tag of one
    /// (`13.4`, `13-alpine`).
    fn is_eol(&self, version: &str) -> bool {
        let version = version.trim();
        self.eol_versions().iter().any(|tag| {
            version
                .strip_prefix(tag)
                .is_some_and(|rest| rest.is_empty() || rest.starts_with(['.', '-']))
        })
    }

    /// Name of the administrator account (`root`, `sa`, `SYSDBA`), if any.
    fn admin_user(&self) -> Option<&'static str> {
        None
    }

    fn uses(&self, field: Field) -> bool {
        self.fields().contains(&field)
    }

    /// Repository of the official image (`postgres`).
    fn repository(&self) -> &'static str;

    /// Other images of the engine the user can pick in the settings.
    fn variants(&self) -> &'static [Variant] {
        &[]
    }

    /// The variant `settings` use, if it is one of [`Self::variants`].
    fn variant(&self, settings: &EngineSettings) -> Option<&'static Variant> {
        let repository = settings.image.trim();
        self.variants().iter().find(|v| v.repository == repository)
    }

    /// The variant of `from` whose extension the data has but the image of
    /// `to` lacks: its functions fail there, and a dump of the data (which
    /// creates the extension) cannot be read into it.
    fn lost_variant(&self, from: &EngineSettings, to: &EngineSettings) -> Option<&'static Variant> {
        let variant = self.variant(from)?;
        (!variant.init_sql.is_empty() && self.image_repository(to) != variant.repository)
            .then_some(variant)
    }

    /// Tags suggested for the image `settings` use.
    fn tag_suggestions(&self, settings: &EngineSettings) -> &'static [&'static str] {
        match self.variant(settings) {
            Some(variant) => variant.tags,
            None => self.version_suggestions(),
        }
    }

    /// Repository the settings use: another image where the engine allows
    /// it, otherwise the official one.
    fn image_repository(&self, settings: &EngineSettings) -> String {
        if self.uses(Field::Image) {
            settings.repository(self.repository()).to_owned()
        } else {
            self.repository().to_owned()
        }
    }

    /// Full image reference for the configured version.
    fn image(&self, settings: &EngineSettings) -> String {
        format!(
            "{}:{}",
            self.image_repository(settings),
            settings.version.trim()
        )
    }

    /// Collations suggested in the settings.
    fn collation_suggestions(&self) -> &'static [&'static str] {
        &[]
    }

    /// An example line for the server parameters.
    fn parameters_example(&self) -> &'static str {
        ""
    }

    /// Extra arguments of the server command (time zone, collation, server
    /// parameters). Compose escapes `$` in them.
    fn server_args(&self, _settings: &EngineSettings) -> Vec<String> {
        Vec::new()
    }

    /// Extra environment variables of the server: `TZ` for the time zone
    /// and what the engine needs for the collation.
    fn server_env(&self, settings: &EngineSettings) -> Vec<(&'static str, String)> {
        let timezone = settings.timezone.trim();
        if self.uses(Field::Timezone) && !timezone.is_empty() {
            vec![("TZ", timezone.to_owned())]
        } else {
            Vec::new()
        }
    }

    /// Compose services (name, definition) of `db`, named as
    /// [`Database::services`] lists them.
    fn services(&self, db: &Database, ctx: &ComposeContext<'_>) -> Vec<(String, Yaml)>;

    /// Suffixes of the named volumes holding the data (removed by "Reset
    /// data"): `data` gives `<id>-data`.
    fn volume_suffixes(&self) -> &'static [&'static str] {
        &[]
    }

    /// Named volumes that survive "Reset data" (the InterBase license),
    /// shared by all databases of the engine.
    fn kept_volumes(&self) -> &'static [&'static str] {
        &[]
    }

    /// Suffixes of the compose services of a database, the server first:
    /// `""` is the server `<id>`, `"-init"` a helper `<id>-init`. All of them
    /// are passed to `docker compose up`.
    fn service_suffixes(&self) -> &'static [&'static str] {
        &[""]
    }

    /// Most databases of this engine DBDock can run at once (`None`: any).
    fn max_databases(&self) -> Option<usize> {
        None
    }

    /// Extension of the user's scripts and the seed: `sql`, `js` for
    /// MongoDB.
    fn script_extension(&self) -> &'static str {
        "sql"
    }

    /// Sample data script (`assets/seed/<engine>.<extension>`), if supported.
    fn seed_sql(&self) -> Option<&'static str> {
        None
    }

    /// True if the engine runs the user's scripts from
    /// [`AppPaths::scripts_dir`] when its data is created.
    fn custom_scripts(&self) -> bool {
        true
    }

    /// True if the image runs `/docker-entrypoint-initdb.d` itself; DBDock
    /// then mounts [`AppPaths::init_dir`] there.
    fn uses_initdb_dir(&self) -> bool {
        false
    }

    /// `docker compose` arguments that run the user's scripts on the
    /// existing database right now ("Run now"), if the engine can.
    fn run_scripts_args(&self, _db: &Database) -> Option<Vec<String>> {
        None
    }

    /// `docker compose` arguments that open the engine's command-line client
    /// in its container, logged in to the database (the "Console" button).
    /// Servers must run; SQLite gets a one-off container.
    fn console_args(&self, _db: &Database) -> Option<Vec<String>> {
        None
    }

    /// Smallest memory limit (MiB) the server starts with.
    fn min_memory_mb(&self) -> u32 {
        256
    }

    /// Extra files written next to the seeds (`(file name, contents)`).
    fn helper_files(&self) -> &'static [(&'static str, &'static str)] {
        &[]
    }

    /// True if the image only exists for linux/amd64 (emulated on ARM).
    fn amd64_only(&self) -> bool {
        false
    }

    /// Connection details shown in the connection window.
    fn connection(&self, db: &Database, paths: &AppPaths) -> ConnectionInfo;
}

/// Ready-to-copy connection details.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ConnectionInfo {
    pub host: String,
    /// `None` for SQLite.
    pub port: Option<u16>,
    /// Database name, server-side path or local file.
    pub database: String,
    pub user: String,
    pub password: String,
    /// Labelled connection strings, most common first.
    pub strings: Vec<(&'static str, String)>,
}

impl ConnectionInfo {
    fn server(settings: &EngineSettings, database: String, user: &str, password: &str) -> Self {
        Self {
            host: HOST.into(),
            port: Some(settings.port),
            database,
            user: user.into(),
            password: password.into(),
            strings: Vec::new(),
        }
    }

    fn with(mut self, label: &'static str, value: String) -> Self {
        self.strings.push((label, value));
        self
    }
}

/// Host name used in connection strings.
pub const HOST: &str = "localhost";

/// Percent-encodes a URL user-info or path component.
pub fn url_encode(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for b in s.bytes() {
        if b.is_ascii_alphanumeric() || matches!(b, b'-' | b'.' | b'_' | b'~') {
            out.push(char::from(b));
        } else {
            out.push_str(&format!("%{b:02X}"));
        }
    }
    out
}

/// Connection details of MySQL and MariaDB (same wire protocol).
fn mysql_family_connection(scheme: &str, s: &EngineSettings) -> ConnectionInfo {
    ConnectionInfo::server(s, s.database.clone(), &s.user, &s.password)
        .with("URL", url(scheme, s))
        .with(
            "JDBC",
            format!("jdbc:{scheme}://{HOST}:{}/{}", s.port, s.database),
        )
        .with(
            "ADO.NET",
            format!(
                "Server={HOST};Port={};Database={};Uid={};Pwd={}",
                s.port, s.database, s.user, s.password
            ),
        )
}

/// Server arguments of MySQL and MariaDB: the collation (with its character
/// set, the part before the first `_`) and `--name=value` per parameter.
fn mysql_family_args(s: &EngineSettings) -> Vec<String> {
    let mut args = Vec::new();
    let collation = s.collation.trim();
    if !collation.is_empty() {
        if let Some((charset, _)) = collation.split_once('_') {
            args.push(format!("--character-set-server={charset}"));
        }
        args.push(format!("--collation-server={collation}"));
    }
    args.extend(dash_parameters(s));
    args
}

/// `--name=value` for each server parameter (MySQL, MariaDB, MongoDB).
fn dash_parameters(s: &EngineSettings) -> Vec<String> {
    s.parameter_pairs()
        .into_iter()
        .map(|(name, value)| format!("--{name}={value}"))
        .collect()
}

/// `scheme://user:password@localhost:port/database`
fn url(scheme: &str, s: &EngineSettings) -> String {
    format!(
        "{scheme}://{}:{}@{HOST}:{}/{}",
        url_encode(&s.user),
        url_encode(&s.password),
        s.port,
        url_encode(&s.database)
    )
}

/// Default credentials shared by most engines.
pub(crate) mod defaults {
    pub const DATABASE: &str = "testdb";
    pub const USER: &str = "tester";
    pub const PASSWORD: &str = "tester123";
    pub const ROOT_PASSWORD: &str = "root123";
    pub const SA_PASSWORD: &str = "Test_Passw0rd!";
    pub const SYSDBA_PASSWORD: &str = "masterkey";
}

// ---------------------------------------------------------------------------
// "Run now" helpers. These arguments go straight to the Docker CLI, not
// through the compose file, so `$` is not escaped.
// ---------------------------------------------------------------------------

/// Shell loop that runs every file matching `glob` with `command` (which
/// refers to the file as `"$f"`), in name order, stopping at the first
/// error. Copies in the init folder are named `20-<name>`; the output shows
/// the original name.
pub(crate) fn scripts_loop(glob: &str, command: &str) -> String {
    format!(
        "set -e\n\
         found=0\n\
         for f in {glob}; do\n  \
           [ -e \"$f\" ] || continue\n  \
           found=1\n  \
           n=\"${{f##*/}}\"\n  \
           echo \"DBDock: running ${{n#20-}}\"\n  \
           {command}\n\
         done\n\
         if [ \"$found\" = 0 ]; then echo \"DBDock: no scripts to run\"; fi\n"
    )
}

/// `exec -T <service> sh -c <script>`: runs in the running server.
pub(crate) fn exec_args(service: &str, script: String) -> Vec<String> {
    ["exec", "-T", service, "sh", "-c"]
        .map(str::to_owned)
        .into_iter()
        .chain([script])
        .collect()
}

/// `run --rm --no-deps -T --entrypoint <shell> <service> -c <script>`: a
/// one-off container of a helper service that has the scripts mounted.
pub(crate) fn run_args(service: &str, shell: &str, script: String) -> Vec<String> {
    [
        "run",
        "--rm",
        "--no-deps",
        "-T",
        "--entrypoint",
        shell,
        service,
        "-c",
    ]
    .map(str::to_owned)
    .into_iter()
    .chain([script])
    .collect()
}

/// `exec [-e NAME=value…] <service> <command…>`: an interactive client in
/// the running server.
pub(crate) fn console_exec(service: &str, env: &[(&str, &str)], command: &[&str]) -> Vec<String> {
    let mut args = vec!["exec".to_owned()];
    for (name, value) in env {
        args.push("-e".to_owned());
        args.push(format!("{name}={value}"));
    }
    args.push(service.to_owned());
    args.extend(command.iter().map(|s| (*s).to_owned()));
    args
}

/// Files of the init folder that came from the user's scripts.
pub(crate) const INIT_SCRIPTS: &str = "/docker-entrypoint-initdb.d/20-*.sql";

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn scripts_loop_runs_each_file_and_stops_on_errors() {
        let script = scripts_loop("/s/*.sql", "psql -f \"$f\"");
        assert!(script.starts_with("set -e\n"));
        assert!(script.contains("for f in /s/*.sql; do"));
        assert!(script.contains("  psql -f \"$f\"\n"));
        assert!(script.contains("echo \"DBDock: running ${n#20-}\""));
        assert_eq!(
            exec_args("postgres", "x".into()),
            ["exec", "-T", "postgres", "sh", "-c", "x"]
        );
        assert_eq!(
            run_args("sqlite", "/bin/sh", "y".into()),
            [
                "run",
                "--rm",
                "--no-deps",
                "-T",
                "--entrypoint",
                "/bin/sh",
                "sqlite",
                "-c",
                "y"
            ]
        );
    }

    #[test]
    fn mysql_family_collation_and_parameters() {
        let mut s = EngineId::MySql.engine().default_settings();
        assert!(mysql_family_args(&s).is_empty());
        s.collation = "utf8mb4_pl_0900_ai_ci".into();
        s.parameters = "max_connections=300\nsql_mode=ANSI_QUOTES,STRICT_ALL_TABLES".into();
        assert_eq!(
            mysql_family_args(&s),
            [
                "--character-set-server=utf8mb4",
                "--collation-server=utf8mb4_pl_0900_ai_ci",
                "--max_connections=300",
                "--sql_mode=ANSI_QUOTES,STRICT_ALL_TABLES"
            ]
        );
        s.image = "percona/percona-server".into();
        assert_eq!(
            EngineId::MySql.engine().image(&s),
            "percona/percona-server:8.4"
        );
        // Engines without the field keep their image.
        let mut sqlite = EngineId::Sqlite.engine().default_settings();
        sqlite.image = "busybox".into();
        assert!(EngineId::Sqlite
            .engine()
            .image(&sqlite)
            .starts_with("alpine:"));
    }

    #[test]
    fn keys_round_trip() {
        for id in EngineId::ALL {
            assert_eq!(EngineId::from_key(id.key()), Some(id));
            assert_eq!(id.engine().id(), id);
        }
    }

    #[test]
    fn only_interbase_is_disabled_by_default() {
        for id in EngineId::ALL {
            let enabled = id.engine().default_settings().enabled;
            assert_eq!(enabled, id != EngineId::InterBase, "{id:?}");
        }
    }

    #[test]
    fn default_version_is_suggested() {
        for id in EngineId::ALL {
            let engine = id.engine();
            let version = engine.default_settings().version;
            assert!(
                engine.version_suggestions().contains(&version.as_str()),
                "{id:?}"
            );
        }
    }
}
