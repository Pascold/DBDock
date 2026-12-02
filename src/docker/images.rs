//! Docker images of the DBDock databases: which exist, how big they are and
//! which are no longer needed.
//!
//! Only images of the server engines count (PostgreSQL, MySQL, ...). Alpine
//! (SQLite and the snapshot helper) is left alone: it is small and used by
//! many other projects.

use std::time::Duration;

use serde::Deserialize;

use crate::config::AppConfig;
use crate::engines::EngineId;
use crate::snapshots::parse_size;

const LIST_TIMEOUT: Duration = Duration::from_secs(30);
const REMOVE_TIMEOUT: Duration = Duration::from_secs(120);

/// One local image of a DBDock database engine.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ImageInfo {
    pub engine: EngineId,
    /// `postgres:16`.
    pub reference: String,
    pub tag: String,
    /// Bytes as Docker reports them (layers shared between versions count
    /// once per image).
    pub size: u64,
    /// Names of the databases set to this version.
    pub used_by: Vec<String>,
    /// Containers (of any project) that use the image; `None` if Docker did
    /// not say.
    pub containers: Option<u32>,
}

impl ImageInfo {
    /// Neither configured in DBDock nor used by a container.
    pub fn unused(&self) -> bool {
        self.used_by.is_empty() && self.containers.is_none_or(|n| n == 0)
    }
}

#[derive(Deserialize)]
struct Row {
    #[serde(rename = "Repository", default)]
    repository: String,
    #[serde(rename = "Tag", default)]
    tag: String,
    #[serde(rename = "Size", default)]
    size: String,
    #[serde(rename = "Containers", default)]
    containers: String,
}

/// Repository of the official image of `id`, e.g.
/// `mcr.microsoft.com/mssql/server`.
fn repository(id: EngineId) -> String {
    id.engine().repository().to_owned()
}

/// Every repository counted as an image of a DBDock engine: the official
/// ones, their variants and the images the databases are set to.
fn repositories(config: &AppConfig) -> Vec<(EngineId, String)> {
    let mut repositories: Vec<(EngineId, String)> = Vec::new();
    let mut add = |id: EngineId, repository: String| {
        if !repositories.iter().any(|(_, r)| *r == repository) {
            repositories.push((id, repository));
        }
    };
    for id in engines() {
        add(id, repository(id));
        for variant in id.engine().variants() {
            add(id, variant.repository.to_owned());
        }
    }
    for db in &config.databases {
        if db.engine != EngineId::Sqlite {
            add(db.engine, db.engine.engine().image_repository(&db.settings));
        }
    }
    repositories
}

/// Engines whose images are listed.
fn engines() -> impl Iterator<Item = EngineId> {
    EngineId::ALL
        .into_iter()
        .filter(|&id| id != EngineId::Sqlite)
}

/// Local images of the DBDock engines, biggest first.
pub fn list(config: &AppConfig) -> Result<Vec<ImageInfo>, String> {
    let args: Vec<String> = ["image", "ls", "--format", "json"]
        .map(str::to_owned)
        .to_vec();
    let out = super::run(&args, LIST_TIMEOUT).map_err(|e| e.to_string())?;
    if !out.success {
        return Err(out.error_text());
    }
    Ok(parse(&out.stdout, config))
}

fn parse(output: &str, config: &AppConfig) -> Vec<ImageInfo> {
    let repositories = repositories(config);
    let mut images: Vec<ImageInfo> = output
        .lines()
        .filter_map(|line| serde_json::from_str::<Row>(line.trim()).ok())
        .filter(|row| !row.tag.is_empty() && row.tag != "<none>")
        .filter_map(|row| {
            let engine = repositories
                .iter()
                .find(|(_, repo)| *repo == row.repository)?
                .0;
            Some(ImageInfo {
                engine,
                reference: format!("{}:{}", row.repository, row.tag),
                used_by: config
                    .of_engine(engine)
                    .filter(|db| {
                        db.settings.version.trim() == row.tag
                            && db.engine.engine().image_repository(&db.settings) == row.repository
                    })
                    .map(|db| db.name.clone())
                    .collect(),
                size: parse_size(&row.size).unwrap_or_default(),
                containers: row.containers.trim().parse().ok(),
                tag: row.tag,
            })
        })
        .collect();
    images.sort_by(|a, b| b.size.cmp(&a.size).then(a.reference.cmp(&b.reference)));
    images
}

/// Removes the images; returns the error text of each one that failed.
/// Docker itself refuses to remove an image a container still uses.
pub fn remove(references: &[String]) -> Vec<(String, String)> {
    references
        .iter()
        .filter_map(|reference| {
            let args = vec!["image".to_owned(), "rm".to_owned(), reference.clone()];
            let error = match super::run(&args, REMOVE_TIMEOUT) {
                Ok(out) if out.success => return None,
                Ok(out) => out.error_text(),
                Err(e) => e.to_string(),
            };
            Some((reference.clone(), error))
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn repositories_of_the_engines() {
        assert_eq!(repository(EngineId::Postgres), "postgres");
        assert_eq!(
            repository(EngineId::MsSql),
            "mcr.microsoft.com/mssql/server"
        );
        assert_eq!(repository(EngineId::Firebird), "firebirdsql/firebird");
        assert!(engines().all(|id| id != EngineId::Sqlite));
    }

    #[test]
    fn lists_only_engine_images() {
        let output = r#"{"Containers":"0","Repository":"postgres","Size":"659MB","Tag":"15"}
{"Containers":"1","Repository":"postgres","Size":"671MB","Tag":"17"}
{"Containers":"0","Repository":"postgres","Size":"676MB","Tag":"18"}
{"Containers":"N/A","Repository":"mcr.microsoft.com/mssql/server","Size":"1.6GB","Tag":"2019-latest"}
{"Containers":"0","Repository":"alpine","Size":"8MB","Tag":"3"}
{"Containers":"0","Repository":"pgvector/pgvector","Size":"700MB","Tag":"pg17"}
{"Containers":"0","Repository":"nginx","Size":"190MB","Tag":"latest"}
{"Containers":"0","Repository":"postgres","Size":"600MB","Tag":"<none>"}"#;
        let mut config = AppConfig::default();
        config.databases[0].settings.version = "18".into();
        let images = parse(output, &config);
        let refs: Vec<&str> = images.iter().map(|i| i.reference.as_str()).collect();
        assert_eq!(
            refs,
            [
                "mcr.microsoft.com/mssql/server:2019-latest",
                "pgvector/pgvector:pg17",
                "postgres:18",
                "postgres:17",
                "postgres:15"
            ]
        );
        let unused: Vec<&str> = images
            .iter()
            .filter(|i| i.unused())
            .map(|i| i.reference.as_str())
            .collect();
        // 18 is configured, 17 runs in a container; unknown counts may go.
        assert_eq!(
            unused,
            [
                "mcr.microsoft.com/mssql/server:2019-latest",
                "pgvector/pgvector:pg17",
                "postgres:15"
            ]
        );
        assert_eq!(images[0].containers, None);
        assert_eq!(images[4].size, 659_000_000);
        // Set to the variant: it is in use, postgres:18 no longer.
        config.databases[0].settings.image = "pgvector/pgvector".into();
        config.databases[0].settings.version = "pg17".into();
        let images = parse(output, &config);
        let pgvector = images.iter().find(|i| i.tag == "pg17").unwrap();
        assert_eq!(pgvector.used_by, ["PostgreSQL"]);
        assert_eq!(pgvector.engine, EngineId::Postgres);
        assert!(images.iter().find(|i| i.tag == "18").unwrap().unused());
    }
}
