//! Disk space used by each database: its data volumes and its snapshots.
//!
//! Volume sizes come from `docker system df -v`, which takes about a second,
//! so they are read on a background thread now and then, not by the
//! status poller.

use std::collections::BTreeMap;
use std::time::Duration;

use serde::Deserialize;

use crate::compose::PROJECT;
use crate::engines::EngineId;
use crate::paths::AppPaths;
use crate::snapshots;

/// Space used by one database.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct EngineUsage {
    /// Bytes of the data volumes (the file for SQLite); `None` if unknown.
    pub data: Option<u64>,
    pub snapshots: usize,
    pub snapshot_bytes: u64,
}

pub type Usage = BTreeMap<EngineId, EngineUsage>;

#[derive(Deserialize)]
struct Volume {
    #[serde(rename = "Name")]
    name: String,
    #[serde(rename = "Size", default)]
    size: String,
}

/// Reads the usage of every database. Snapshot sizes are always filled in;
/// volume sizes only if Docker answered.
pub fn read(paths: &AppPaths, sqlite_file: &std::path::Path) -> Usage {
    let volumes = volume_sizes().unwrap_or_default();
    EngineId::ALL
        .into_iter()
        .map(|id| {
            let (count, bytes) = snapshots::usage(paths, id);
            let data = if id == EngineId::Sqlite {
                std::fs::metadata(sqlite_file).ok().map(|m| m.len())
            } else {
                engine_data(id, &volumes)
            };
            (
                id,
                EngineUsage {
                    data,
                    snapshots: count,
                    snapshot_bytes: bytes,
                },
            )
        })
        .collect()
}

/// Sum of the volumes of `id`; `None` if none of them exists.
fn engine_data(id: EngineId, volumes: &BTreeMap<String, u64>) -> Option<u64> {
    let sizes: Vec<u64> = id
        .engine()
        .volumes()
        .iter()
        .filter_map(|v| volumes.get(&format!("{PROJECT}_{v}")).copied())
        .collect();
    (!sizes.is_empty()).then(|| sizes.iter().sum())
}

/// Sizes of all volumes by name.
fn volume_sizes() -> Option<BTreeMap<String, u64>> {
    let args: Vec<String> = ["system", "df", "-v", "--format", "{{json .Volumes}}"]
        .map(str::to_owned)
        .to_vec();
    let output = super::run(&args, Duration::from_secs(30)).ok()?;
    if !output.success {
        return None;
    }
    parse_volumes(&output.stdout)
}

fn parse_volumes(json: &str) -> Option<BTreeMap<String, u64>> {
    let volumes: Vec<Volume> = serde_json::from_str(json.trim()).ok()?;
    Some(
        volumes
            .into_iter()
            .filter_map(|v| Some((v.name, snapshots::parse_size(&v.size)?)))
            .collect(),
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_docker_output() {
        let json = r#"[{"Driver":"local","Name":"dbdock_interbase-license","Size":"1.759kB"},
            {"Name":"dbdock_interbase-data","Size":"2MB"},
            {"Name":"dbdock_postgres-data","Size":"48.2MB"},
            {"Name":"other","Size":"N/A"}]"#;
        let volumes = parse_volumes(json).unwrap();
        assert_eq!(volumes.len(), 3);
        assert_eq!(engine_data(EngineId::Postgres, &volumes), Some(48_200_000));
        assert_eq!(engine_data(EngineId::MySql, &volumes), None);
        // The license volume is not data.
        assert_eq!(engine_data(EngineId::InterBase, &volumes), Some(2_000_000));
        assert!(parse_volumes("not json").is_none());
    }
}
