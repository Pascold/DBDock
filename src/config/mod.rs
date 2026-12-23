//! User settings: model, defaults, migrations and persistence.

pub mod validate;

use std::io::Write as _;
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

use crate::engines::EngineId;

/// Current schema version of `config.toml`.
pub const CONFIG_VERSION: u32 = 2;

const FILE_HEADER: &str = "\
# DBDock configuration.
# Passwords are stored in plain text on purpose: DBDock manages local
# test databases only. Never reuse production credentials here.

";

#[derive(Debug, thiserror::Error)]
pub enum ConfigError {
    #[error("cannot access {path}: {source}")]
    Io {
        path: PathBuf,
        #[source]
        source: std::io::Error,
    },
    #[error("invalid configuration file: {0}")]
    Parse(#[from] toml::de::Error),
    #[error("cannot serialize configuration: {0}")]
    Serialize(#[from] toml::ser::Error),
    #[error(
        "configuration version {0} is newer than this DBDock supports ({CONFIG_VERSION}); \
         please update DBDock"
    )]
    TooNew(i64),
}

/// UI language.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Language {
    En,
    Pl,
}

impl Language {
    /// Language matching a BCP 47 locale such as `pl-PL`, English otherwise.
    pub fn from_locale(locale: &str) -> Language {
        if locale.to_ascii_lowercase().starts_with("pl") {
            Language::Pl
        } else {
            Language::En
        }
    }
}

/// UI colour theme.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Theme {
    #[default]
    Dark,
    Light,
}

/// How the databases are shown.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum View {
    /// A grid of cards with every action.
    #[default]
    Cards,
    /// One compact row per database.
    List,
}

/// Settings of one engine. Engines ignore the fields they do not use
/// (see [`crate::engines::Engine::fields`]).
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct EngineSettings {
    pub enabled: bool,
    /// Image tag.
    pub version: String,
    /// Port on the host (0 for engines without a server).
    pub port: u16,
    /// Database name (or file name for SQLite).
    pub database: String,
    pub user: String,
    pub password: String,
    /// Password of root / sa / SYSDBA.
    pub admin_password: String,
    /// Load the sample data on first start.
    pub seed: bool,
    /// Publish the port on all interfaces, so other computers in the
    /// network can connect. Off by default: only this computer can.
    #[serde(default)]
    pub lan_access: bool,
    /// Memory limit of the server container in MiB (0: no limit).
    #[serde(default)]
    pub memory_mb: u32,
    /// Start this database when DBDock opens (and Docker is running).
    #[serde(default)]
    pub autostart: bool,
    /// Image repository used instead of the engine's own (`postgis/postgis`);
    /// empty for the official image.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub image: String,
    /// Time zone of the server (`Europe/Warsaw`); empty for the image's
    /// default (UTC).
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub timezone: String,
    /// Collation the data is created with (`pl-PL`, `utf8mb4_polish_ci`,
    /// `Polish_CI_AS`); empty for the image's default.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub collation: String,
    /// Server parameters, one `name=value` per line.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub parameters: String,
}

/// Settings left out of `config.toml` while empty. They are not in the
/// defaults table, so they are copied over when a file is read.
const OPTIONAL_SETTINGS: [&str; 5] = ["group", "image", "timezone", "collation", "parameters"];

impl EngineSettings {
    /// True when the settings differ in a way that only takes effect on a
    /// freshly initialised data volume.
    pub fn credentials_differ(&self, other: &EngineSettings) -> bool {
        self.database != other.database
            || self.user != other.user
            || self.password != other.password
            || self.admin_password != other.admin_password
            || self.seed != other.seed
            || self.collation.trim() != other.collation.trim()
    }

    /// The image repository: the user's choice or `default`.
    pub fn repository<'a>(&'a self, default: &'a str) -> &'a str {
        match self.image.trim() {
            "" => default,
            custom => custom,
        }
    }

    /// Server parameters as `(name, value)` pairs. Empty lines and lines
    /// starting with `#` are skipped; see [`validate`] for the rules.
    pub fn parameter_pairs(&self) -> Vec<(String, String)> {
        self.parameters
            .lines()
            .map(str::trim)
            .filter(|line| !line.is_empty() && !line.starts_with('#'))
            .map(|line| match line.split_once('=') {
                Some((name, value)) => (name.trim().to_owned(), value.trim().to_owned()),
                None => (line.to_owned(), String::new()),
            })
            .collect()
    }
}

/// Identifier of a database: its compose service and the prefix of its
/// volumes and folders. The first database of an engine is named after the
/// engine (`postgres`), so data of DBDock 0.1 keeps working; more get a
/// number (`postgres-2`).
pub type DbId = String;

/// One database the user set up: an engine with its own settings, data,
/// scripts and snapshots.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Database {
    pub id: DbId,
    pub engine: EngineId,
    /// Shown on the card, chosen by the user.
    pub name: String,
    /// Group or project ("Shop", "Client X"); empty for none.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub group: String,
    #[serde(flatten)]
    pub settings: EngineSettings,
}

impl Database {
    /// The engine's factory defaults under `id` and `name`.
    pub fn new(engine: EngineId, id: impl Into<DbId>, name: impl Into<String>) -> Self {
        Self {
            id: id.into(),
            engine,
            name: name.into(),
            group: String::new(),
            settings: engine.engine().default_settings(),
        }
    }

    /// The first database of `engine`, as DBDock 0.1 had it.
    pub fn first(engine: EngineId) -> Self {
        Self::new(engine, engine.key(), engine.display_name())
    }

    /// Compose services of this database, the server first.
    pub fn services(&self) -> Vec<String> {
        self.engine
            .engine()
            .service_suffixes()
            .iter()
            .map(|suffix| format!("{}{suffix}", self.id))
            .collect()
    }

    /// Name of the main (server) service.
    pub fn service(&self) -> &str {
        &self.id
    }

    /// Named volumes with the data (removed by "Reset data").
    pub fn volumes(&self) -> Vec<String> {
        self.suffixed(self.engine.engine().volume_suffixes())
    }

    /// Named volumes that survive "Reset data" (the InterBase license).
    pub fn kept_volumes(&self) -> Vec<String> {
        let kept = self.engine.engine().kept_volumes();
        kept.iter().map(|v| (*v).to_owned()).collect()
    }

    fn suffixed(&self, suffixes: &[&str]) -> Vec<String> {
        suffixes
            .iter()
            .map(|suffix| format!("{}-{suffix}", self.id))
            .collect()
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct AppConfig {
    pub config_version: u32,
    /// `None` means "follow the system language".
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub language: Option<Language>,
    #[serde(default)]
    pub theme: Theme,
    #[serde(default)]
    pub view: View,
    /// Set once the user confirmed the InterBase license registration.
    #[serde(default)]
    pub interbase_licensed: bool,
    /// Set once the user accepted Microsoft's license terms for SQL Server.
    /// Without it no SQL Server starts.
    #[serde(default)]
    pub mssql_terms_accepted: bool,
    /// Ask GitHub for a newer release on start.
    #[serde(default = "default_true")]
    pub check_updates: bool,
    /// Save a snapshot of the data before "Reset data".
    #[serde(default = "default_true")]
    pub snapshot_before_reset: bool,
    /// Stop all databases when DBDock closes.
    #[serde(default)]
    pub stop_on_exit: bool,
    /// Ids of removed databases. They are never given out again, so a new
    /// database cannot pick up data or snapshots that were kept.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub retired: Vec<DbId>,
    /// In the order of the cards.
    pub databases: Vec<Database>,
}

impl Default for AppConfig {
    fn default() -> Self {
        Self {
            config_version: CONFIG_VERSION,
            language: None,
            theme: Theme::default(),
            view: View::default(),
            interbase_licensed: false,
            mssql_terms_accepted: false,
            check_updates: true,
            snapshot_before_reset: true,
            stop_on_exit: false,
            retired: Vec::new(),
            databases: EngineId::ALL.map(Database::first).to_vec(),
        }
    }
}

impl AppConfig {
    pub fn database(&self, id: &str) -> Option<&Database> {
        self.databases.iter().find(|db| db.id == id)
    }

    pub fn database_mut(&mut self, id: &str) -> Option<&mut Database> {
        self.databases.iter_mut().find(|db| db.id == id)
    }

    /// The first database of `engine`, if there is one.
    pub fn first(&self, engine: EngineId) -> Option<&Database> {
        self.of_engine(engine).next()
    }

    /// Settings of the first database of `id` (tests only).
    #[cfg(test)]
    pub fn engine(&self, id: EngineId) -> &EngineSettings {
        &self.first(id).expect("database of the engine").settings
    }

    /// Settings of the first database of `id` (tests only).
    #[cfg(test)]
    pub fn engine_mut(&mut self, id: EngineId) -> &mut EngineSettings {
        &mut self
            .databases
            .iter_mut()
            .find(|db| db.engine == id)
            .expect("database of the engine")
            .settings
    }

    /// Databases of one engine, in card order.
    pub fn of_engine(&self, engine: EngineId) -> impl Iterator<Item = &Database> + '_ {
        self.databases.iter().filter(move |db| db.engine == engine)
    }

    /// True if one more database of `engine` may be added.
    pub fn can_add(&self, engine: EngineId) -> bool {
        engine
            .engine()
            .max_databases()
            .is_none_or(|max| self.of_engine(engine).count() < max)
    }

    /// A new database of `engine` with a free id, a name and a free port.
    pub fn new_database(&self, engine: EngineId) -> Database {
        let taken = |id: &str| self.database(id).is_some() || self.retired.iter().any(|r| r == id);
        let key = engine.key();
        let (id, number) = if taken(key) {
            let n = (2..).find(|n| !taken(&format!("{key}-{n}"))).unwrap_or(2);
            (format!("{key}-{n}"), Some(n))
        } else {
            (key.to_owned(), None)
        };
        let name = match number {
            Some(n) => format!("{} {n}", engine.display_name()),
            None => engine.display_name().to_owned(),
        };
        let mut db = Database::new(engine, id, name);
        if db.settings.port != 0 {
            let used: Vec<u16> = self.databases.iter().map(|d| d.settings.port).collect();
            while used.contains(&db.settings.port) && db.settings.port < u16::MAX {
                db.settings.port += 1;
            }
        }
        db
    }

    /// A new database with the settings of `id` (its own id and a free
    /// port), named `name`. Its data is copied separately.
    pub fn duplicate(&self, id: &str, name: String) -> Option<Database> {
        let source = self.database(id)?;
        if !self.can_add(source.engine) {
            return None;
        }
        let mut db = self.new_database(source.engine);
        let port = db.settings.port;
        db.settings = source.settings.clone();
        db.settings.port = port;
        db.settings.enabled = true;
        db.settings.autostart = false;
        db.name = name;
        db.group = source.group.clone();
        Some(db)
    }

    /// Moves database `id` one place earlier (`-1`) or later (`1`).
    /// Returns false if it is already first or last.
    pub fn move_database(&mut self, id: &str, step: isize) -> bool {
        let Some(index) = self.databases.iter().position(|db| db.id == id) else {
            return false;
        };
        let Some(target) = index.checked_add_signed(step) else {
            return false;
        };
        if target >= self.databases.len() {
            return false;
        }
        self.databases.swap(index, target);
        true
    }

    /// Groups in use, sorted, each once.
    pub fn groups(&self) -> Vec<String> {
        let mut groups: Vec<String> = self
            .databases
            .iter()
            .filter(|db| !db.group.is_empty())
            .map(|db| db.group.clone())
            .collect();
        groups.sort_by_key(|g| g.to_lowercase());
        groups.dedup();
        groups
    }

    /// Removes a database from the list; its id is never used again.
    pub fn remove_database(&mut self, id: &str) {
        self.databases.retain(|db| db.id != id);
        if !self.retired.iter().any(|r| r == id) {
            self.retired.push(id.to_owned());
        }
    }

    /// Parses a configuration file, migrating old schemas and filling in
    /// defaults for anything missing.
    pub fn from_toml(text: &str) -> Result<Self, ConfigError> {
        let mut table: toml::Table = toml::from_str(text)?;
        migrate(&mut table)?;
        let databases = table.remove("databases");

        let mut merged = toml::Table::try_from(AppConfig::default())?;
        merged.remove("databases");
        merged.insert("databases".into(), toml::Value::Array(Vec::new()));
        merge_valid::<AppConfig>(&mut merged, table);
        let mut config: AppConfig = merged.try_into()?;
        config.databases = parse_databases(databases);
        Ok(config)
    }

    pub fn to_toml(&self) -> Result<String, ConfigError> {
        Ok(format!("{FILE_HEADER}{}", toml::to_string_pretty(self)?))
    }

    /// Loads the configuration, returning defaults if the file does not
    /// exist. A file of an older schema is first copied to
    /// `config.toml.v<N>.bak`, so an older DBDock can still use it.
    pub fn load(path: &Path) -> Result<Self, ConfigError> {
        match std::fs::read_to_string(path) {
            Ok(text) => {
                let version = schema_version(&text);
                if version < i64::from(CONFIG_VERSION) {
                    let backup = path.with_extension(format!("toml.v{version}.bak"));
                    if !backup.exists() {
                        std::fs::copy(path, &backup).map_err(|source| ConfigError::Io {
                            path: backup.clone(),
                            source,
                        })?;
                    }
                }
                Self::from_toml(&text)
            }
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(Self::default()),
            Err(source) => Err(ConfigError::Io {
                path: path.to_owned(),
                source,
            }),
        }
    }

    /// Saves the configuration atomically (temporary file + rename).
    pub fn save(&self, path: &Path) -> Result<(), ConfigError> {
        write_private(path, self.to_toml()?.as_bytes())
    }
}

fn default_true() -> bool {
    true
}

/// `config_version` of a file (0 if missing or unreadable).
fn schema_version(text: &str) -> i64 {
    toml::from_str::<toml::Table>(text)
        .ok()
        .and_then(|t| t.get("config_version").and_then(toml::Value::as_integer))
        .unwrap_or(0)
}

/// True if `id` can name compose services and volumes.
pub fn valid_id(id: &str) -> bool {
    !id.is_empty()
        && id.len() <= 40
        && id.starts_with(|c: char| c.is_ascii_lowercase())
        && id
            .chars()
            .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '-')
}

/// Reads the `[[databases]]` entries. Missing fields get the engine's
/// defaults; entries of unknown engines and with invalid or repeated ids are
/// dropped.
pub(crate) fn parse_databases(value: Option<toml::Value>) -> Vec<Database> {
    let Some(toml::Value::Array(entries)) = value else {
        return Vec::new();
    };
    let mut databases: Vec<Database> = Vec::new();
    for entry in entries {
        let toml::Value::Table(entry) = entry else {
            continue;
        };
        let Some(engine) = entry
            .get("engine")
            .and_then(toml::Value::as_str)
            .and_then(EngineId::from_key)
        else {
            continue;
        };
        let Some(id) = entry.get("id").and_then(toml::Value::as_str) else {
            continue;
        };
        if !valid_id(id) || databases.iter().any(|db| db.id == id) {
            continue;
        }
        let id = id.to_owned();
        let defaults = Database::new(engine, id.clone(), engine.display_name());
        let Ok(mut table) = toml::Table::try_from(&defaults) else {
            continue;
        };
        // Left out of the defaults when empty, so not known keys there.
        let optional: Vec<(&str, String)> = OPTIONAL_SETTINGS
            .iter()
            .filter_map(|&key| match entry.get(key) {
                Some(toml::Value::String(value)) => Some((key, value.clone())),
                _ => None,
            })
            .collect();
        merge_valid::<Database>(&mut table, entry);
        for (key, value) in optional {
            // Parameters keep their lines; the others are single words.
            let value = if key == "parameters" {
                value
            } else {
                value.trim().to_owned()
            };
            table.insert(key.into(), toml::Value::String(value));
        }
        // Checked above; never taken from the entry as it is.
        table.insert("id".into(), toml::Value::String(id));
        table.insert(
            "engine".into(),
            toml::Value::String(engine.key().to_owned()),
        );
        if let Ok(db) = table.try_into::<Database>() {
            databases.push(db);
        }
    }
    databases
}

/// Writes `contents` to `path` via a temporary file in the same directory so
/// a crash never leaves a half-written file behind.
pub fn write_atomic(path: &Path, contents: &[u8]) -> Result<(), ConfigError> {
    write_file(path, contents, false)
}

/// [`write_atomic`] for files with passwords: on Linux and macOS only the
/// user may read them. (On Windows the profile folder already is private.)
pub fn write_private(path: &Path, contents: &[u8]) -> Result<(), ConfigError> {
    write_file(path, contents, true)
}

fn write_file(path: &Path, contents: &[u8], private: bool) -> Result<(), ConfigError> {
    let io_err = |source| ConfigError::Io {
        path: path.to_owned(),
        source,
    };
    if let Some(dir) = path.parent() {
        std::fs::create_dir_all(dir).map_err(io_err)?;
    }
    // A second DBDock may write the same file right now.
    let tmp = path.with_extension(format!("{}.tmp", std::process::id()));
    let mut options = std::fs::OpenOptions::new();
    options.write(true).create(true).truncate(true);
    #[cfg(unix)]
    if private {
        use std::os::unix::fs::OpenOptionsExt as _;
        options.mode(0o600);
    }
    #[cfg(not(unix))]
    let _ = private;
    let written = (|| {
        let mut file = options.open(&tmp)?;
        file.write_all(contents)?;
        file.sync_all()?;
        drop(file);
        std::fs::rename(&tmp, path)
    })();
    if written.is_err() {
        let _ = std::fs::remove_file(&tmp);
    }
    written.map_err(io_err)
}

/// Migration steps: entry `n` upgrades a version `n` table to version `n + 1`.
const MIGRATIONS: [fn(&mut toml::Table); CONFIG_VERSION as usize] =
    [migrate_v0_to_v1, migrate_v1_to_v2];

/// Version 0 is a file written before `config_version` existed. Its layout
/// is identical to version 1.
fn migrate_v0_to_v1(_table: &mut toml::Table) {}

/// Version 1 had one database per engine under `[engines.<engine>]`. Each
/// becomes a database whose id is the engine key, so its services, volumes
/// and folders keep their names and the data stays where it is.
/// Engines of DBDock 0.1 (config version 1).
const V1_ENGINES: [EngineId; 7] = [
    EngineId::Postgres,
    EngineId::MariaDb,
    EngineId::MySql,
    EngineId::MsSql,
    EngineId::Firebird,
    EngineId::InterBase,
    EngineId::Sqlite,
];

fn migrate_v1_to_v2(table: &mut toml::Table) {
    let mut engines = match table.remove("engines") {
        Some(toml::Value::Table(engines)) => engines,
        _ => toml::Table::new(),
    };
    let databases = EngineId::ALL
        .into_iter()
        .map(|id| {
            let mut entry = match engines.remove(id.key()) {
                Some(toml::Value::Table(entry)) => entry,
                _ => toml::Table::new(),
            };
            // Engines DBDock 0.1 did not have are added switched off, so
            // "Start all" does not pull images nobody asked for.
            if !V1_ENGINES.contains(&id) {
                entry.insert("enabled".into(), toml::Value::Boolean(false));
            }
            entry.insert("id".into(), toml::Value::String(id.key().into()));
            entry.insert("engine".into(), toml::Value::String(id.key().into()));
            entry
                .entry("name")
                .or_insert_with(|| toml::Value::String(id.display_name().into()));
            toml::Value::Table(entry)
        })
        .collect();
    table.insert("databases".into(), toml::Value::Array(databases));
}

/// Upgrades an older configuration table to [`CONFIG_VERSION`] in place.
fn migrate(table: &mut toml::Table) -> Result<(), ConfigError> {
    let version = table
        .get("config_version")
        .and_then(toml::Value::as_integer)
        .unwrap_or(0);
    if version > i64::from(CONFIG_VERSION) {
        return Err(ConfigError::TooNew(version));
    }
    let first = usize::try_from(version).unwrap_or(0);
    for step in &MIGRATIONS[first..] {
        step(table);
    }
    table.insert(
        "config_version".into(),
        toml::Value::Integer(i64::from(CONFIG_VERSION)),
    );
    Ok(())
}

/// Keys left out of a file when they hold their default, so they are not in
/// the defaults table either.
const OPTIONAL_KEYS: [&str; 2] = ["language", "retired"];

/// Recursively overlays `overlay` onto `base`, keeping only keys that exist
/// in `base` (unknown fields from newer or older versions are dropped), plus
/// [`OPTIONAL_KEYS`].
fn merge_known(base: &mut toml::Table, overlay: toml::Table) {
    for (key, value) in overlay {
        match (base.get_mut(&key), value) {
            (Some(toml::Value::Table(b)), toml::Value::Table(o)) => merge_known(b, o),
            (Some(slot), value) => {
                if std::mem::discriminant(slot) == std::mem::discriminant(&value) {
                    *slot = value;
                }
            }
            (None, value) if OPTIONAL_KEYS.contains(&key.as_str()) => {
                base.insert(key, value);
            }
            (None, _) => {}
        }
    }
}

/// [`merge_known`] one key at a time, leaving out values `T` does not accept
/// (a port of 70000, an unknown theme): one bad value typed into the file
/// must not cost the other settings.
fn merge_valid<T: serde::de::DeserializeOwned>(base: &mut toml::Table, overlay: toml::Table) {
    for (key, value) in overlay {
        let mut merged = base.clone();
        merge_known(&mut merged, toml::Table::from_iter([(key, value)]));
        if merged.clone().try_into::<T>().is_ok() {
            *base = merged;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn defaults_round_trip() {
        let config = AppConfig::default();
        let text = config.to_toml().unwrap();
        assert!(text.starts_with("# DBDock configuration."));
        assert_eq!(AppConfig::from_toml(&text).unwrap(), config);
    }

    #[test]
    fn version_one_becomes_one_database_per_engine() {
        let text = r#"
            config_version = 1
            check_updates = false
            [engines.postgres]
            enabled = false
            version = "16"
            port = 6543
            password = "secret"
            [engines.sqlite]
            database = "shop.db"
        "#;
        let config = AppConfig::from_toml(text).unwrap();
        assert_eq!(config.config_version, CONFIG_VERSION);
        assert!(!config.check_updates);
        let ids: Vec<&str> = config.databases.iter().map(|db| db.id.as_str()).collect();
        assert_eq!(
            ids,
            [
                "postgres",
                "mariadb",
                "mysql",
                "mssql",
                "firebird",
                "interbase",
                "sqlite",
                "mongodb",
                "redis"
            ]
        );
        // Engines added after 0.1 do not start on their own.
        assert!(!config.database("redis").unwrap().settings.enabled);
        assert!(!config.database("mongodb").unwrap().settings.enabled);
        // Same names as before: services, volumes and folders keep working.
        let pg = config.database("postgres").unwrap();
        assert_eq!(pg.engine, EngineId::Postgres);
        assert_eq!(pg.name, "PostgreSQL");
        assert!(!pg.settings.enabled);
        assert_eq!(pg.settings.version, "16");
        assert_eq!(pg.settings.port, 6543);
        assert_eq!(pg.settings.password, "secret");
        assert_eq!(pg.settings.user, "tester");
        assert_eq!(pg.volumes(), ["postgres-data"]);
        assert_eq!(config.engine(EngineId::Sqlite).database, "shop.db");
        assert_eq!(
            config.database("mssql").unwrap().services(),
            ["mssql", "mssql-init"]
        );
        assert_eq!(
            config.database("interbase").unwrap().kept_volumes(),
            ["interbase-license"]
        );
        // And it is written in the new shape.
        let saved = config.to_toml().unwrap();
        assert!(saved.contains("[[databases]]"));
        assert!(!saved.contains("[engines"));
        assert_eq!(AppConfig::from_toml(&saved).unwrap(), config);
    }

    #[test]
    fn loading_an_old_file_keeps_a_backup() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("config.toml");
        let old = "config_version = 1\n[engines.mysql]\nport = 3310\n";
        std::fs::write(&path, old).unwrap();
        let config = AppConfig::load(&path).unwrap();
        assert_eq!(config.engine(EngineId::MySql).port, 3310);
        let backup = dir.path().join("config.toml.v1.bak");
        assert_eq!(std::fs::read_to_string(&backup).unwrap(), old);
        // A current file needs no backup.
        let current = dir.path().join("current.toml");
        config.save(&current).unwrap();
        AppConfig::load(&current).unwrap();
        assert!(!dir.path().join("current.toml.v2.bak").exists());
    }

    #[test]
    fn databases_get_free_ids_names_and_ports() {
        let mut config = AppConfig::default();
        let second = config.new_database(EngineId::Postgres);
        assert_eq!(second.id, "postgres-2");
        assert_eq!(second.name, "PostgreSQL 2");
        assert_eq!(second.settings.port, 5433);
        assert_eq!(second.volumes(), ["postgres-2-data"]);
        config.databases.push(second);
        let third = config.new_database(EngineId::Postgres);
        assert_eq!(
            (third.id.as_str(), third.settings.port),
            ("postgres-3", 5434)
        );

        // A removed id is never given out again.
        config.remove_database("postgres-2");
        assert_eq!(config.retired, ["postgres-2"]);
        assert_eq!(config.new_database(EngineId::Postgres).id, "postgres-3");
        config.remove_database("postgres");
        assert_eq!(config.new_database(EngineId::Postgres).id, "postgres-3");

        // SQLite has no port; InterBase only one database.
        assert_eq!(config.new_database(EngineId::Sqlite).settings.port, 0);
        assert!(config.can_add(EngineId::Postgres));
        assert!(!config.can_add(EngineId::InterBase));
        config.remove_database("interbase");
        assert!(config.can_add(EngineId::InterBase));
        assert_eq!(config.new_database(EngineId::InterBase).id, "interbase-2");

        let text = config.to_toml().unwrap();
        assert_eq!(AppConfig::from_toml(&text).unwrap(), config);
    }

    #[test]
    fn a_failed_write_leaves_no_temporary_file() {
        let dir = tempfile::tempdir().unwrap();
        // A folder in the way of the file.
        let path = dir.path().join("config.toml");
        std::fs::create_dir(&path).unwrap();
        std::fs::write(path.join("x"), "").unwrap();
        assert!(AppConfig::default().save(&path).is_err());
        assert_eq!(std::fs::read_dir(dir.path()).unwrap().count(), 1);
    }

    #[cfg(unix)]
    #[test]
    fn only_the_user_reads_the_files_with_passwords() {
        use std::os::unix::fs::PermissionsExt as _;
        let dir = tempfile::tempdir().unwrap();
        let paths = crate::paths::AppPaths::new(dir.path());
        let config = AppConfig::default();
        config.save(&paths.config_file()).unwrap();
        let ctx = crate::compose::ComposeContext {
            paths: &paths,
            owner: None,
        };
        crate::compose::write_files(&config, &ctx).unwrap();
        let mode = |path: std::path::PathBuf| {
            std::fs::metadata(path).unwrap().permissions().mode() & 0o777
        };
        assert_eq!(mode(paths.config_file()), 0o600);
        assert_eq!(mode(paths.compose_file()), 0o600);
        // The containers read the seeds as other users.
        assert_ne!(mode(paths.seed_file(EngineId::Postgres)) & 0o044, 0);
    }

    #[test]
    fn a_value_out_of_range_does_not_drop_the_database() {
        let text = r#"
            config_version = 2
            theme = "purple"
            language = "xx"
            check_updates = false
            [[databases]]
            id = "postgres-7"
            engine = "postgres"
            name = "Shop"
            port = 70000
            password = "secret"
            memory_mb = -1
        "#;
        let config = AppConfig::from_toml(text).unwrap();
        // The other settings of the file stay.
        assert!(!config.check_updates);
        assert_eq!(config.theme, AppConfig::default().theme);
        assert_eq!(config.language, None);
        let db = config.database("postgres-7").expect("kept");
        assert_eq!(db.name, "Shop");
        assert_eq!(db.settings.password, "secret");
        assert_eq!((db.settings.port, db.settings.memory_mb), (5432, 0));
    }

    #[test]
    fn broken_database_entries_are_dropped() {
        let text = r#"
            config_version = 2
            [[databases]]
            id = "postgres-7"
            engine = "postgres"
            name = "Shop"
            port = 7777
            [[databases]]
            id = "postgres-7"
            engine = "postgres"
            [[databases]]
            id = "x"
            engine = "oracle"
            [[databases]]
            id = "Bad Id"
            engine = "mysql"
            [[databases]]
            engine = "mysql"
        "#;
        let config = AppConfig::from_toml(text).unwrap();
        assert_eq!(config.databases.len(), 1);
        let db = &config.databases[0];
        assert_eq!((db.id.as_str(), db.name.as_str()), ("postgres-7", "Shop"));
        assert_eq!(db.settings.port, 7777);
        assert_eq!(db.settings.version, "17");
        // No databases at all is allowed.
        let empty = AppConfig::from_toml("config_version = 2\ndatabases = []").unwrap();
        assert!(empty.databases.is_empty());
    }
    #[test]
    fn every_engine_has_settings() {
        let config = AppConfig::default();
        for id in EngineId::ALL {
            assert_eq!(config.engine(id), &id.engine().default_settings());
        }
    }

    #[test]
    fn missing_fields_fall_back_to_defaults() {
        let text = r#"
            config_version = 1
            theme = "light"
            [engines.postgres]
            port = 6543
        "#;
        let config = AppConfig::from_toml(text).unwrap();
        assert_eq!(config.theme, Theme::Light);
        assert_eq!(config.engine(EngineId::Postgres).port, 6543);
        assert_eq!(config.engine(EngineId::Postgres).version, "17");
        assert_eq!(
            config.engine(EngineId::MySql),
            &EngineId::MySql.engine().default_settings()
        );
    }

    #[test]
    fn update_check_is_on_by_default_and_can_be_disabled() {
        assert!(
            AppConfig::from_toml("config_version = 1")
                .unwrap()
                .check_updates
        );
        let config = AppConfig::from_toml("config_version = 1\ncheck_updates = false").unwrap();
        assert!(!config.check_updates);
    }

    #[test]
    fn version_zero_is_migrated() {
        let config = AppConfig::from_toml("language = \"pl\"").unwrap();
        assert_eq!(config.config_version, CONFIG_VERSION);
        assert_eq!(config.language, Some(Language::Pl));
    }

    #[test]
    fn newer_version_is_rejected() {
        let err = AppConfig::from_toml("config_version = 99").unwrap_err();
        assert!(matches!(err, ConfigError::TooNew(99)));
    }

    #[test]
    fn unknown_keys_and_wrong_types_are_ignored() {
        let text = r#"
            config_version = 1
            something_new = true
            [engines.oracle]
            port = 1521
            [engines.mysql]
            port = "not a number"
            extra = 1
        "#;
        let config = AppConfig::from_toml(text).unwrap();
        assert_eq!(config.engine(EngineId::MySql).port, 3307);
    }

    #[test]
    fn save_and_load() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("nested").join("config.toml");
        assert_eq!(AppConfig::load(&path).unwrap(), AppConfig::default());

        let mut config = AppConfig {
            language: Some(Language::En),
            ..AppConfig::default()
        };
        config.engine_mut(EngineId::MsSql).enabled = false;
        config.save(&path).unwrap();
        assert_eq!(AppConfig::load(&path).unwrap(), config);
    }

    #[test]
    fn locale_detection() {
        assert_eq!(Language::from_locale("pl-PL"), Language::Pl);
        assert_eq!(Language::from_locale("PL"), Language::Pl);
        assert_eq!(Language::from_locale("en-US"), Language::En);
        assert_eq!(Language::from_locale("de"), Language::En);
    }

    #[test]
    fn credential_changes_are_detected() {
        let a = EngineId::Postgres.engine().default_settings();
        let mut b = a.clone();
        b.port = 1;
        b.version = "16".into();
        assert!(!a.credentials_differ(&b));
        b.password = "other".into();
        assert!(a.credentials_differ(&b));
    }

    #[test]
    fn duplicate_copies_settings_with_its_own_id_and_port() {
        let mut config = AppConfig::default();
        let pg = config.database_mut("postgres").unwrap();
        pg.settings.version = "13".into();
        pg.settings.password = "secret".into();
        pg.settings.autostart = true;
        let copy = config.duplicate("postgres", "Copy".into()).unwrap();
        assert_eq!(copy.id, "postgres-2");
        assert_eq!(copy.name, "Copy");
        assert_eq!(copy.settings.port, 5433);
        assert_eq!(copy.settings.version, "13");
        assert_eq!(copy.settings.password, "secret");
        assert!(!copy.settings.autostart);
        // One InterBase only.
        assert!(config.duplicate("interbase", "x".into()).is_none());
        assert!(config.duplicate("nope", "x".into()).is_none());
    }

    #[test]
    fn groups_are_kept_and_listed() {
        let text = r#"
            config_version = 2
            [[databases]]
            id = "postgres"
            engine = "postgres"
            name = "Shop DB"
            group = " Shop "
            [[databases]]
            id = "mysql"
            engine = "mysql"
            name = "MySQL"
            group = "Client X"
            [[databases]]
            id = "redis"
            engine = "redis"
            name = "Cache"
            group = "Shop"
        "#;
        let config = AppConfig::from_toml(text).unwrap();
        assert_eq!(config.database("postgres").unwrap().group, "Shop");
        assert_eq!(config.groups(), ["Client X", "Shop"]);
        let saved = toml::to_string(&config).unwrap();
        assert!(saved.contains("group = \"Client X\""));
        assert_eq!(AppConfig::from_toml(&saved).unwrap(), config);
        // No group: nothing written.
        let plain = toml::to_string(&AppConfig::default()).unwrap();
        assert!(!plain.contains("group"));
    }

    #[test]
    fn server_settings_are_kept() {
        let text = r#"
            config_version = 2
            [[databases]]
            id = "postgres"
            engine = "postgres"
            name = "Maps"
            image = " postgis/postgis "
            version = "17-3.7"
            timezone = "Europe/Warsaw"
            collation = "pl-PL"
            parameters = "max_connections=200\nwork_mem=8MB\n"
        "#;
        let config = AppConfig::from_toml(text).unwrap();
        let s = &config.database("postgres").unwrap().settings;
        assert_eq!(s.image, "postgis/postgis");
        assert_eq!(s.timezone, "Europe/Warsaw");
        assert_eq!(s.collation, "pl-PL");
        assert_eq!(
            s.parameter_pairs(),
            [
                ("max_connections".to_owned(), "200".to_owned()),
                ("work_mem".to_owned(), "8MB".to_owned())
            ]
        );
        let saved = config.to_toml().unwrap();
        assert_eq!(AppConfig::from_toml(&saved).unwrap(), config);
        // Empty: not written at all.
        let plain = AppConfig::default().to_toml().unwrap();
        for key in ["image", "timezone", "collation", "parameters"] {
            assert!(!plain.contains(&format!("{key} =")), "{key}");
        }
        // A new collation needs fresh data, like new credentials.
        let mut other = s.clone();
        other.collation = "de-DE".into();
        assert!(s.credentials_differ(&other));
    }

    #[test]
    fn databases_move_within_the_list() {
        let mut config = AppConfig::default();
        assert!(!config.move_database("postgres", -1));
        assert!(config.move_database("postgres", 1));
        assert_eq!(config.databases[0].id, "mariadb");
        assert_eq!(config.databases[1].id, "postgres");
        let last = config.databases.last().unwrap().id.clone();
        assert!(!config.move_database(&last, 1));
        assert!(!config.move_database("nope", 1));
    }
}
