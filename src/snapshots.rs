//! Snapshots of a database's data: "Save state" and "Restore state".
//!
//! A snapshot is a folder `snapshots/<engine>/<name>/` in the data directory
//! with `snapshot.toml` and one `<volume>.tar.gz` per data volume (for
//! SQLite `sqlite.tar.gz` with the database file). The archives are made and
//! unpacked by a throwaway Alpine container, so the same code works for every
//! engine and on every system. Files are copied, not dumped as SQL, so a
//! snapshot only fits the version that wrote it.

use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

use serde::{Deserialize, Serialize};

use crate::compose::PROJECT;
use crate::config::EngineSettings;
use crate::docker::compose_args;
use crate::engines::EngineId;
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
    /// Seconds since the Unix epoch.
    created: u64,
    /// Saved automatically before "Reset data".
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    before_reset: bool,
}

/// One saved snapshot.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Snapshot {
    pub name: String,
    pub dir: PathBuf,
    pub version: String,
    pub created: u64,
    /// All archives exist; false while saving or after a failed save.
    pub complete: bool,
    /// Saved automatically before "Reset data".
    pub before_reset: bool,
    /// Bytes on disk.
    pub size: u64,
}

impl Snapshot {
    /// True if the snapshot can be restored with `settings`: data files only
    /// fit the version that wrote them (any version reads a SQLite file).
    pub fn fits(&self, id: EngineId, settings: &EngineSettings) -> bool {
        id == EngineId::Sqlite
            || self.version_unknown()
            || self.version.trim() == settings.version.trim()
    }

    /// The data came from a version DBDock could not tell (saved before the
    /// reset of data that did not fit the configured version). It may be
    /// restored with any version, at the user's risk.
    pub fn version_unknown(&self) -> bool {
        self.version.trim().is_empty()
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
    /// An archive of the snapshot is missing.
    #[error("`{0}` is missing")]
    Missing(String),
}

/// Archive files a complete snapshot of `id` contains.
pub fn archives(id: EngineId) -> Vec<String> {
    if id == EngineId::Sqlite {
        vec![SQLITE_ARCHIVE.to_owned()]
    } else {
        id.engine()
            .volumes()
            .iter()
            .map(|v| format!("{v}.tar.gz"))
            .collect()
    }
}

/// True if DBDock can snapshot `id` (it has data to copy).
pub fn supported(id: EngineId) -> bool {
    !archives(id).is_empty()
}

/// Snapshots of `id`, newest first.
pub fn list(paths: &AppPaths, id: EngineId) -> Vec<Snapshot> {
    let Ok(entries) = std::fs::read_dir(paths.snapshots_dir(id)) else {
        return Vec::new();
    };
    let mut snapshots: Vec<Snapshot> = entries
        .filter_map(Result::ok)
        .map(|entry| entry.path())
        // Folders of a running import.
        .filter(|dir| dir.extension().is_none_or(|e| e != "part"))
        .filter_map(|dir| read(id, &dir))
        .collect();
    snapshots.sort_by(|a, b| b.created.cmp(&a.created).then(b.name.cmp(&a.name)));
    snapshots
}

fn read(id: EngineId, dir: &Path) -> Option<Snapshot> {
    let text = std::fs::read_to_string(dir.join(META)).ok()?;
    let meta: Meta = toml::from_str(&text).ok()?;
    if meta.engine != id.key() {
        return None;
    }
    let complete = archives(id).iter().all(|a| dir.join(a).is_file());
    Some(Snapshot {
        name: dir.file_name()?.to_string_lossy().into_owned(),
        dir: dir.to_owned(),
        version: meta.version,
        created: meta.created,
        complete,
        before_reset: meta.before_reset,
        size: dir_size(dir),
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

/// Number and total size of the snapshots of `id`.
pub fn usage(paths: &AppPaths, id: EngineId) -> (usize, u64) {
    let list = list(paths, id);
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

fn now() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or_default()
}

/// Creates the folder and metadata of a new snapshot named after the time.
/// `version` is the version the data belongs to (empty if unknown).
pub fn prepare(
    paths: &AppPaths,
    id: EngineId,
    version: &str,
    before_reset: bool,
) -> std::io::Result<Snapshot> {
    let created = now();
    let parent = paths.snapshots_dir(id);
    std::fs::create_dir_all(&parent)?;
    let name = free_name(&parent, created);
    let dir = parent.join(&name);
    std::fs::create_dir(&dir)?;
    let meta = Meta {
        engine: id.key().to_owned(),
        version: version.to_owned(),
        created,
        before_reset,
    };
    let text = toml::to_string(&meta).map_err(std::io::Error::other)?;
    std::fs::write(dir.join(META), text)?;
    Ok(Snapshot {
        name,
        dir,
        version: meta.version,
        created,
        complete: false,
        before_reset,
        size: 0,
    })
}

/// Deletes a snapshot folder.
pub fn delete(snapshot: &Snapshot) -> std::io::Result<()> {
    std::fs::remove_dir_all(&snapshot.dir)
}

/// File name suggested for an exported snapshot.
pub fn export_file_name(id: EngineId, snapshot: &Snapshot) -> String {
    format!("dbdock-{}-{}.zip", id.key(), snapshot.name)
}

/// Writes `snapshot` into one zip file at `target`. The archives inside are
/// already compressed, so they are stored as they are.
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

/// Adds a snapshot exported by [`export`] to the snapshots of its engine and
/// returns the engine and the new snapshot's name. Only the known files are
/// read from the zip, so it cannot write anywhere else.
pub fn import(paths: &AppPaths, file: &Path) -> Result<(EngineId, String), ImportError> {
    let mut zip = zip::ZipArchive::new(std::fs::File::open(file)?)?;
    let meta: Meta = {
        let mut entry = zip.by_name(META).map_err(|_| ImportError::NotASnapshot)?;
        let mut text = String::new();
        std::io::Read::read_to_string(&mut entry, &mut text)
            .map_err(|_| ImportError::NotASnapshot)?;
        toml::from_str(&text).map_err(|_| ImportError::NotASnapshot)?
    };
    let id = EngineId::from_key(&meta.engine)
        .ok_or_else(|| ImportError::UnknownEngine(meta.engine.clone()))?;
    for name in archives(id) {
        if zip.index_for_name(&name).is_none() {
            return Err(ImportError::Missing(name));
        }
    }
    let parent = paths.snapshots_dir(id);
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
    result.map(|()| (id, name))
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

/// Docker invocations that save the data of `id` into `snapshot`. A running
/// server is stopped for a consistent copy and, with `start_again`, started
/// again afterwards (not before a reset, which removes it anyway).
pub fn save_commands(
    paths: &AppPaths,
    id: EngineId,
    settings: &EngineSettings,
    snapshot: &Snapshot,
    was_up: bool,
    start_again: bool,
    owner: Option<(u32, u32)>,
) -> Vec<Vec<String>> {
    // SQLite has no server to stop.
    let was_up = was_up && id != EngineId::Sqlite;
    let compose_file = paths.compose_file();
    let services = id.engine().start_services();
    let chown = owner
        .map(|(uid, gid)| format!(" && chown -R {uid}:{gid} /backup"))
        .unwrap_or_default();
    let backup = bind(&snapshot.dir, "/backup", false);
    let mut commands = Vec::new();
    if was_up {
        commands.push(compose(&compose_file, "stop", services));
    }
    if id == EngineId::Sqlite {
        // Written under a temporary name, so a broken copy never looks
        // complete.
        commands.push(helper(
            &[bind(&paths.sqlite_dir(), "/data", true), backup],
            &[("DB", &settings.database)],
            &format!(
                "tar czf /backup/{SQLITE_ARCHIVE}.part -C /data \"$DB\" \
                 && mv /backup/{SQLITE_ARCHIVE}.part /backup/{SQLITE_ARCHIVE}{chown}"
            ),
        ));
    } else {
        for volume in id.engine().volumes() {
            commands.push(helper(
                &[volume_mount(volume, true), backup.clone()],
                &[],
                &format!(
                    "tar czf /backup/{volume}.tar.gz.part -C /volume . \
                     && mv /backup/{volume}.tar.gz.part /backup/{volume}.tar.gz{chown}"
                ),
            ));
        }
    }
    if was_up && start_again {
        commands.push(compose(&compose_file, "up", services));
    }
    commands
}

/// Docker invocations that replace the data of `id` with `snapshot`. The
/// engine runs again afterwards if it ran before.
pub fn restore_commands(
    paths: &AppPaths,
    id: EngineId,
    settings: &EngineSettings,
    snapshot: &Snapshot,
    was_up: bool,
    owner: Option<(u32, u32)>,
) -> Vec<Vec<String>> {
    let compose_file = paths.compose_file();
    let services = id.engine().start_services();
    let backup = bind(&snapshot.dir, "/backup", true);
    let mut commands = Vec::new();
    if id == EngineId::Sqlite {
        let chown = owner
            .map(|(uid, gid)| format!(" && chown {uid}:{gid} \"/data/$DB\""))
            .unwrap_or_default();
        // The archive may hold the file under an older name.
        commands.push(helper(
            &[bind(&paths.sqlite_dir(), "/data", false), backup],
            &[("DB", &settings.database)],
            &format!(
                "mkdir /r && tar xzf /backup/{SQLITE_ARCHIVE} -C /r \
                 && rm -f \"/data/$DB\" && mv /r/* \"/data/$DB\"{chown}"
            ),
        ));
        return commands;
    }
    commands.push(compose(&compose_file, "stop", services));
    // Creates the containers and labelled volumes after a reset.
    commands.push(compose(&compose_file, "create", services));
    for volume in id.engine().volumes() {
        commands.push(helper(
            &[volume_mount(volume, false), backup.clone()],
            &[],
            &format!(
                "find /volume -mindepth 1 -delete \
                 && tar xzf /backup/{volume}.tar.gz -C /volume"
            ),
        ));
    }
    if was_up {
        commands.push(compose(&compose_file, "up", services));
    }
    commands
}

fn compose(compose_file: &Path, verb: &str, services: &[&str]) -> Vec<String> {
    // `up` and `create` may pull the image: report its progress.
    let mut args = if matches!(verb, "up" | "create") {
        vec![crate::docker::worker::PROGRESS, "json", verb]
    } else {
        vec![verb]
    };
    if verb == "up" {
        args.push("-d");
    }
    args.extend(services);
    compose_args(compose_file, &args)
}

/// `docker run --rm` of the helper image with mounts, environment and a
/// shell command.
fn helper(mounts: &[String], env: &[(&str, &str)], script: &str) -> Vec<String> {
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

fn bind(source: &Path, target: &str, read_only: bool) -> String {
    let mut mount = format!(
        "type=bind,source={},target={target}",
        source.to_string_lossy()
    );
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
fn file_stamp(secs: u64) -> String {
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
        let id = EngineId::Postgres;
        let settings = id.engine().default_settings();
        let first = prepare(&paths, id, &settings.version, false).unwrap();
        let second = prepare(&paths, id, &settings.version, false).unwrap();
        assert_ne!(first.name, second.name);
        assert!(!first.complete);

        std::fs::write(first.dir.join("postgres-data.tar.gz"), "x").unwrap();
        let listed = list(&paths, id);
        assert_eq!(listed.len(), 2);
        let first_listed = listed.iter().find(|s| s.name == first.name).unwrap();
        assert!(first_listed.complete);
        assert!(first_listed.fits(id, &settings));
        let mut other = settings.clone();
        other.version = "16".into();
        assert!(!first_listed.fits(id, &other));

        // Other engines and stray folders are ignored.
        assert!(list(&paths, EngineId::MySql).is_empty());
        std::fs::create_dir(paths.snapshots_dir(id).join("junk")).unwrap();
        assert_eq!(list(&paths, id).len(), 2);

        delete(first_listed).unwrap();
        assert_eq!(list(&paths, id).len(), 1);
    }

    #[test]
    fn save_stops_copies_and_starts_again() {
        let paths = AppPaths::new("/home/tester/.config/dbdock");
        let id = EngineId::MsSql;
        let settings = id.engine().default_settings();
        let snapshot = Snapshot {
            name: "s".into(),
            dir: paths.snapshots_dir(id).join("s"),
            version: settings.version.clone(),
            created: 0,
            complete: false,
            before_reset: false,
            size: 0,
        };
        let commands: Vec<String> = save_commands(
            &paths,
            id,
            &settings,
            &snapshot,
            true,
            true,
            Some((1000, 1000)),
        )
        .iter()
        .map(|c| display_command(c))
        .collect();
        assert_eq!(commands.len(), 3);
        assert!(commands[0].ends_with(" stop mssql mssql-init"));
        assert!(commands[1].starts_with(
            "docker run --rm --mount type=volume,source=dbdock_mssql-data,target=/volume,readonly"
        ));
        assert!(commands[1].contains("s,target=/backup"));
        assert!(commands[1].contains("chown -R 1000:1000 /backup"));
        assert!(commands[2].ends_with(" up -d mssql mssql-init"));

        let stopped = save_commands(&paths, id, &settings, &snapshot, false, true, None);
        assert_eq!(stopped.len(), 1);
    }

    #[test]
    fn restore_recreates_volumes_and_keeps_a_stopped_engine_stopped() {
        let paths = AppPaths::new("/x");
        let id = EngineId::Postgres;
        let settings = id.engine().default_settings();
        let snapshot = Snapshot {
            name: "s".into(),
            dir: PathBuf::from("/x/snapshots/postgres/s"),
            version: settings.version.clone(),
            created: 0,
            complete: true,
            before_reset: false,
            size: 0,
        };
        let commands: Vec<String> = restore_commands(&paths, id, &settings, &snapshot, false, None)
            .iter()
            .map(|c| display_command(c))
            .collect();
        assert_eq!(commands.len(), 3);
        assert!(commands[0].ends_with(" stop postgres"));
        assert!(commands[1].ends_with(" create postgres"));
        assert!(commands[2].contains("find /volume -mindepth 1 -delete"));
        assert!(commands[2].contains("tar xzf /backup/postgres-data.tar.gz"));
    }

    #[test]
    fn sqlite_copies_the_file() {
        let paths = AppPaths::new("/x");
        let id = EngineId::Sqlite;
        let settings = id.engine().default_settings();
        assert_eq!(archives(id), ["sqlite.tar.gz"]);
        let snapshot = Snapshot {
            name: "s".into(),
            dir: PathBuf::from("/x/snapshots/sqlite/s"),
            version: "old".into(),
            created: 0,
            complete: true,
            before_reset: false,
            size: 0,
        };
        // Any version reads a SQLite file.
        assert!(snapshot.fits(id, &settings));
        let save = save_commands(&paths, id, &settings, &snapshot, true, true, None);
        assert_eq!(save.len(), 1, "SQLite has no server to stop");
        let restore = restore_commands(&paths, id, &settings, &snapshot, true, None);
        assert_eq!(restore.len(), 1);
        assert!(restore[0].contains(&"DB=test.db".to_owned()));
    }

    #[test]
    fn export_and_import_round_trip() {
        let dir = tempfile::tempdir().unwrap();
        let paths = AppPaths::new(dir.path().join("data"));
        let id = EngineId::InterBase;
        let mut snapshot = prepare(&paths, id, "2020", true).unwrap();
        for archive in archives(id) {
            std::fs::write(snapshot.dir.join(&archive), format!("data of {archive}")).unwrap();
        }
        snapshot.complete = true;
        let file = dir.path().join(export_file_name(id, &snapshot));
        export(&snapshot, id, &file).unwrap();
        assert!(file.is_file());
        assert!(!with_suffix(&file, ".part").exists());

        // Import into another data directory: a new folder of the same engine.
        let other = AppPaths::new(dir.path().join("other"));
        let (engine, name) = import(&other, &file).unwrap();
        assert_eq!(engine, id);
        let imported = list(&other, id);
        assert_eq!(imported.len(), 1);
        assert_eq!(imported[0].name, name);
        assert!(imported[0].complete);
        assert!(imported[0].before_reset);
        assert_eq!(imported[0].version, "2020");
        for archive in archives(id) {
            assert_eq!(
                std::fs::read_to_string(imported[0].dir.join(&archive)).unwrap(),
                format!("data of {archive}")
            );
        }
        // A second import gets its own name.
        let (_, second) = import(&other, &file).unwrap();
        assert_ne!(second, name);
        assert_eq!(list(&other, id).len(), 2);
    }

    #[test]
    fn import_rejects_other_files() {
        let dir = tempfile::tempdir().unwrap();
        let paths = AppPaths::new(dir.path());
        let not_zip = dir.path().join("x.zip");
        std::fs::write(&not_zip, "hello").unwrap();
        assert!(import(&paths, &not_zip).is_err());

        let snapshot = prepare(&paths, EngineId::Postgres, "17", false).unwrap();
        // The archive was never written.
        let file = dir.path().join("broken.zip");
        assert!(matches!(
            export(&snapshot, EngineId::Postgres, &file),
            Err(ImportError::Missing(_))
        ));
        assert!(!file.exists());
    }

    #[test]
    fn unknown_version_fits_any() {
        let id = EngineId::Postgres;
        let mut settings = id.engine().default_settings();
        let snapshot = Snapshot {
            name: "s".into(),
            dir: PathBuf::from("/x"),
            version: String::new(),
            created: 0,
            complete: true,
            before_reset: true,
            size: 0,
        };
        assert!(snapshot.version_unknown());
        settings.version = "13".into();
        assert!(snapshot.fits(id, &settings));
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
            created: n,
            complete: true,
            before_reset: false,
            size: 0,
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
