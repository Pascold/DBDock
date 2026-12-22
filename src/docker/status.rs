//! Parsing `docker compose ps --format json` and deriving engine states.

use serde::Deserialize;

use crate::config::Database;
use crate::engines::EngineId;

/// One container as reported by `docker compose ps -a --format json`.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
pub struct ContainerState {
    #[serde(rename = "Service")]
    pub service: String,
    /// Container name, e.g. `dbdock-postgres-1`.
    #[serde(rename = "Name", default)]
    pub name: String,
    /// `running`, `exited`, `created`, `restarting`, `paused`, `dead`, ...
    /// Image the container runs, e.g. `postgres:17`.
    #[serde(rename = "Image", default)]
    pub image: String,
    #[serde(rename = "State", default)]
    pub state: String,
    /// `healthy`, `starting`, `unhealthy` or empty without a healthcheck.
    #[serde(rename = "Health", default)]
    pub health: String,
    #[serde(rename = "ExitCode", default)]
    pub exit_code: i64,
    /// Ports it publishes; `null` or missing without any (or in old versions).
    #[serde(rename = "Publishers", default)]
    pub publishers: Option<Vec<Publisher>>,
    /// Why the container does not work, filled in by the poller.
    #[serde(skip)]
    pub diagnosis: Option<super::diagnose::Diagnosis>,
}

/// A port published by a container.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
pub struct Publisher {
    /// Port on the host; 0 if it is only exposed.
    #[serde(rename = "PublishedPort", default)]
    pub published_port: u16,
}

/// True if the running container of `db` itself listens on its configured
/// port. Without port details any running container of `db` counts.
pub fn holds_own_port(db: &Database, containers: &[ContainerState]) -> bool {
    containers
        .iter()
        .filter(|c| c.service == db.service())
        .filter(|c| matches!(c.state.as_str(), "running" | "restarting" | "paused"))
        .any(|c| match c.publishers.as_deref() {
            None | Some([]) => true,
            Some(ports) => ports.iter().any(|p| p.published_port == db.settings.port),
        })
}

/// Parses `ps` output. Compose prints one JSON object per line (newer
/// versions) or a single JSON array (older ones); both are accepted.
pub fn parse_ps(output: &str) -> Result<Vec<ContainerState>, serde_json::Error> {
    let trimmed = output.trim();
    if trimmed.is_empty() {
        return Ok(Vec::new());
    }
    if trimmed.starts_with('[') {
        return serde_json::from_str(trimmed);
    }
    trimmed
        .lines()
        .filter(|line| !line.trim().is_empty())
        .map(serde_json::from_str)
        .collect()
}

/// State of an engine as shown on its card.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum EngineStatus {
    /// No container exists (never started or reset).
    NotCreated,
    Stopped,
    /// Container runs but is not healthy yet (or initialisation runs).
    Starting,
    /// Healthcheck passes (for SQLite: the database file exists).
    Healthy,
    /// Running, without a healthcheck to confirm readiness.
    Running,
    /// Unhealthy, crash-looping or initialisation failed.
    Error,
    /// InterBase stopped because no license is registered.
    LicenseRequired,
}

impl EngineStatus {
    /// True if a container exists, i.e. data may have been initialised.
    pub fn is_created(self) -> bool {
        self != EngineStatus::NotCreated
    }

    /// True if the server process is (or is becoming) available.
    pub fn is_up(self) -> bool {
        matches!(
            self,
            EngineStatus::Starting | EngineStatus::Healthy | EngineStatus::Running
        )
    }
}

/// Why database `db` does not work, from the first of its containers with a
/// diagnosis (the server, then helpers such as `mssql-init`).
pub fn engine_diagnosis<'c>(
    db: &Database,
    containers: &'c [ContainerState],
) -> Option<&'c super::diagnose::Diagnosis> {
    db.services().iter().find_map(|service| {
        containers
            .iter()
            .find(|c| c.service == *service)
            .and_then(|c| c.diagnosis.as_ref())
    })
}

/// Version the existing data of `db` belongs to: the image tag of its server
/// container (which may still be the old one after the version was changed
/// in the settings), the configured version without a container, and empty
/// (unknown) if the data does not fit the image that tried to open it.
pub fn data_version(db: &Database, containers: &[ContainerState]) -> String {
    if engine_diagnosis(db, containers).is_some_and(|d| d.incompatible_data) {
        return String::new();
    }
    containers
        .iter()
        .find(|c| c.service == db.service())
        .and_then(|c| image_tag(&c.image))
        .unwrap_or(&db.settings.version)
        .to_owned()
}

/// Image repository the existing data of `db` was written with: of its
/// server container (which may still be the old one after the image was
/// changed in the settings), the configured one without a container.
pub fn data_image(db: &Database, containers: &[ContainerState]) -> String {
    containers
        .iter()
        .find(|c| c.service == db.service())
        .map(|c| image_repository(&c.image).to_owned())
        .unwrap_or_else(|| db.engine.engine().image_repository(&db.settings))
}

/// `postgis/postgis` of `postgis/postgis:17-3.7`, `host:5000/x` of
/// `host:5000/x`; a `docker.io/` or `docker.io/library/` prefix is dropped.
fn image_repository(image: &str) -> &str {
    let name_start = image.rfind('/').map_or(0, |i| i + 1);
    let repository = match image[name_start..].find(':') {
        Some(colon) => &image[..name_start + colon],
        None => image,
    };
    let repository = repository.split('@').next().unwrap_or(repository);
    repository
        .strip_prefix("docker.io/library/")
        .or_else(|| repository.strip_prefix("docker.io/"))
        .unwrap_or(repository)
}

/// `17` of `postgres:17`, `2022-latest` of
/// `mcr.microsoft.com/mssql/server:2022-latest`; none for `host:5000/x`.
fn image_tag(image: &str) -> Option<&str> {
    let name = image.rsplit('/').next()?;
    name.split_once(':')
        .map(|(_, tag)| tag)
        .filter(|t| !t.is_empty())
}

/// Status of `db`, derived from all containers of the project.
/// `sqlite_file_exists` tells whether the SQLite database file is present.
pub fn engine_status(
    db: &Database,
    containers: &[ContainerState],
    sqlite_file_exists: bool,
) -> EngineStatus {
    let find = |service: &str| containers.iter().find(|c| c.service == service);
    let services = db.services();

    if db.engine == EngineId::Sqlite {
        return match find(db.service()) {
            Some(c) if c.state == "running" => EngineStatus::Starting,
            _ if sqlite_file_exists => EngineStatus::Healthy,
            Some(c) if c.exit_code != 0 => EngineStatus::Error,
            _ => EngineStatus::NotCreated,
        };
    }

    let Some(main) = find(db.service()) else {
        return EngineStatus::NotCreated;
    };
    let status = container_status(main);

    if db.engine == EngineId::InterBase
        && status == EngineStatus::Stopped
        && main.exit_code == crate::engines::interbase::LICENSE_MISSING_EXIT
    {
        return EngineStatus::LicenseRequired;
    }

    // SQL Server is usable only after the init container created the
    // database and the user.
    if db.engine == EngineId::MsSql && status == EngineStatus::Healthy {
        return match services.get(1).and_then(|init| find(init)) {
            Some(init) if init.state == "running" || init.state == "created" => {
                EngineStatus::Starting
            }
            Some(init) if init.exit_code != 0 => EngineStatus::Error,
            None => EngineStatus::Starting,
            Some(_) => EngineStatus::Healthy,
        };
    }
    status
}

fn container_status(c: &ContainerState) -> EngineStatus {
    match c.state.as_str() {
        "running" => match c.health.as_str() {
            "healthy" => EngineStatus::Healthy,
            "starting" => EngineStatus::Starting,
            "unhealthy" => EngineStatus::Error,
            _ => EngineStatus::Running,
        },
        "restarting" | "dead" => EngineStatus::Error,
        "removing" => EngineStatus::NotCreated,
        // exited, created, paused: the container exists but does not serve.
        // Exit codes of stopped servers vary (0, 137, 143...), so they are
        // not treated as errors.
        _ => EngineStatus::Stopped,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn first(id: EngineId) -> Database {
        Database::first(id)
    }

    fn c(service: &str, state: &str, health: &str, exit_code: i64) -> ContainerState {
        ContainerState {
            service: service.into(),
            name: String::new(),
            diagnosis: None,
            image: String::new(),
            state: state.into(),
            health: health.into(),
            exit_code,
            publishers: None,
        }
    }

    #[test]
    fn own_port_is_held_by_the_running_container() {
        let db = first(EngineId::Postgres);
        let ps = |state: &str, publishers: &str| {
            parse_ps(&format!(
                r#"{{"Service":"postgres","State":"{state}","Publishers":{publishers}}}"#
            ))
            .unwrap()
        };
        let own =
            r#"[{"URL":"127.0.0.1","TargetPort":5432,"PublishedPort":5432,"Protocol":"tcp"}]"#;
        let old =
            r#"[{"URL":"127.0.0.1","TargetPort":5432,"PublishedPort":5440,"Protocol":"tcp"}]"#;
        assert!(holds_own_port(&db, &ps("running", own)));
        assert!(!holds_own_port(&db, &ps("exited", "[]")));
        assert!(!holds_own_port(&db, &[]));
        // The port was changed in the settings; the container has the old one.
        assert!(!holds_own_port(&db, &ps("running", old)));
        assert!(holds_own_port(&db, &ps("restarting", "null")));
    }

    #[test]
    fn version_of_the_data() {
        assert_eq!(image_tag("postgres:17"), Some("17"));
        assert_eq!(
            image_tag("mcr.microsoft.com/mssql/server:2022-latest"),
            Some("2022-latest")
        );
        assert_eq!(image_tag("localhost:5000/postgres"), None);

        let mut old = c("postgres", "running", "healthy", 0);
        old.image = "postgres:16".into();
        assert_eq!(
            data_version(&first(EngineId::Postgres), &[old.clone()]),
            "16"
        );
        assert_eq!(data_version(&first(EngineId::Postgres), &[]), "17");
        old.diagnosis = Some(super::super::diagnose::Diagnosis {
            text: "incompatible".into(),
            incompatible_data: true,
        });
        assert_eq!(data_version(&first(EngineId::Postgres), &[old]), "");
    }

    #[test]
    fn image_of_the_data() {
        assert_eq!(
            image_repository("postgis/postgis:17-3.7"),
            "postgis/postgis"
        );
        assert_eq!(
            image_repository("docker.io/library/postgres:17"),
            "postgres"
        );
        assert_eq!(image_repository("localhost:5000/pg"), "localhost:5000/pg");
        assert_eq!(
            image_repository("localhost:5000/pg:17"),
            "localhost:5000/pg"
        );
        assert_eq!(image_repository("postgres@sha256:ab"), "postgres");

        let db = first(EngineId::Postgres);
        assert_eq!(data_image(&db, &[]), "postgres");
        let mut old = c("postgres", "running", "healthy", 0);
        old.image = "pgvector/pgvector:pg17".into();
        assert_eq!(data_image(&db, &[old]), "pgvector/pgvector");
    }

    #[test]
    fn parses_ndjson_and_arrays() {
        let line = r#"{"Command":"x","ExitCode":0,"Health":"healthy","ID":"6e","Service":"firebird","State":"running","Labels":"a=b"}"#;
        let ndjson = format!("{line}\n{}\n", line.replace("firebird", "mysql"));
        let parsed = parse_ps(&ndjson).unwrap();
        assert_eq!(parsed.len(), 2);
        assert_eq!(parsed[0], c("firebird", "running", "healthy", 0));
        assert_eq!(parsed[1].service, "mysql");

        let array = format!("[{line}]");
        assert_eq!(
            parse_ps(&array).unwrap(),
            vec![c("firebird", "running", "healthy", 0)]
        );
        assert_eq!(parse_ps("  \n").unwrap(), vec![]);
        assert!(parse_ps("garbage").is_err());
    }

    #[test]
    fn missing_optional_fields() {
        let parsed = parse_ps(r#"{"Service":"sqlite","State":"exited"}"#).unwrap();
        assert_eq!(parsed[0], c("sqlite", "exited", "", 0));
    }

    #[test]
    fn server_states() {
        let id = EngineId::Postgres;
        let status = |containers: &[ContainerState]| engine_status(&first(id), containers, false);
        assert_eq!(status(&[]), EngineStatus::NotCreated);
        assert_eq!(
            status(&[c("mysql", "running", "healthy", 0)]),
            EngineStatus::NotCreated
        );
        assert_eq!(
            status(&[c("postgres", "running", "starting", 0)]),
            EngineStatus::Starting
        );
        assert_eq!(
            status(&[c("postgres", "running", "healthy", 0)]),
            EngineStatus::Healthy
        );
        assert_eq!(
            status(&[c("postgres", "running", "unhealthy", 0)]),
            EngineStatus::Error
        );
        assert_eq!(
            status(&[c("postgres", "running", "", 0)]),
            EngineStatus::Running
        );
        assert_eq!(
            status(&[c("postgres", "exited", "", 143)]),
            EngineStatus::Stopped
        );
        assert_eq!(
            status(&[c("postgres", "created", "", 0)]),
            EngineStatus::Stopped
        );
        assert_eq!(
            status(&[c("postgres", "restarting", "", 1)]),
            EngineStatus::Error
        );
    }

    #[test]
    fn mssql_waits_for_init_container() {
        let server = c("mssql", "running", "healthy", 0);
        let status = |init: Option<ContainerState>| {
            let mut all = vec![server.clone()];
            all.extend(init);
            engine_status(&first(EngineId::MsSql), &all, false)
        };
        assert_eq!(status(None), EngineStatus::Starting);
        assert_eq!(
            status(Some(c("mssql-init", "running", "", 0))),
            EngineStatus::Starting
        );
        assert_eq!(
            status(Some(c("mssql-init", "exited", "", 1))),
            EngineStatus::Error
        );
        assert_eq!(
            status(Some(c("mssql-init", "exited", "", 0))),
            EngineStatus::Healthy
        );
        assert_eq!(
            engine_status(
                &first(EngineId::MsSql),
                &[c("mssql", "running", "starting", 0)],
                false
            ),
            EngineStatus::Starting
        );
    }

    #[test]
    fn interbase_without_license() {
        let id = EngineId::InterBase;
        let exit = crate::engines::interbase::LICENSE_MISSING_EXIT;
        assert_eq!(
            engine_status(&first(id), &[c("interbase", "exited", "", exit)], false),
            EngineStatus::LicenseRequired
        );
        assert_eq!(
            engine_status(&first(id), &[c("interbase", "exited", "", 137)], false),
            EngineStatus::Stopped
        );
        assert_eq!(
            engine_status(
                &first(id),
                &[c("interbase", "running", "healthy", 0)],
                false
            ),
            EngineStatus::Healthy
        );
        // Another engine exiting with the same code is just stopped.
        assert_eq!(
            engine_status(
                &first(EngineId::Postgres),
                &[c("postgres", "exited", "", exit)],
                false
            ),
            EngineStatus::Stopped
        );
    }

    #[test]
    fn a_second_database_has_its_own_containers() {
        let second = Database::new(EngineId::MsSql, "mssql-2", "Shop");
        let first_running = [
            c("mssql", "running", "healthy", 0),
            c("mssql-init", "exited", "", 0),
        ];
        assert_eq!(
            engine_status(&second, &first_running, false),
            EngineStatus::NotCreated
        );
        let both = [
            c("mssql-2", "running", "healthy", 0),
            c("mssql-2-init", "exited", "", 0),
        ];
        assert_eq!(engine_status(&second, &both, false), EngineStatus::Healthy);
    }

    #[test]
    fn sqlite_depends_on_the_file() {
        let id = EngineId::Sqlite;
        assert_eq!(
            engine_status(&first(id), &[], false),
            EngineStatus::NotCreated
        );
        assert_eq!(engine_status(&first(id), &[], true), EngineStatus::Healthy);
        assert_eq!(
            engine_status(&first(id), &[c("sqlite", "running", "", 0)], false),
            EngineStatus::Starting
        );
        assert_eq!(
            engine_status(&first(id), &[c("sqlite", "exited", "", 1)], false),
            EngineStatus::Error
        );
        assert_eq!(
            engine_status(&first(id), &[c("sqlite", "exited", "", 0)], true),
            EngineStatus::Healthy
        );
    }
}
