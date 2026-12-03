//! Sharing a set of databases: one TOML file with their settings and the
//! user's scripts, which another DBDock adds as new databases.
//!
//! Ids are not part of the file: every imported database gets a free id,
//! and a free port if its port is already taken, so an import never touches
//! existing data.

use std::path::Path;

use crate::config::{AppConfig, Database};
use crate::paths::AppPaths;

/// Version of the file format.
pub const FORMAT: i64 = 1;

/// Scripts bigger than this stay out of the file.
const MAX_SCRIPT_BYTES: u64 = 1_000_000;

const HEADER: &str = "\
# DBDock setup: databases with their settings and scripts.
# Add them in DBDock with ⋮ → Import setup… (https://github.com/Pascold/DBDock).
# Passwords are in plain text on purpose: these are local test databases.

";

/// Error of [`parse`].
#[derive(Debug, thiserror::Error)]
pub enum SetupError {
    #[error("{0}")]
    Toml(#[from] toml::de::Error),
    #[error("not a DBDock setup file")]
    NotASetup,
    #[error("the file needs a newer DBDock")]
    TooNew,
}

/// A database from a setup file, before it is added.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Entry {
    /// Settings, name and group; the id is a placeholder.
    pub db: Database,
    /// The user's scripts: file name and contents.
    pub scripts: Vec<(String, String)>,
}

/// The setup file of `databases` with their scripts from `paths`.
pub fn export(paths: &AppPaths, databases: &[&Database]) -> Result<String, toml::ser::Error> {
    let mut entries = Vec::new();
    for db in databases {
        let mut table = toml::Table::try_from(db)?;
        table.remove("id");
        let scripts: Vec<toml::Value> = crate::compose::user_scripts(paths, db)
            .into_iter()
            .filter(|path| std::fs::metadata(path).is_ok_and(|m| m.len() <= MAX_SCRIPT_BYTES))
            .filter_map(|path| {
                let name = path.file_name()?.to_str()?.to_owned();
                let content = std::fs::read_to_string(&path).ok()?;
                let mut script = toml::Table::new();
                script.insert("file".into(), name.into());
                script.insert("content".into(), content.into());
                Some(toml::Value::Table(script))
            })
            .collect();
        if !scripts.is_empty() {
            table.insert("scripts".into(), toml::Value::Array(scripts));
        }
        entries.push(toml::Value::Table(table));
    }
    let mut doc = toml::Table::new();
    doc.insert("dbdock_setup".into(), toml::Value::Integer(FORMAT));
    doc.insert("databases".into(), toml::Value::Array(entries));
    Ok(format!("{HEADER}{}", toml::to_string_pretty(&doc)?))
}

/// Reads a setup file. Unknown engines and broken entries are skipped;
/// missing settings get the engine's defaults.
pub fn parse(text: &str) -> Result<Vec<Entry>, SetupError> {
    let mut doc: toml::Table = toml::from_str(text)?;
    let format = doc
        .get("dbdock_setup")
        .and_then(toml::Value::as_integer)
        .ok_or(SetupError::NotASetup)?;
    if format > FORMAT {
        return Err(SetupError::TooNew);
    }
    let Some(toml::Value::Array(raw)) = doc.remove("databases") else {
        return Ok(Vec::new());
    };
    let mut entries = Vec::new();
    for value in raw {
        let toml::Value::Table(mut table) = value else {
            continue;
        };
        let scripts = match table.remove("scripts") {
            Some(toml::Value::Array(scripts)) => scripts
                .iter()
                .filter_map(|script| {
                    let file = script.get("file")?.as_str()?;
                    let content = script.get("content")?.as_str()?;
                    Some((safe_file_name(file)?, content.to_owned()))
                })
                .collect(),
            _ => Vec::new(),
        };
        // A placeholder id lets the configuration parser fill in defaults.
        table.insert("id".into(), toml::Value::String("imported".into()));
        let parsed =
            crate::config::parse_databases(Some(toml::Value::Array(vec![toml::Value::Table(
                table,
            )])));
        if let Some(db) = parsed.into_iter().next() {
            entries.push(Entry { db, scripts });
        }
    }
    Ok(entries)
}

/// `name` if it is a plain file name (no folders, not hidden).
fn safe_file_name(name: &str) -> Option<String> {
    let ok = !name.is_empty()
        && !name.starts_with('.')
        && name.len() <= 200
        && !name.contains(['/', '\\', ':', '\0']);
    ok.then(|| name.to_owned())
}

/// Adds `entry` to `config` as a new database with a free id, its port if
/// no other database uses it and `port_free` says nothing else listens there
/// (the next such port otherwise), its name, group and settings. Returns it, or `None` if the engine allows no more.
pub fn add(
    config: &mut AppConfig,
    entry: &Entry,
    port_free: impl Fn(u16) -> bool,
) -> Option<Database> {
    let engine = entry.db.engine;
    if !config.can_add(engine) {
        return None;
    }
    let mut db = config.new_database(engine);
    let id = db.id.clone();
    db.settings = entry.db.settings.clone();
    db.name = entry.db.name.clone();
    db.group = entry.db.group.clone();
    db.id = id;
    if db.settings.port != 0 {
        let used: Vec<u16> = config.databases.iter().map(|d| d.settings.port).collect();
        while (used.contains(&db.settings.port) || !port_free(db.settings.port))
            && db.settings.port < u16::MAX
        {
            db.settings.port += 1;
        }
    }
    config.databases.push(db.clone());
    Some(db)
}

/// Writes the scripts of an imported database into its scripts folder.
/// Existing files of the same name are kept.
pub fn write_scripts(
    paths: &AppPaths,
    db: &Database,
    scripts: &[(String, String)],
) -> std::io::Result<()> {
    if scripts.is_empty() {
        return Ok(());
    }
    let dir = paths.scripts_dir(&db.id);
    std::fs::create_dir_all(&dir)?;
    for (name, content) in scripts {
        let path = dir.join(name);
        if !path.exists() {
            std::fs::write(path, content)?;
        }
    }
    Ok(())
}

/// File name suggested for an export: of the group, or of all databases.
pub fn file_name(group: Option<&str>) -> String {
    match group {
        Some(group) => {
            let slug: String = group
                .chars()
                .map(|c| {
                    if c.is_ascii_alphanumeric() {
                        c.to_ascii_lowercase()
                    } else {
                        '-'
                    }
                })
                .collect();
            let slug = slug.trim_matches('-');
            if slug.is_empty() {
                "dbdock-setup.toml".to_owned()
            } else {
                format!("dbdock-{slug}.toml")
            }
        }
        None => "dbdock-setup.toml".to_owned(),
    }
}

/// Reads and parses a setup file.
pub fn read(path: &Path) -> Result<Vec<Entry>, String> {
    let text = std::fs::read_to_string(path).map_err(|e| e.to_string())?;
    parse(&text).map_err(|e| e.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::engines::EngineId;

    #[test]
    fn export_and_import_round_trip() {
        let dir = tempfile::tempdir().unwrap();
        let paths = AppPaths::new(dir.path());
        let mut config = AppConfig::default();
        {
            let pg = config.database_mut("postgres").unwrap();
            pg.name = "Shop".into();
            pg.group = "Shop".into();
            pg.settings.image = "postgis/postgis".into();
            pg.settings.version = "17-3.7".into();
            pg.settings.parameters = "max_connections=200\n".into();
            pg.settings.password = "secret".into();
        }
        let scripts = paths.scripts_dir("postgres");
        std::fs::create_dir_all(&scripts).unwrap();
        std::fs::write(scripts.join("01-schema.sql"), "create table t (id int);\n").unwrap();
        std::fs::write(scripts.join("notes.txt"), "not a script").unwrap();

        let pg = config.database("postgres").unwrap();
        let redis = config.database("redis").unwrap();
        let text = export(&paths, &[pg, redis]).unwrap();
        assert!(text.starts_with("# DBDock setup"));
        assert!(!text.contains("id = "));

        let entries = parse(&text).unwrap();
        assert_eq!(entries.len(), 2);
        assert_eq!(entries[0].db.name, "Shop");
        assert_eq!(entries[0].db.settings, pg.settings);
        assert_eq!(entries[0].db.group, "Shop");
        assert_eq!(
            entries[0].scripts,
            [(
                "01-schema.sql".to_owned(),
                "create table t (id int);\n".to_owned()
            )]
        );
        assert!(entries[1].scripts.is_empty());

        // Into the same configuration: new ids and free ports.
        let added = add(&mut config, &entries[0], |_| true).unwrap();
        assert_eq!(added.id, "postgres-2");
        assert_eq!(added.settings.port, 5433);
        assert_eq!(added.settings.image, "postgis/postgis");
        assert_eq!(added.group, "Shop");
        write_scripts(&paths, &added, &entries[0].scripts).unwrap();
        assert!(paths
            .scripts_dir("postgres-2")
            .join("01-schema.sql")
            .is_file());

        // Into an empty one: the ports stay.
        let mut empty = AppConfig {
            databases: Vec::new(),
            ..AppConfig::default()
        };
        let added = add(&mut empty, &entries[1], |_| true).unwrap();
        assert_eq!((added.id.as_str(), added.settings.port), ("redis", 6379));

        // A port another program listens on is skipped too.
        let busy = [6380, 6381];
        let added = add(&mut empty, &entries[1], |port| !busy.contains(&port)).unwrap();
        assert_eq!(added.settings.port, 6382);
    }

    #[test]
    fn broken_files_and_entries() {
        assert!(matches!(parse("x = 1"), Err(SetupError::NotASetup)));
        assert!(matches!(parse("dbdock_setup = 9"), Err(SetupError::TooNew)));
        assert!(parse("not toml [").is_err());
        let text = r#"
            dbdock_setup = 1
            [[databases]]
            engine = "oracle"
            [[databases]]
            engine = "mysql"
            name = "Old app"
            port = "wrong type"
            [[databases.scripts]]
            file = "../../evil.sql"
            content = "x"
            [[databases.scripts]]
            file = "ok.sql"
            content = "select 1;"
        "#;
        let entries = parse(text).unwrap();
        assert_eq!(entries.len(), 1);
        let db = &entries[0].db;
        assert_eq!((db.engine, db.name.as_str()), (EngineId::MySql, "Old app"));
        assert_eq!(db.settings.port, 3307);
        assert_eq!(
            entries[0].scripts,
            [("ok.sql".to_owned(), "select 1;".to_owned())]
        );
    }

    #[test]
    fn file_names() {
        assert_eq!(file_name(None), "dbdock-setup.toml");
        assert_eq!(file_name(Some("Client X")), "dbdock-client-x.toml");
        assert_eq!(file_name(Some("ŻŹ")), "dbdock-setup.toml");
    }
}
