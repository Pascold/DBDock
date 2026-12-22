//! Snapshots of a database's data: "Save state" and "Restore state".
//!
//! A snapshot is a folder `snapshots/<database>/<name>/` in the data
//! directory with `snapshot.toml` and one `<engine>-<suffix>.tar.gz` per data
//! volume (`postgres-data.tar.gz`; for SQLite `sqlite.tar.gz` with the
//! database file). The archive names depend on the engine only, so a
//! snapshot fits every database of its engine. The archives are made and
//! unpacked by a throwaway Alpine container, so the same code works for every
//! engine and on every system. Files are copied, not dumped as SQL, so a
//! snapshot only fits the version that wrote it.

use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

use serde::{Deserialize, Serialize};

use crate::compose::PROJECT;
use crate::config::Database;
use crate::docker::compose_args;
use crate::engines::{EngineId, Variant};
use crate::paths::AppPaths;

/// Image used to pack and unpack the archives.
pub const HELPER_IMAGE: &str = "alpine:3";
const META: &str = "snapshot.toml";
const SQLITE_ARCHIVE: &str = "sqlite.tar.gz";

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
struct Meta {
    engine: String,
    /// Image tag of the engine when the snapshot was taken; empty when the
    /// data belonged to an unknown version.
    version: String,
    /// Image repository of the server that wrote the data (`postgis/postgis`);
    /// empty in snapshots of DBDock before 0.4.2.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    image: String,
    /// Seconds since the Unix epoch.
    created: u64,
    /// Saved automatically before "Reset data".
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    before_reset: bool,
    /// The user's description ("before migration 42").
    #[serde(default, skip_serializing_if = "String::is_empty")]
    note: String,
}

/// One saved snapshot.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Snapshot {
    pub name: String,
    pub dir: PathBuf,
    pub version: String,
    /// Image repository the data was written with; empty if not known.
    pub image: String,
    pub created: u64,
    /// All archives exist; false while saving or after a failed save.
    pub complete: bool,
    /// Saved automatically before "Reset data".
    pub before_reset: bool,
    /// Bytes on disk.
    pub size: u64,
    /// The user's description; empty for none.
    pub note: String,
}

impl Snapshot {
    /// True if the snapshot can be restored into `db`: data files only fit
    /// the version that wrote them (any version reads a SQLite file).
    pub fn fits(&self, db: &Database) -> bool {
        db.engine == EngineId::Sqlite
            || self.version_unknown()
            || db
                .engine
                .engine()
                .data_compatible(&self.version, &db.settings.version)
    }

    /// The data came from a version DBDock could not tell (saved before the
    /// reset of data that did not fit the configured version). It may be
    /// restored with any version, at the user's risk.
    pub fn version_unknown(&self) -> bool {
        self.version.trim().is_empty()
    }

    /// The image variant the data was written with (PostGIS, pgvector...),
    /// if `db` now uses another image: the variant's extension is in the
    /// data, but its library is not in the image, so its functions fail.
    pub fn missing_variant(&self, db: &Database) -> Option<&'static Variant> {
        let engine = db.engine.engine();
        let variant = self.variant(db.engine)?;
        let current = engine.image_repository(&db.settings);
        (!variant.init_sql.is_empty() && current != variant.repository).then_some(variant)
    }

    /// The image variant the data was written with, if it was one.
    pub fn variant(&self, engine: EngineId) -> Option<&'static Variant> {
        let image = self.image.trim();
        engine
            .engine()
            .variants()
            .iter()
            .find(|v| v.repository == image)
    }
}

/// Error of [`import`].
#[derive(Debug, thiserror::Error)]
pub enum ImportError {
    #[error("{0}")]
    Io(#[from] std::io::Error),
    #[error("{0}")]
    Zip(#[from] zip::result::ZipError),
    /// The file has no `snapshot.toml` or it is not readable.
    #[error("not a DBDock snapshot")]
    NotASnapshot,
    /// The snapshot is of an engine this DBDock does not know.
    #[error("unknown database `{0}`")]
    UnknownEngine(String),
    /// The snapshot is of another engine than the database it goes to.
    #[error("the snapshot is of {0}")]
    OtherEngine(&'static str),
    /// An archive of the snapshot is missing.
    #[error("`{0}` is missing")]
    Missing(String),
}

/// Archive files a complete snapshot of `engine` contains, paired with the
/// suffix of the volume each one holds.
fn archive_volumes(engine: EngineId) -> Vec<(String, &'static str)> {
    engine
        .engine()
        .volume_suffixes()
        .iter()
        .map(|suffix| (format!("{}-{suffix}.tar.gz", engine.key()), *suffix))
        .collect()
}

/// Archive files a complete snapshot of `engine` contains.
pub fn archives(engine: EngineId) -> Vec<String> {
    if engine == EngineId::Sqlite {
        vec![SQLITE_ARCHIVE.to_owned()]
    } else {
        archive_volumes(engine)
            .into_iter()
            .map(|(a, _)| a)
            .collect()
    }
}

/// True if DBDock can snapshot databases of `engine` (they have data).
pub fn supported(engine: EngineId) -> bool {
    !archives(engine).is_empty()
}

/// Snapshots of `db`, newest first.
pub fn list(paths: &AppPaths, db: &Database) -> Vec<Snapshot> {
    let Ok(entries) = std::fs::read_dir(paths.snapshots_dir(&db.id)) else {
        return Vec::new();
    };
    let mut snapshots: Vec<Snapshot> = entries
        .filter_map(Result::ok)
        .map(|entry| entry.path())
        // Folders of a running import.
        .filter(|dir| dir.extension().is_none_or(|e| e != "part"))
        .filter_map(|dir| read(db.engine, &dir))
        .collect();
    snapshots.sort_by(|a, b| b.created.cmp(&a.created).then(b.name.cmp(&a.name)));
    snapshots
}

fn read(engine: EngineId, dir: &Path) -> Option<Snapshot> {
    let text = std::fs::read_to_string(dir.join(META)).ok()?;
    let meta: Meta = toml::from_str(&text).ok()?;
    if meta.engine != engine.key() {
        return None;
    }
    let complete = archives(engine).iter().all(|a| dir.join(a).is_file());
    Some(Snapshot {
        name: dir.file_name()?.to_string_lossy().into_owned(),
        dir: dir.to_owned(),
        version: meta.version,
        image: meta.image,
        created: meta.created,
        complete,
        before_reset: meta.before_reset,
        size: dir_size(dir),
        note: meta.note,
    })
}

/// Bytes of the files directly in `dir`.
fn dir_size(dir: &Path) -> u64 {
    std::fs::read_dir(dir)
        .map(|entries| {
            entries
                .filter_map(Result::ok)
                .filter_map(|e| e.metadata().ok())
                .filter(std::fs::Metadata::is_file)
                .map(|m| m.len())
                .sum()
        })
        .unwrap_or_default()
}

/// Number and total size of the snapshots of `db`.
pub fn usage(paths: &AppPaths, db: &Database) -> (usize, u64) {
    let list = list(paths, db);
    (list.len(), list.iter().map(|s| s.size).sum())
}

/// Snapshots to delete so only the `keep` newest of `list` (newest first)
/// remain.
pub fn older_than(list: &[Snapshot], keep: usize) -> &[Snapshot] {
    list.get(keep..).unwrap_or_default()
}

/// A free folder name in `parent` for a snapshot taken at `created`.
fn free_name(parent: &Path, created: u64) -> String {
    let base = file_stamp(created);
    let mut name = base.clone();
    let mut n = 2;
    while parent.join(&name).exists() || parent.join(format!("{name}.part")).exists() {
        name = format!("{base}-{n}");
        n += 1;
    }
    name
}

pub(crate) fn now() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or_default()
}

/// Creates the folder and metadata of a new snapshot named after the time.
/// `version` is the version the data belongs to (empty if unknown) and
/// `image` the repository of the image that wrote it.
pub fn prepare(
    paths: &AppPaths,
    db: &Database,
    version: &str,
    image: &str,
    before_reset: bool,
) -> std::io::Result<Snapshot> {
    let created = now();
    let parent = paths.snapshots_dir(&db.id);
    std::fs::create_dir_all(&parent)?;
    let name = free_name(&parent, created);
    let dir = parent.join(&name);
    std::fs::create_dir(&dir)?;
    let meta = Meta {
        engine: db.engine.key().to_owned(),
        version: version.to_owned(),
        image: image.to_owned(),
        created,
        before_reset,
        note: String::new(),
    };
    let text = toml::to_string(&meta).map_err(std::io::Error::other)?;
    std::fs::write(dir.join(META), text)?;
    Ok(Snapshot {
        name,
        dir,
        version: meta.version,
        image: meta.image,
        created,
        complete: false,
        before_reset,
        size: 0,
        note: String::new(),
    })
}

/// Longest description kept.
pub const NOTE_MAX: usize = 200;

/// Sets the description of a snapshot (empty removes it). Line breaks are
/// replaced by spaces and the text is cut at [`NOTE_MAX`] characters.
pub fn set_note(snapshot: &Snapshot, note: &str) -> std::io::Result<()> {
    let path = snapshot.dir.join(META);
    let text = std::fs::read_to_string(&path)?;
    let mut meta: Meta = toml::from_str(&text).map_err(std::io::Error::other)?;
    meta.note = clean_note(note);
    let text = toml::to_string(&meta).map_err(std::io::Error::other)?;
    crate::config::write_atomic(&path, text.as_bytes()).map_err(std::io::Error::other)
}

/// One line of at most [`NOTE_MAX`] characters.
pub fn clean_note(note: &str) -> String {
    note.split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
        .chars()
        .take(NOTE_MAX)
        .collect()
}

/// Deletes a snapshot folder.
pub fn delete(snapshot: &Snapshot) -> std::io::Result<()> {
    std::fs::remove_dir_all(&snapshot.dir)
}

/// File name suggested for an exported snapshot.
pub fn export_file_name(db: &Database, snapshot: &Snapshot) -> String {
    format!("dbdock-{}-{}.zip", db.id, snapshot.name)
}

/// Writes `snapshot` of an `id` database into one zip file at `target`. The
/// archives inside are already compressed, so they are stored as they are.
pub fn export(snapshot: &Snapshot, id: EngineId, target: &Path) -> Result<(), ImportError> {
    use zip::write::SimpleFileOptions;

    let part = with_suffix(target, ".part");
    let result = (|| {
        let mut writer = zip::ZipWriter::new(std::fs::File::create(&part)?);
        let options = SimpleFileOptions::default()
            .compression_method(zip::CompressionMethod::Stored)
            .large_file(true);
        for name in std::iter::once(META.to_owned()).chain(archives(id)) {
            let mut source = std::fs::File::open(snapshot.dir.join(&name))
                .map_err(|_| ImportError::Missing(name.clone()))?;
            writer.start_file(name, options)?;
            std::io::copy(&mut source, &mut writer)?;
        }
        writer.finish()?;
        std::fs::rename(&part, target)?;
        Ok(())
    })();
    if result.is_err() {
        let _ = std::fs::remove_file(&part);
    }
    result
}

/// Adds a snapshot exported by [`export`] to the snapshots of `db` and
/// returns the new snapshot's name. The snapshot must be of the same engine.
/// Only the known files are read from the zip, so it cannot write anywhere
/// else.
pub fn import(paths: &AppPaths, file: &Path, db: &Database) -> Result<String, ImportError> {
    let mut zip = zip::ZipArchive::new(std::fs::File::open(file)?)?;
    let meta: Meta = {
        let mut entry = zip.by_name(META).map_err(|_| ImportError::NotASnapshot)?;
        let mut text = String::new();
        // The real file has a few lines.
        std::io::Read::read_to_string(&mut std::io::Read::take(&mut entry, 64 * 1024), &mut text)
            .map_err(|_| ImportError::NotASnapshot)?;
        toml::from_str(&text).map_err(|_| ImportError::NotASnapshot)?
    };
    let id = EngineId::from_key(&meta.engine)
        .ok_or_else(|| ImportError::UnknownEngine(meta.engine.clone()))?;
    if id != db.engine {
        return Err(ImportError::OtherEngine(id.display_name()));
    }
    for name in archives(id) {
        if zip.index_for_name(&name).is_none() {
            return Err(ImportError::Missing(name));
        }
    }
    let parent = paths.snapshots_dir(&db.id);
    std::fs::create_dir_all(&parent)?;
    let name = free_name(&parent, meta.created);
    // Unpacked under a temporary name: `list` never shows a half import.
    let part = parent.join(format!("{name}.part"));
    let result = (|| {
        std::fs::create_dir(&part)?;
        for archive in archives(id).into_iter().chain([META.to_owned()]) {
            let mut entry = zip.by_name(&archive)?;
            let mut target = std::fs::File::create(part.join(&archive))?;
            std::io::copy(&mut entry, &mut target)?;
        }
        std::fs::rename(&part, parent.join(&name))?;
        Ok(())
    })();
    if result.is_err() {
        let _ = std::fs::remove_dir_all(&part);
    }
    result.map(|()| name)
}

fn with_suffix(path: &Path, suffix: &str) -> PathBuf {
    let mut name = path.as_os_str().to_owned();
    name.push(suffix);
    PathBuf::from(name)
}

/// `1.2 GB`, `340 MB`, `12 kB` (decimal units, as Docker shows them).
pub fn format_size(bytes: u64) -> String {
    const UNITS: [&str; 5] = ["B", "kB", "MB", "GB", "TB"];
    let mut value = bytes as f64;
    let mut unit = 0;
    while value >= 1000.0 && unit < UNITS.len() - 1 {
        value /= 1000.0;
        unit += 1;
    }
    if unit == 0 {
        format!("{bytes} B")
    } else if value < 10.0 {
        format!("{value:.1} {}", UNITS[unit])
    } else {
        format!("{value:.0} {}", UNITS[unit])
    }
}

/// Parses a size as Docker prints it (`1.759kB`, `48.2MB`, `0B`).
pub fn parse_size(text: &str) -> Option<u64> {
    let text = text.trim();
    let split = text
        .find(|c: char| !(c.is_ascii_digit() || c == '.'))
        .unwrap_or(text.len());
    let (number, unit) = text.split_at(split);
    let number: f64 = number.parse().ok()?;
    let factor = match unit.trim().to_ascii_lowercase().as_str() {
        "" | "b" => 1.0,
        "kb" => 1e3,
        "mb" => 1e6,
        "gb" => 1e9,
        "tb" => 1e12,
        _ => return None,
    };
    Some((number * factor).round() as u64)
}

/// Volumes of `db` with the archive each one is saved to.
fn volumes_and_archives(db: &Database) -> Vec<(String, String)> {
    archive_volumes(db.engine)
        .into_iter()
        .map(|(archive, suffix)| (format!("{}-{suffix}", db.id), archive))
        .collect()
}

/// Docker invocations that save the data of `db` into `snapshot`. A running
/// server is stopped for a consistent copy and, with `start_again`, started
/// again afterwards (not before a reset, which removes it anyway).
pub fn save_commands(
    paths: &AppPaths,
    db: &Database,
    snapshot: &Snapshot,
    was_up: bool,
    start_again: bool,
    owner: Option<(u32, u32)>,
) -> Vec<Vec<String>> {
    // SQLite has no server to stop.
    let was_up = was_up && db.engine != EngineId::Sqlite;
    let compose_file = paths.compose_file();
    let services = db.services();
    let chown = owner
        .map(|(uid, gid)| format!(" && chown -R {uid}:{gid} /backup"))
        .unwrap_or_default();
    let backup = bind(&snapshot.dir, "/backup", false);
    let mut commands = Vec::new();
    if was_up {
        commands.push(compose(&compose_file, "stop", &services));
    }
    if db.engine == EngineId::Sqlite {
        // Written under a temporary name, so a broken copy never looks
        // complete.
        commands.push(helper(
            &[bind(&paths.sqlite_dir(&db.id), "/data", true), backup],
            &[("DB", &db.settings.database)],
            &format!(
                "tar czf /backup/{SQLITE_ARCHIVE}.part -C /data \"./$DB\" \
                 && mv /backup/{SQLITE_ARCHIVE}.part /backup/{SQLITE_ARCHIVE}{chown}"
            ),
        ));
    } else {
        for (volume, archive) in volumes_and_archives(db) {
            commands.push(helper(
                &[volume_mount(&volume, true), backup.clone()],
                &[],
                &format!(
                    "tar czf /backup/{archive}.part -C /volume . \
                     && mv /backup/{archive}.part /backup/{archive}{chown}"
                ),
            ));
        }
    }
    if was_up && start_again {
        commands.push(compose(&compose_file, "up", &services));
    }
    commands
}

/// Docker invocations that replace the data of `db` with `snapshot`. The
/// server runs again afterwards if it ran before.
pub fn restore_commands(
    paths: &AppPaths,
    db: &Database,
    snapshot: &Snapshot,
    was_up: bool,
    owner: Option<(u32, u32)>,
) -> Vec<Vec<String>> {
    let compose_file = paths.compose_file();
    let services = db.services();
    let backup = bind(&snapshot.dir, "/backup", true);
    let mut commands = Vec::new();
    if db.engine == EngineId::Sqlite {
        let chown = owner
            .map(|(uid, gid)| format!(" && chown {uid}:{gid} \"/data/$DB\""))
            .unwrap_or_default();
        // The archive may hold the file under an older name.
        commands.push(helper(
            &[bind(&paths.sqlite_dir(&db.id), "/data", false), backup],
            &[("DB", &db.settings.database)],
            &format!(
                "mkdir /r && tar xzf /backup/{SQLITE_ARCHIVE} -C /r \
                 && rm -f \"/data/$DB\" && mv /r/* \"/data/$DB\"{chown}"
            ),
        ));
        return commands;
    }
    // A damaged archive must be found before the data is deleted.
    let check: Vec<String> = volumes_and_archives(db)
        .iter()
        .map(|(_, archive)| format!("tar tzf /backup/{archive} > /dev/null"))
        .collect();
    commands.push(helper(
        std::slice::from_ref(&backup),
        &[],
        &check.join(" && "),
    ));
    commands.push(compose(&compose_file, "stop", &services));
    // Creates the containers and labelled volumes after a reset.
    commands.push(compose(&compose_file, "create", &services));
    for (volume, archive) in volumes_and_archives(db) {
        commands.push(helper(
            &[volume_mount(&volume, false), backup.clone()],
            &[],
            &format!(
                "find /volume -mindepth 1 -delete \
                 && tar xzf /backup/{archive} -C /volume"
            ),
        ));
    }
    if was_up {
        commands.push(compose(&compose_file, "up", &services));
    }
    commands
}

fn compose(compose_file: &Path, verb: &str, services: &[String]) -> Vec<String> {
    // `up` and `create` may pull the image: report its progress.
    let mut args = if matches!(verb, "up" | "create") {
        vec![crate::docker::worker::PROGRESS, "json", verb]
    } else {
        vec![verb]
    };
    if verb == "up" {
        args.push("-d");
    }
    args.extend(services.iter().map(String::as_str));
    compose_args(compose_file, &args)
}

/// `docker run --rm` of the helper image with mounts, environment and a
/// shell command.
pub(crate) fn helper(mounts: &[String], env: &[(&str, &str)], script: &str) -> Vec<String> {
    let mut args = vec!["run".to_owned(), "--rm".to_owned()];
    for mount in mounts {
        args.push("--mount".to_owned());
        args.push(mount.clone());
    }
    for (key, value) in env {
        args.push("-e".to_owned());
        args.push(format!("{key}={value}"));
    }
    args.extend([
        HELPER_IMAGE.to_owned(),
        "sh".to_owned(),
        "-c".to_owned(),
        format!("set -e; {script}"),
    ]);
    args
}

pub(crate) fn bind(source: &Path, target: &str, read_only: bool) -> String {
    let mut field = format!("source={}", source.to_string_lossy());
    // Docker reads the value as CSV: a comma would start the next option.
    if field.contains([',', '"']) {
        field = format!("\"{}\"", field.replace('"', "\"\""));
    }
    let mut mount = format!("type=bind,{field},target={target}");
    if read_only {
        mount.push_str(",readonly");
    }
    mount
}

fn volume_mount(volume: &str, read_only: bool) -> String {
    let mut mount = format!("type=volume,source={PROJECT}_{volume},target=/volume");
    if read_only {
        mount.push_str(",readonly");
    }
    mount
}

/// `2026-11-26_23-40-05` (UTC), used as the folder name.
pub(crate) fn file_stamp(secs: u64) -> String {
    let (y, mo, d, h, mi, s) = civil(secs);
    format!("{y:04}-{mo:02}-{d:02}_{h:02}-{mi:02}-{s:02}")
}

/// `2026-11-26 23:40 UTC`, shown in the list.
pub fn display_time(secs: u64) -> String {
    let (y, mo, d, h, mi, _) = civil(secs);
    format!("{y:04}-{mo:02}-{d:02} {h:02}:{mi:02} UTC")
}

/// Calendar date and time (UTC) of a Unix timestamp.
fn civil(secs: u64) -> (i64, u32, u32, u64, u64, u64) {
    let days = (secs / 86_400) as i64;
    let rest = secs % 86_400;
    // Howard Hinnant's days-to-civil algorithm.
    let z = days + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z.rem_euclid(146_097);
    let yoe = (doe - doe / 1_460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = (doy - (153 * mp + 2) / 5 + 1) as u32;
    let m = if mp < 10 { mp + 3 } else { mp - 9 } as u32;
    let y = yoe + era * 400 + i64::from(m <= 2);
    (y, m, d, rest / 3_600, rest % 3_600 / 60, rest % 60)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::docker::display_command;

    fn snapshot(dir: &str, version: &str) -> Snapshot {
        Snapshot {
            name: "s".into(),
            dir: PathBuf::from(dir),
            version: version.into(),
            image: String::new(),
            created: 0,
            complete: true,
            before_reset: false,
            size: 0,
            note: String::new(),
        }
    }

    #[test]
    fn timestamps() {
        assert_eq!(file_stamp(0), "1970-01-01_00-00-00");
        // 2026-11-26 23:40:05 UTC
        assert_eq!(file_stamp(1_795_736_405), "2026-11-26_23-40-05");
        assert_eq!(display_time(1_795_736_405), "2026-11-26 23:40 UTC");
        // Leap day.
        assert_eq!(file_stamp(1_709_164_800), "2024-02-29_00-00-00");
    }

    #[test]
    fn prepare_list_and_delete() {
        let dir = tempfile::tempdir().unwrap();
        let paths = AppPaths::new(dir.path());
        let db = Database::first(EngineId::Postgres);
        let first = prepare(&paths, &db, &db.settings.version, "", false).unwrap();
        let second = prepare(&paths, &db, &db.settings.version, "", false).unwrap();
        assert_ne!(first.name, second.name);
        assert!(!first.complete);
        assert_eq!(first.dir.parent().unwrap(), paths.snapshots_dir("postgres"));

        std::fs::write(first.dir.join("postgres-data.tar.gz"), "x").unwrap();
        let listed = list(&paths, &db);
        assert_eq!(listed.len(), 2);
        let first_listed = listed.iter().find(|s| s.name == first.name).unwrap();
        assert!(first_listed.complete);
        assert!(first_listed.fits(&db));
        let mut other = db.clone();
        other.settings.version = "16".into();
        assert!(!first_listed.fits(&other));
        // The same major version in a variant (PostGIS) fits.
        other.settings.image = "postgis/postgis".into();
        other.settings.version = format!("{}-3.7", db.settings.version);
        assert!(first_listed.fits(&other));
        // Other engines still need the very same tag.
        let mut mysql = snapshot("/x/snapshots/mysql/s", "8.4");
        let mut my = Database::first(EngineId::MySql);
        assert!(mysql.fits(&my));
        my.settings.version = "8.4.3".into();
        assert!(!mysql.fits(&my));
        mysql.version = "8.4.3".into();
        assert!(mysql.fits(&my));

        // Other databases and stray folders are ignored.
        assert!(list(&paths, &Database::first(EngineId::MySql)).is_empty());
        assert!(list(
            &paths,
            &Database::new(EngineId::Postgres, "postgres-2", "x")
        )
        .is_empty());
        std::fs::create_dir(paths.snapshots_dir(&db.id).join("junk")).unwrap();
        assert_eq!(list(&paths, &db).len(), 2);

        delete(first_listed).unwrap();
        assert_eq!(list(&paths, &db).len(), 1);
    }

    #[test]
    fn snapshots_remember_the_image_variant() {
        let dir = tempfile::tempdir().unwrap();
        let paths = AppPaths::new(dir.path());
        let mut db = Database::first(EngineId::Postgres);
        db.settings.image = "postgis/postgis".into();
        db.settings.version = "17-3.7".into();
        let saved = prepare(&paths, &db, "17-3.7", "postgis/postgis", false).unwrap();
        let listed = list(&paths, &db).remove(0);
        assert_eq!(listed.image, "postgis/postgis");
        assert_eq!(listed.variant(EngineId::Postgres).unwrap().label, "PostGIS");
        assert!(listed.missing_variant(&db).is_none());

        // Into the official image: it fits, but PostGIS is missing.
        let mut plain = db.clone();
        plain.settings.image.clear();
        plain.settings.version = "17".into();
        assert!(listed.fits(&plain));
        assert_eq!(listed.missing_variant(&plain).unwrap().label, "PostGIS");

        // The other way round nothing is missing; neither for old snapshots.
        let official = prepare(&paths, &plain, "17", "postgres", false).unwrap();
        let mut old = official.clone();
        old.image.clear();
        assert!(official.missing_variant(&db).is_none());
        assert!(old.missing_variant(&plain).is_none());
        assert!(saved.missing_variant(&db).is_none());
    }

    #[test]
    fn save_stops_copies_and_starts_again() {
        let paths = AppPaths::new("/home/tester/.config/dbdock");
        let db = Database::first(EngineId::MsSql);
        let snapshot = snapshot("/x/snapshots/mssql/s", &db.settings.version);
        let commands: Vec<String> =
            save_commands(&paths, &db, &snapshot, true, true, Some((1000, 1000)))
                .iter()
                .map(|c| display_command(c))
                .collect();
        assert_eq!(commands.len(), 3);
        assert!(commands[0].ends_with(" stop mssql mssql-init"));
        assert!(commands[1].starts_with(
            "docker run --rm --mount type=volume,source=dbdock_mssql-data,target=/volume,readonly"
        ));
        assert!(commands[1].contains("s,target=/backup"));
        assert!(commands[1].contains("/backup/mssql-data.tar.gz"));
        assert!(commands[1].contains("chown -R 1000:1000 /backup"));
        assert!(commands[2].ends_with(" up -d mssql mssql-init"));

        let stopped = save_commands(&paths, &db, &snapshot, false, true, None);
        assert_eq!(stopped.len(), 1);
        let before_reset = save_commands(&paths, &db, &snapshot, true, false, None);
        assert_eq!(before_reset.len(), 2, "not started again");
    }

    #[test]
    fn a_second_database_uses_its_volume_and_the_engine_archive() {
        let paths = AppPaths::new("/x");
        let db = Database::new(EngineId::Postgres, "postgres-2", "Shop");
        let snapshot = snapshot("/x/snapshots/postgres-2/s", &db.settings.version);
        let save: Vec<String> = save_commands(&paths, &db, &snapshot, true, true, None)
            .iter()
            .map(|c| display_command(c))
            .collect();
        assert!(save[0].ends_with(" stop postgres-2"));
        assert!(save[1].contains("source=dbdock_postgres-2-data"));
        // Same archive name as the first database: snapshots move freely.
        assert!(save[1].contains("/backup/postgres-data.tar.gz"));
    }

    #[test]
    fn restore_recreates_volumes_and_keeps_a_stopped_engine_stopped() {
        let paths = AppPaths::new("/x");
        let db = Database::first(EngineId::Postgres);
        let snapshot = snapshot("/x/snapshots/postgres/s", &db.settings.version);
        let commands: Vec<String> = restore_commands(&paths, &db, &snapshot, false, None)
            .iter()
            .map(|c| display_command(c))
            .collect();
        assert_eq!(commands.len(), 4);
        assert!(commands[0].contains("tar tzf /backup/postgres-data.tar.gz"));
        assert!(commands[1].ends_with(" stop postgres"));
        assert!(commands[2].ends_with(" create postgres"));
        assert!(commands[3].contains("find /volume -mindepth 1 -delete"));
        assert!(commands[3].contains("tar xzf /backup/postgres-data.tar.gz"));
    }

    #[test]
    fn restore_checks_every_archive_before_it_deletes_anything() {
        let paths = AppPaths::new("/x");
        let db = Database::first(EngineId::MongoDb);
        let snapshot = snapshot("/x/snapshots/mongodb/s", &db.settings.version);
        let commands: Vec<String> = restore_commands(&paths, &db, &snapshot, true, None)
            .iter()
            .map(|c| display_command(c))
            .collect();
        let check = commands
            .iter()
            .position(|c| {
                c.contains("tar tzf /backup/mongodb-data.tar.gz")
                    && c.contains("tar tzf /backup/mongodb-config.tar.gz")
            })
            .expect("the archives are read first");
        let stop = commands.iter().position(|c| c.contains(" stop ")).unwrap();
        let delete = commands.iter().position(|c| c.contains("-delete")).unwrap();
        assert!(check < stop && check < delete);
    }

    #[test]
    fn folders_with_commas_and_quotes_stay_one_mount_field() {
        assert_eq!(
            bind(Path::new("/x/a"), "/data", true),
            "type=bind,source=/x/a,target=/data,readonly"
        );
        assert_eq!(
            bind(Path::new("/x/a,b"), "/data", false),
            "type=bind,\"source=/x/a,b\",target=/data"
        );
        assert_eq!(
            bind(Path::new("/x/a\"b"), "/data", false),
            "type=bind,\"source=/x/a\"\"b\",target=/data"
        );
    }

    #[test]
    fn a_file_name_with_a_dash_is_not_an_option_of_tar() {
        let paths = AppPaths::new("/x");
        let mut db = Database::first(EngineId::Sqlite);
        db.settings.database = "-x.db".into();
        let snapshot = snapshot("/x/snapshots/sqlite/s", "3");
        let save = save_commands(&paths, &db, &snapshot, false, false, None);
        assert!(save[0].last().unwrap().contains("-C /data \"./$DB\""));
    }

    #[test]
    fn sqlite_copies_the_file() {
        let paths = AppPaths::new("/x");
        let db = Database::first(EngineId::Sqlite);
        assert_eq!(archives(db.engine), ["sqlite.tar.gz"]);
        let snapshot = snapshot("/x/snapshots/sqlite/s", "old");
        // Any version reads a SQLite file.
        assert!(snapshot.fits(&db));
        let save = save_commands(&paths, &db, &snapshot, true, true, None);
        assert_eq!(save.len(), 1, "SQLite has no server to stop");
        let restore = restore_commands(&paths, &db, &snapshot, true, None);
        assert_eq!(restore.len(), 1);
        assert!(restore[0].contains(&"DB=test.db".to_owned()));
    }

    #[test]
    fn export_and_import_round_trip() {
        let dir = tempfile::tempdir().unwrap();
        let paths = AppPaths::new(dir.path().join("data"));
        let db = Database::first(EngineId::InterBase);
        let mut snapshot = prepare(&paths, &db, "2020", "", true).unwrap();
        for archive in archives(db.engine) {
            std::fs::write(snapshot.dir.join(&archive), format!("data of {archive}")).unwrap();
        }
        set_note(
            &snapshot,
            "  before
 migration   42 ",
        )
        .unwrap();
        assert_eq!(list(&paths, &db)[0].note, "before migration 42");
        snapshot.complete = true;
        let file = dir.path().join(export_file_name(&db, &snapshot));
        export(&snapshot, db.engine, &file).unwrap();
        assert!(file.is_file());
        assert!(!with_suffix(&file, ".part").exists());

        // Import into another data directory: a new folder of the database.
        let other = AppPaths::new(dir.path().join("other"));
        let name = import(&other, &file, &db).unwrap();
        let imported = list(&other, &db);
        assert_eq!(imported.len(), 1);
        assert_eq!(imported[0].name, name);
        assert!(imported[0].complete);
        assert!(imported[0].before_reset);
        assert_eq!(imported[0].version, "2020");
        assert_eq!(imported[0].note, "before migration 42");
        for archive in archives(db.engine) {
            assert_eq!(
                std::fs::read_to_string(imported[0].dir.join(&archive)).unwrap(),
                format!("data of {archive}")
            );
        }
        // A second import gets its own name.
        let second = import(&other, &file, &db).unwrap();
        assert_ne!(second, name);
        assert_eq!(list(&other, &db).len(), 2);
        // Another engine refuses it.
        assert!(matches!(
            import(&other, &file, &Database::first(EngineId::Firebird)),
            Err(ImportError::OtherEngine("InterBase"))
        ));
    }

    #[test]
    fn import_rejects_other_files() {
        let dir = tempfile::tempdir().unwrap();
        let paths = AppPaths::new(dir.path());
        let db = Database::first(EngineId::Postgres);
        let not_zip = dir.path().join("x.zip");
        std::fs::write(&not_zip, "hello").unwrap();
        assert!(import(&paths, &not_zip, &db).is_err());

        let snapshot = prepare(&paths, &db, "17", "postgres", false).unwrap();
        // The archive was never written.
        let file = dir.path().join("broken.zip");
        assert!(matches!(
            export(&snapshot, db.engine, &file),
            Err(ImportError::Missing(_))
        ));
        assert!(!file.exists());
    }

    #[test]
    fn unknown_version_fits_any() {
        let mut db = Database::first(EngineId::Postgres);
        let snapshot = snapshot("/x", "");
        assert!(snapshot.version_unknown());
        db.settings.version = "13".into();
        assert!(snapshot.fits(&db));
    }

    #[test]
    fn sizes() {
        assert_eq!(parse_size("1.759kB"), Some(1_759));
        assert_eq!(parse_size("48.2MB"), Some(48_200_000));
        assert_eq!(parse_size("0B"), Some(0));
        assert_eq!(parse_size("1.1GB"), Some(1_100_000_000));
        assert_eq!(parse_size("N/A"), None);
        assert_eq!(format_size(512), "512 B");
        assert_eq!(format_size(1_759), "1.8 kB");
        assert_eq!(format_size(48_200_000), "48 MB");
        assert_eq!(format_size(1_100_000_000), "1.1 GB");
    }

    #[test]
    fn older_than_keeps_the_newest() {
        let snapshot = |n: u64| Snapshot {
            name: n.to_string(),
            dir: PathBuf::new(),
            version: String::new(),
            image: String::new(),
            created: n,
            complete: true,
            before_reset: false,
            size: 0,
            note: String::new(),
        };
        let list: Vec<Snapshot> = (0..5).rev().map(snapshot).collect();
        let old: Vec<&str> = older_than(&list, 3)
            .iter()
            .map(|s| s.name.as_str())
            .collect();
        assert_eq!(old, ["1", "0"]);
        assert!(older_than(&list[..2], 3).is_empty());
    }

    #[test]
    fn every_engine_has_something_to_save() {
        for id in EngineId::ALL {
            assert!(supported(id), "{id:?}");
        }
    }
}
