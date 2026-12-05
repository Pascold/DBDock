use super::{defaults, url, ConnectionInfo, Engine, EngineId, Field, Variant, HOST};
use crate::compose::{self, ComposeContext, Yaml};
use crate::config::{Database, EngineSettings};
use crate::paths::AppPaths;

pub struct Postgres;

impl Engine for Postgres {
    fn id(&self) -> EngineId {
        EngineId::Postgres
    }

    fn default_settings(&self) -> EngineSettings {
        EngineSettings {
            enabled: true,
            version: "17".into(),
            port: 5432,
            database: defaults::DATABASE.into(),
            user: defaults::USER.into(),
            password: defaults::PASSWORD.into(),
            admin_password: String::new(),
            seed: true,
            lan_access: false,
            autostart: false,
            memory_mb: 0,
            ..EngineSettings::default()
        }
    }

    fn fields(&self) -> &'static [Field] {
        &[
            Field::Image,
            Field::Version,
            Field::Port,
            Field::Database,
            Field::User,
            Field::Password,
            Field::Seed,
            Field::LanAccess,
            Field::Memory,
            Field::Autostart,
            Field::Timezone,
            Field::Collation,
            Field::Parameters,
        ]
    }

    fn version_suggestions(&self) -> &'static [&'static str] {
        &["19", "18", "17", "16", "15", "14", "13"]
    }

    // 13 ended in November 2025, 14 in November 2026.
    fn eol_versions(&self) -> &'static [&'static str] {
        &["14", "13"]
    }

    fn repository(&self) -> &'static str {
        "postgres"
    }

    fn variants(&self) -> &'static [Variant] {
        &[
            Variant {
                repository: "postgis/postgis",
                label: "PostGIS",
                tags: &["19-3.7", "18-3.7", "17-3.7", "16-3.7", "15-3.7", "14-3.7"],
                init_sql: "CREATE EXTENSION IF NOT EXISTS postgis;\n",
                extensions: &[
                    "postgis",
                    "postgis_raster",
                    "postgis_topology",
                    "postgis_sfcgal",
                    "postgis_tiger_geocoder",
                    "address_standardizer",
                    "address_standardizer_data_us",
                ],
            },
            Variant {
                repository: "pgvector/pgvector",
                label: "pgvector",
                tags: &["pg19", "pg18", "pg17", "pg16", "pg15", "pg14"],
                init_sql: "CREATE EXTENSION IF NOT EXISTS vector;\n",
                extensions: &["vector"],
            },
            Variant {
                repository: "timescale/timescaledb",
                label: "TimescaleDB",
                tags: &["latest-pg18", "latest-pg17", "latest-pg16", "latest-pg15"],
                init_sql: "CREATE EXTENSION IF NOT EXISTS timescaledb;\n",
                extensions: &["timescaledb", "timescaledb_toolkit"],
            },
        ]
    }

    // The on-disk format changes only between major versions.
    fn data_compatible(&self, a: &str, b: &str) -> bool {
        if a.trim() == b.trim() {
            return true;
        }
        matches!(
            (major_version(a), major_version(b)),
            (Some(x), Some(y)) if x == y
        )
    }

    fn collation_suggestions(&self) -> &'static [&'static str] {
        &["pl-PL", "en-US", "de-DE", "fr-FR", "cs-CZ", "und"]
    }

    fn parameters_example(&self) -> &'static str {
        "max_connections=200"
    }

    fn server_args(&self, s: &EngineSettings) -> Vec<String> {
        let mut args = Vec::new();
        let timezone = s.timezone.trim();
        if !timezone.is_empty() {
            args.extend(["-c".to_owned(), format!("timezone={timezone}")]);
        }
        for (name, value) in s.parameter_pairs() {
            args.extend(["-c".to_owned(), format!("{name}={value}")]);
        }
        args
    }

    fn server_env(&self, s: &EngineSettings) -> Vec<(&'static str, String)> {
        let mut env = Vec::new();
        let timezone = s.timezone.trim();
        if !timezone.is_empty() {
            env.push(("TZ", timezone.to_owned()));
        }
        // ICU collations need no operating system locales (PostgreSQL 15+).
        let collation = s.collation.trim();
        if !collation.is_empty() {
            env.push((
                "POSTGRES_INITDB_ARGS",
                format!("--locale-provider=icu --icu-locale={collation}"),
            ));
        }
        env
    }

    fn services(&self, db: &Database, ctx: &ComposeContext<'_>) -> Vec<(String, Yaml)> {
        let s = &db.settings;
        // Seed and the user's scripts, see `compose::write_files`.
        let volumes = vec![
            compose::volume(&db.volumes()[0], data_dir(&s.version)),
            compose::bind(
                &ctx.paths.init_dir(&db.id),
                "/docker-entrypoint-initdb.d",
                true,
            ),
        ];
        let service = compose::service(self.image(s))
            .with(
                "environment",
                compose::environment([
                    ("POSTGRES_DB", s.database.as_str()),
                    ("POSTGRES_USER", s.user.as_str()),
                    ("POSTGRES_PASSWORD", s.password.as_str()),
                ]),
            )
            .with("ports", compose::ports(s, 5432))
            .with("volumes", Yaml::Seq(volumes))
            .with(
                "healthcheck",
                // -h forces TCP: during initialisation the server listens on
                // the Unix socket only, so this waits for the final server.
                compose::healthcheck(
                    "pg_isready -h 127.0.0.1 -U \"$$POSTGRES_USER\" -d \"$$POSTGRES_DB\"",
                    3,
                    40,
                    5,
                ),
            );
        vec![(db.id.clone(), service)]
    }

    fn volume_suffixes(&self) -> &'static [&'static str] {
        &["data"]
    }

    fn uses_initdb_dir(&self) -> bool {
        true
    }

    fn run_scripts_args(&self, db: &Database) -> Option<Vec<String>> {
        let run = "psql -v ON_ERROR_STOP=1 -U \"$POSTGRES_USER\" -d \"$POSTGRES_DB\" -f \"$f\"";
        Some(super::exec_args(
            db.service(),
            super::scripts_loop(super::INIT_SCRIPTS, run),
        ))
    }

    fn seed_sql(&self) -> Option<&'static str> {
        Some(include_str!("../../assets/seed/postgres.sql"))
    }

    fn console_args(&self, db: &Database) -> Option<Vec<String>> {
        let s = &db.settings;
        Some(super::console_exec(
            db.service(),
            &[("PGPASSWORD", &s.password)],
            &["psql", "-U", &s.user, "-d", &s.database],
        ))
    }

    fn connection(&self, db: &Database, _paths: &AppPaths) -> ConnectionInfo {
        let s = &db.settings;
        ConnectionInfo::server(s, s.database.clone(), &s.user, &s.password)
            .with("URL", url("postgres", s))
            .with(
                "JDBC",
                format!("jdbc:postgresql://{HOST}:{}/{}", s.port, s.database),
            )
            .with(
                "ADO.NET (Npgsql)",
                format!(
                    "Host={HOST};Port={};Database={};Username={};Password={}",
                    s.port, s.database, s.user, s.password
                ),
            )
    }
}

/// Data directory inside the container. PostgreSQL 18 images moved `PGDATA`
/// to a versioned folder under `/var/lib/postgresql`, which must be mounted
/// as a whole. Non-numeric tags (`latest`, `alpine`) are treated as newest.
pub fn data_dir(version: &str) -> &'static str {
    match major_version(version) {
        Some(major) if major < 18 => "/var/lib/postgresql/data",
        _ => "/var/lib/postgresql",
    }
}

/// Major PostgreSQL version of an image tag: `17` of `17.4-alpine`,
/// `17-3.7` (PostGIS), `pg17` (pgvector) and `latest-pg17` (TimescaleDB).
pub fn major_version(tag: &str) -> Option<u32> {
    let tag = tag.trim();
    let digits = |s: &str| -> Option<u32> {
        let end = s.find(|c: char| !c.is_ascii_digit()).unwrap_or(s.len());
        s[..end].parse().ok()
    };
    if let Some(n) = tag.find("pg").and_then(|i| digits(&tag[i + 2..])) {
        return Some(n);
    }
    let start = tag.find(|c: char| c.is_ascii_digit())?;
    // `latest`, `alpine3.20`: a word first means no version in front.
    if start > 0 && !tag[..start].ends_with('-') {
        return None;
    }
    digits(&tag[start..])
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn volume_path_depends_on_major_version() {
        assert_eq!(data_dir("17"), "/var/lib/postgresql/data");
        assert_eq!(data_dir("13.4-alpine"), "/var/lib/postgresql/data");
        assert_eq!(data_dir("9.6"), "/var/lib/postgresql/data");
        assert_eq!(data_dir("18"), "/var/lib/postgresql");
        assert_eq!(data_dir("18.1-bookworm"), "/var/lib/postgresql");
        assert_eq!(data_dir("19beta1"), "/var/lib/postgresql");
        assert_eq!(data_dir("latest"), "/var/lib/postgresql");
        assert_eq!(data_dir("alpine"), "/var/lib/postgresql");
        // Variants.
        assert_eq!(data_dir("17-3.7"), "/var/lib/postgresql/data");
        assert_eq!(data_dir("18-3.7"), "/var/lib/postgresql");
        assert_eq!(data_dir("pg17"), "/var/lib/postgresql/data");
        assert_eq!(data_dir("pg18"), "/var/lib/postgresql");
        assert_eq!(data_dir("latest-pg16"), "/var/lib/postgresql/data");
        assert_eq!(data_dir("0.8.1-pg17"), "/var/lib/postgresql/data");
        assert_eq!(major_version("alpine3.20"), None);
    }

    #[test]
    fn data_of_the_same_major_version_is_compatible() {
        for (a, b) in [
            ("17", "17"),
            ("17", "17-3.7"),
            ("17", "pg17"),
            ("pg17", "latest-pg17"),
            ("17.2", "17.6-alpine"),
            ("latest", "latest"),
        ] {
            assert!(Postgres.data_compatible(a, b), "{a} {b}");
        }
        for (a, b) in [
            ("17", "18"),
            ("17", "18-3.7"),
            ("pg16", "pg17"),
            ("17", "latest"),
            ("latest", "alpine"),
        ] {
            assert!(!Postgres.data_compatible(a, b), "{a} {b}");
        }
    }

    #[test]
    fn leaving_a_variant_loses_its_extension() {
        let official = Postgres.default_settings();
        let mut postgis = official.clone();
        postgis.image = "postgis/postgis".into();
        postgis.version = "17-3.7".into();
        let mut vector = official.clone();
        vector.image = "pgvector/pgvector".into();
        let mut custom = official.clone();
        custom.image = "example/postgres".into();

        assert_eq!(
            Postgres.lost_variant(&postgis, &official).unwrap().label,
            "PostGIS"
        );
        assert_eq!(
            Postgres.lost_variant(&postgis, &vector).unwrap().label,
            "PostGIS"
        );
        let mut newer = postgis.clone();
        newer.version = "18-3.7".into();
        assert!(Postgres.lost_variant(&postgis, &newer).is_none());
        // Into a variant, or between images without extensions: nothing lost.
        assert!(Postgres.lost_variant(&official, &postgis).is_none());
        assert!(Postgres.lost_variant(&custom, &official).is_none());
    }

    #[test]
    fn server_settings_become_arguments_and_environment() {
        let mut s = Postgres.default_settings();
        assert!(Postgres.server_args(&s).is_empty());
        assert!(Postgres.server_env(&s).is_empty());
        s.timezone = "Europe/Warsaw".into();
        s.collation = "pl-PL".into();
        s.parameters = "max_connections = 200\n\n# comment\nwork_mem=8MB\n".into();
        assert_eq!(
            Postgres.server_args(&s),
            [
                "-c",
                "timezone=Europe/Warsaw",
                "-c",
                "max_connections=200",
                "-c",
                "work_mem=8MB"
            ]
        );
        assert_eq!(
            Postgres.server_env(&s),
            [
                ("TZ", "Europe/Warsaw".to_owned()),
                (
                    "POSTGRES_INITDB_ARGS",
                    "--locale-provider=icu --icu-locale=pl-PL".to_owned()
                )
            ]
        );
        s.image = "pgvector/pgvector".into();
        s.version = "pg17".into();
        assert_eq!(Postgres.image(&s), "pgvector/pgvector:pg17");
        assert_eq!(Postgres.tag_suggestions(&s)[0], "pg19");
    }

    #[test]
    fn end_of_life_versions() {
        for eol in ["13", "13.4", "13-alpine", "14", " 14.2 "] {
            assert!(Postgres.is_eol(eol), "{eol}");
        }
        for supported in ["15", "17", "18", "130", "1", "latest", ""] {
            assert!(!Postgres.is_eol(supported), "{supported}");
        }
    }

    #[test]
    fn connection_strings() {
        let mut db = Database::first(EngineId::Postgres);
        db.settings.password = "p@ss:w/rd".into();
        let info = Postgres.connection(&db, &AppPaths::new("/x"));
        assert_eq!(info.port, Some(5432));
        assert_eq!(
            info.strings[0].1,
            "postgres://tester:p%40ss%3Aw%2Frd@localhost:5432/testdb"
        );
        assert_eq!(info.strings[1].1, "jdbc:postgresql://localhost:5432/testdb");
        assert_eq!(
            info.strings[2].1,
            "Host=localhost;Port=5432;Database=testdb;Username=tester;Password=p@ss:w/rd"
        );
    }
}
