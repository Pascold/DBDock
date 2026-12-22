//! Validation of engine settings.

use std::net::{Ipv4Addr, TcpListener};

use super::{AppConfig, Database, DbId, EngineSettings};
use crate::engines::{EngineId, Field};

/// Characters that may not appear in passwords. They would have to be
/// escaped differently in SQL literals, shells and connection strings.
pub const FORBIDDEN_PASSWORD_CHARS: &[char] = &['\'', '"', '\\', '`', ';'];

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Severity {
    /// Starting the engine would fail.
    Error,
    /// Probably a problem, but starting is allowed.
    Warning,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Problem {
    Empty,
    /// Port 0 or no port.
    InvalidPort,
    /// Another enabled database uses the same host port (its name).
    PortConflict(String),
    /// Some other program listens on the port.
    PortInUse,
    /// SQL Server rejects the SA password (min. 8 characters, 3 of 4
    /// character categories).
    WeakMssqlPassword,
    /// Password contains whitespace, non-ASCII or a forbidden character.
    UnsupportedCharacters,
    /// Database or user name is not a plain identifier.
    InvalidIdentifier,
    /// SQLite file name contains path separators or other odd characters.
    InvalidFileName,
    /// Image tag contains characters Docker does not accept.
    InvalidTag,
    /// MySQL/MariaDB create `root` themselves; it cannot be the app user.
    ReservedUser,
    /// Memory limit below what the server needs to start (the minimum, MiB).
    MemoryTooLow(u32),
    /// Not a Docker image repository (`postgis/postgis`).
    InvalidImage,
    /// Time zone or collation with characters no engine accepts.
    InvalidValue,
    /// A server parameter line is not `name=value` (the name as typed).
    InvalidParameter(String),
    /// The setting needs a newer version of the engine (its name).
    NeedsVersion(String),
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Issue {
    pub field: Field,
    pub problem: Problem,
}

impl Issue {
    pub fn severity(&self) -> Severity {
        match self.problem {
            Problem::PortInUse => Severity::Warning,
            _ => Severity::Error,
        }
    }
}

/// Validates `settings` (possibly an unsaved draft) of database `db` against
/// the rest of `config`. `port_free` reports whether a host port is free; the
/// caller decides when to probe (e.g. not while the engine itself runs).
pub fn validate_engine(
    config: &AppConfig,
    db: &Database,
    settings: &EngineSettings,
    port_free: impl Fn(u16) -> bool,
) -> Vec<Issue> {
    let id = db.engine;
    let engine = id.engine();
    let mut issues = Vec::new();
    let mut push = |field, problem| issues.push(Issue { field, problem });

    for &field in engine.fields() {
        match field {
            Field::Version => {
                if settings.version.trim().is_empty() {
                    push(field, Problem::Empty);
                } else if !is_valid_tag(&settings.version) {
                    push(field, Problem::InvalidTag);
                }
            }
            Field::Port => {
                if settings.port == 0 {
                    push(field, Problem::InvalidPort);
                } else if let Some(other) = port_conflict(config, &db.id, settings) {
                    push(field, Problem::PortConflict(other));
                } else if !port_free(settings.port) {
                    push(field, Problem::PortInUse);
                }
            }
            Field::Database => {
                let valid = if id == EngineId::Sqlite {
                    is_valid_file_name(&settings.database)
                } else {
                    is_identifier(&settings.database)
                };
                if settings.database.is_empty() {
                    push(field, Problem::Empty);
                } else if !valid {
                    let problem = if id == EngineId::Sqlite {
                        Problem::InvalidFileName
                    } else {
                        Problem::InvalidIdentifier
                    };
                    push(field, problem);
                }
            }
            Field::User => {
                if settings.user.is_empty() {
                    push(field, Problem::Empty);
                } else if !is_identifier(&settings.user) {
                    push(field, Problem::InvalidIdentifier);
                } else if matches!(id, EngineId::MySql | EngineId::MariaDb)
                    && settings.user.eq_ignore_ascii_case("root")
                {
                    push(field, Problem::ReservedUser);
                }
            }
            Field::Password => {
                if let Some(problem) = password_problem(&settings.password) {
                    push(field, problem);
                }
            }
            Field::AdminPassword => {
                if let Some(problem) = password_problem(&settings.admin_password) {
                    push(field, problem);
                } else if id == EngineId::MsSql && !mssql_password_ok(&settings.admin_password) {
                    push(field, Problem::WeakMssqlPassword);
                }
            }
            Field::Memory => {
                let min = engine.min_memory_mb();
                if settings.memory_mb != 0 && settings.memory_mb < min {
                    push(field, Problem::MemoryTooLow(min));
                }
            }
            Field::Image => {
                if !settings.image.trim().is_empty() && !is_valid_repository(settings.image.trim())
                {
                    push(field, Problem::InvalidImage);
                }
            }
            Field::Timezone => {
                if !is_valid_word(settings.timezone.trim(), "_+-/:") {
                    push(field, Problem::InvalidValue);
                }
            }
            Field::Collation => {
                let collation = settings.collation.trim();
                if !is_valid_word(collation, "_-@=.") {
                    push(field, Problem::InvalidValue);
                } else if !collation.is_empty() && id == EngineId::Postgres {
                    // ICU as the default provider came with PostgreSQL 15.
                    if crate::engines::postgres::major_version(&settings.version)
                        .is_some_and(|major| major < 15)
                    {
                        push(field, Problem::NeedsVersion("PostgreSQL 15".into()));
                    }
                }
            }
            Field::Parameters => {
                if let Some(line) = settings
                    .parameter_pairs()
                    .into_iter()
                    .find(|(name, value)| !parameter_ok(name, value))
                {
                    push(field, Problem::InvalidParameter(line.0));
                }
            }
            Field::Seed | Field::LanAccess | Field::Autostart => {}
        }
    }
    issues
}

/// Validates every enabled database without probing ports. Used before
/// "Start all".
pub fn validate_enabled(config: &AppConfig) -> Vec<(String, Issue)> {
    config
        .databases
        .iter()
        .filter(|db| db.settings.enabled)
        .flat_map(|db| {
            validate_engine(config, db, &db.settings, |_| true)
                .into_iter()
                .map(move |issue| (db.id.clone(), issue))
        })
        .collect()
}

/// Name of the first other enabled database that uses the same host port.
pub fn port_conflict(config: &AppConfig, id: &str, settings: &EngineSettings) -> Option<String> {
    if !settings.enabled {
        return None;
    }
    config
        .databases
        .iter()
        .filter(|other| {
            other.id != id
                && other.settings.enabled
                && other.engine.engine().uses(Field::Port)
                && other.settings.port == settings.port
        })
        .map(|other| other.name.clone())
        .next()
}

/// The first port above `from` that no other database of `config` uses
/// (enabled or not, so switching one on later does not clash) and that
/// `port_free` reports free. Only the next 100 ports are tried, so a busy
/// range does not probe the whole port space.
pub fn free_port(
    config: &AppConfig,
    id: &str,
    from: u16,
    port_free: impl Fn(u16) -> bool,
) -> Option<u16> {
    let used: Vec<u16> = config
        .databases
        .iter()
        .filter(|other| other.id != id && other.engine.engine().uses(Field::Port))
        .map(|other| other.settings.port)
        .collect();
    (from.checked_add(1)?..=u16::MAX)
        .take(100)
        .find(|port| !used.contains(port) && port_free(*port))
}

/// Moves the new database `db` (not part of `config` yet) to the next free
/// port if another program listens on the one it got.
pub fn avoid_busy_port(config: &AppConfig, db: &mut Database, port_free: impl Fn(u16) -> bool) {
    let port = db.settings.port;
    if port != 0 && !port_free(port) {
        db.settings.port = free_port(config, &db.id, port, port_free).unwrap_or(port);
    }
}

/// A database that cannot start because something listens on its port.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BusyPort {
    pub db: DbId,
    pub port: u16,
    /// The next free port, different for every database of the list.
    pub offer: Option<u16>,
}

/// The databases of `ids` whose port is taken. `held` tells whether the
/// database's own container publishes the port, which makes it busy by
/// definition.
pub fn busy_ports(
    config: &AppConfig,
    ids: &[DbId],
    held: impl Fn(&Database) -> bool,
    port_free: impl Fn(u16) -> bool,
) -> Vec<BusyPort> {
    // Offers are entered here, so the next database gets another port.
    let mut planned = config.clone();
    let mut busy = Vec::new();
    for id in ids {
        let Some(db) = config.database(id) else {
            continue;
        };
        let port = db.settings.port;
        if !db.engine.engine().uses(Field::Port) || port == 0 || held(db) || port_free(port) {
            continue;
        }
        let offer = free_port(&planned, id, port, &port_free);
        if let (Some(offer), Some(db)) = (offer, planned.database_mut(id)) {
            db.settings.port = offer;
        }
        busy.push(BusyPort {
            db: id.clone(),
            port,
            offer,
        });
    }
    busy
}

/// SQL Server password policy: at least 8 characters from at least three of
/// the four categories upper case, lower case, digits and symbols.
pub fn mssql_password_ok(password: &str) -> bool {
    let categories = [
        password.chars().any(|c| c.is_ascii_uppercase()),
        password.chars().any(|c| c.is_ascii_lowercase()),
        password.chars().any(|c| c.is_ascii_digit()),
        password.chars().any(|c| !c.is_alphanumeric()),
    ];
    password.chars().count() >= 8 && categories.iter().filter(|&&c| c).count() >= 3
}

fn password_problem(password: &str) -> Option<Problem> {
    if password.is_empty() {
        Some(Problem::Empty)
    } else if password
        .chars()
        .any(|c| !c.is_ascii_graphic() || FORBIDDEN_PASSWORD_CHARS.contains(&c))
    {
        Some(Problem::UnsupportedCharacters)
    } else {
        None
    }
}

/// Plain SQL identifier: ASCII letter or `_`, then letters, digits or `_`.
pub fn is_identifier(s: &str) -> bool {
    let mut chars = s.chars();
    matches!(chars.next(), Some(c) if c.is_ascii_alphabetic() || c == '_')
        && chars.all(|c| c.is_ascii_alphanumeric() || c == '_')
        && s.len() <= 63
}

/// A plain file name that works on every system: no names Windows reserves
/// for devices (`nul`, `con.db`) and no dot at the end, which it drops.
fn is_valid_file_name(s: &str) -> bool {
    let stem = s.split('.').next().unwrap_or_default().to_ascii_lowercase();
    let device = matches!(stem.as_str(), "con" | "prn" | "aux" | "nul")
        || (stem.len() == 4
            && (stem.starts_with("com") || stem.starts_with("lpt"))
            && stem.ends_with(|c: char| c.is_ascii_digit()));
    !device
        && !s.starts_with('.')
        && !s.ends_with('.')
        && s.len() <= 100
        && s.chars()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, '_' | '-' | '.'))
}

/// Empty, or ASCII letters and digits with the `extra` characters.
fn is_valid_word(s: &str, extra: &str) -> bool {
    s.len() <= 64
        && s.chars()
            .all(|c| c.is_ascii_alphanumeric() || extra.contains(c))
}

/// A server parameter: a name of letters, digits, `_`, `.` and `-` and a
/// value without control characters or quotes.
fn parameter_ok(name: &str, value: &str) -> bool {
    let name_ok = name.starts_with(|c: char| c.is_ascii_alphabetic())
        && name.len() <= 64
        && name
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, '_' | '.' | '-'));
    name_ok
        && !value.is_empty()
        && !value
            .chars()
            .any(|c| c.is_control() || matches!(c, '"' | '\'' | '`' | '\\'))
}

/// Image repository: lower-case path components separated by `/`, with an
/// optional registry host (`ghcr.io`, `localhost:5000`) and no tag.
fn is_valid_repository(s: &str) -> bool {
    let mut parts: Vec<&str> = s.split('/').collect();
    if parts.len() > 1 && (parts[0].contains(['.', ':']) || parts[0] == "localhost") {
        let host = parts.remove(0);
        if !host
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, '.' | '-' | ':'))
        {
            return false;
        }
    }
    s.len() <= 200
        && parts.iter().all(|part| {
            part.starts_with(|c: char| c.is_ascii_lowercase() || c.is_ascii_digit())
                && part.chars().all(|c| {
                    c.is_ascii_lowercase() || c.is_ascii_digit() || matches!(c, '.' | '_' | '-')
                })
        })
}

/// Docker tag grammar: `[A-Za-z0-9_][A-Za-z0-9_.-]{0,127}`.
fn is_valid_tag(s: &str) -> bool {
    let mut chars = s.chars();
    matches!(chars.next(), Some(c) if c.is_ascii_alphanumeric() || c == '_')
        && chars.all(|c| c.is_ascii_alphanumeric() || matches!(c, '_' | '.' | '-'))
        && s.len() <= 128
}

/// True if nothing listens on `port`, neither on all interfaces nor on
/// loopback (Windows allows binding the more specific address even when the
/// wildcard one is taken, so both are checked). On Linux and macOS a port
/// below 1024 that only root may open counts as free: Docker can publish it.
pub fn is_port_free(port: u16) -> bool {
    [Ipv4Addr::UNSPECIFIED, Ipv4Addr::LOCALHOST]
        .into_iter()
        .all(|ip| match TcpListener::bind((ip, port)) {
            Ok(_) => true,
            Err(e) => cfg!(unix) && e.kind() == std::io::ErrorKind::PermissionDenied,
        })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sqlite_file_names_windows_reserves_are_rejected() {
        for bad in [
            "nul",
            "CON",
            "com1.db",
            "aux.sqlite",
            "test.",
            ".x",
            "a/b",
            "a b",
        ] {
            assert!(!is_valid_file_name(bad), "{bad}");
        }
        for good in ["test.db", "null.db", "com10.db", "-x.db", "console"] {
            assert!(is_valid_file_name(good), "{good}");
        }
    }

    fn check(config: &AppConfig, id: EngineId) -> Vec<Issue> {
        let db = config.first(id).unwrap();
        validate_engine(config, db, &db.settings, |_| true)
    }

    #[test]
    fn server_settings_are_checked() {
        let problems = |change: &dyn Fn(&mut EngineSettings)| {
            let mut config = AppConfig::default();
            change(config.engine_mut(EngineId::Postgres));
            check(&config, EngineId::Postgres)
                .into_iter()
                .map(|i| i.problem)
                .collect::<Vec<_>>()
        };
        let ok = |change: &dyn Fn(&mut EngineSettings)| problems(change).is_empty();
        assert!(ok(&|s| s.image = "postgis/postgis".into()));
        assert!(ok(&|s| s.image = "ghcr.io/me/pg-custom".into()));
        assert!(ok(&|s| s.image = "localhost:5000/pg".into()));
        assert_eq!(
            problems(&|s| s.image = "postgis/postgis:17".into()),
            [Problem::InvalidImage]
        );
        assert_eq!(
            problems(&|s| s.image = "Postgres".into()),
            [Problem::InvalidImage]
        );
        assert!(ok(&|s| s.timezone = "America/Argentina/Buenos_Aires".into()));
        assert!(ok(&|s| s.timezone = "Etc/GMT+2".into()));
        assert_eq!(
            problems(&|s| s.timezone = "Europe/Warsaw; rm".into()),
            [Problem::InvalidValue]
        );
        assert!(ok(&|s| s.collation = "pl-PL".into()));
        assert_eq!(
            problems(&|s| {
                s.collation = "pl-PL".into();
                s.version = "14".into();
            }),
            [Problem::NeedsVersion("PostgreSQL 15".into())]
        );
        assert!(ok(
            &|s| s.parameters = "max_connections=200\n\n# x\nwork_mem = 8MB".into()
        ));
        assert_eq!(
            problems(&|s| s.parameters = "max_connections".into()),
            [Problem::InvalidParameter("max_connections".into())]
        );
        assert_eq!(
            problems(&|s| s.parameters = "a=\"b\"".into()),
            [Problem::InvalidParameter("a".into())]
        );
        // SQLite has none of these fields: nothing is checked.
        let mut config = AppConfig::default();
        config.engine_mut(EngineId::Sqlite).image = "NOT VALID".into();
        assert!(check(&config, EngineId::Sqlite).is_empty());
    }

    #[test]
    fn defaults_are_valid() {
        let config = AppConfig::default();
        for id in EngineId::ALL {
            assert_eq!(check(&config, id), vec![], "{id:?}");
        }
        assert!(validate_enabled(&config).is_empty());
    }

    #[test]
    fn mssql_password_policy() {
        assert!(mssql_password_ok("Test_Passw0rd!"));
        assert!(mssql_password_ok("Abcdefg1"));
        assert!(mssql_password_ok("abcdef1!"));
        assert!(!mssql_password_ok("Abc1!"), "too short");
        assert!(!mssql_password_ok("abcdefgh1"), "two categories");
        assert!(!mssql_password_ok("ABCDEFGH"), "one category");
        assert!(!mssql_password_ok(""));
    }

    #[test]
    fn weak_sa_password_is_reported() {
        let mut config = AppConfig::default();
        config.engine_mut(EngineId::MsSql).admin_password = "tester123".into();
        assert_eq!(
            check(&config, EngineId::MsSql),
            vec![Issue {
                field: Field::AdminPassword,
                problem: Problem::WeakMssqlPassword
            }]
        );
    }

    #[test]
    fn port_conflicts_between_enabled_engines() {
        let mut config = AppConfig::default();
        config.engine_mut(EngineId::MySql).port = 5432;
        let issues = check(&config, EngineId::MySql);
        assert_eq!(
            issues[0].problem,
            Problem::PortConflict(EngineId::Postgres.display_name().into())
        );
        assert_eq!(
            check(&config, EngineId::Postgres)[0].problem,
            Problem::PortConflict(EngineId::MySql.display_name().into())
        );

        config.engine_mut(EngineId::Postgres).enabled = false;
        assert!(check(&config, EngineId::MySql).is_empty());
        assert!(check(&config, EngineId::Postgres).is_empty());
    }

    #[test]
    fn disabled_interbase_does_not_conflict() {
        let mut config = AppConfig::default();
        config.engine_mut(EngineId::Firebird).port = 3051;
        assert!(check(&config, EngineId::Firebird).is_empty());
        config.engine_mut(EngineId::InterBase).enabled = true;
        assert_eq!(
            check(&config, EngineId::Firebird)[0].problem,
            Problem::PortConflict(EngineId::InterBase.display_name().into())
        );
    }

    #[test]
    fn free_port_skips_ports_of_other_databases_and_busy_ones() {
        let mut config = AppConfig::default();
        let second = config.new_database(EngineId::Postgres);
        assert_eq!(second.settings.port, 5433);
        config.databases.push(second);

        assert_eq!(free_port(&config, "postgres", 5432, |_| true), Some(5434));
        assert_eq!(
            free_port(&config, "postgres", 5432, |p| p != 5434),
            Some(5435)
        );
        // Its own port does not count as used.
        assert_eq!(free_port(&config, "postgres-2", 5432, |_| true), Some(5433));
        // InterBase (3051) is disabled by default but still keeps its port.
        assert_eq!(free_port(&config, "firebird", 3050, |_| true), Some(3052));
        assert_eq!(free_port(&config, "postgres", 5432, |_| false), None);
        assert_eq!(free_port(&config, "postgres", u16::MAX, |_| true), None);
    }

    #[test]
    fn new_databases_avoid_ports_of_other_programs() {
        let config = AppConfig::default();
        let mut db = config.new_database(EngineId::Postgres);
        avoid_busy_port(&config, &mut db, |_| true);
        assert_eq!(db.settings.port, 5433);
        avoid_busy_port(&config, &mut db, |p| p != 5433);
        assert_eq!(db.settings.port, 5434);
        // Nothing free: the port stays and Settings show the problem.
        avoid_busy_port(&config, &mut db, |_| false);
        assert_eq!(db.settings.port, 5434);
    }

    #[test]
    fn busy_ports_get_different_offers() {
        let config = AppConfig::default();
        let ids: Vec<DbId> = ["postgres", "mariadb", "mysql", "sqlite", "gone"]
            .map(DbId::from)
            .to_vec();
        let taken = |p: u16| ![3306, 3307].contains(&p);
        let busy = busy_ports(&config, &ids, |_| false, taken);
        let found: Vec<_> = busy
            .iter()
            .map(|b| (b.db.as_str(), b.port, b.offer))
            .collect();
        assert_eq!(
            found,
            [("mariadb", 3306, Some(3308)), ("mysql", 3307, Some(3309))]
        );

        // The own container holds the port.
        let busy = busy_ports(&config, &ids, |db| db.id == "mariadb", taken);
        assert_eq!(busy.len(), 1);
        assert_eq!(busy[0].db, "mysql");
    }

    #[test]
    fn busy_port_is_a_warning() {
        let config = AppConfig::default();
        let id = EngineId::Postgres;
        let db = config.first(id).unwrap();
        let issues = validate_engine(&config, db, &db.settings, |_| false);
        assert_eq!(issues.len(), 1);
        assert_eq!(issues[0].problem, Problem::PortInUse);
        assert_eq!(issues[0].severity(), Severity::Warning);
    }

    #[test]
    fn port_probe_detects_listener() {
        let listener = TcpListener::bind((Ipv4Addr::LOCALHOST, 0)).unwrap();
        let port = listener.local_addr().unwrap().port();
        assert!(!is_port_free(port));
    }

    #[test]
    fn empty_and_invalid_fields() {
        let mut config = AppConfig::default();
        let pg = config.engine_mut(EngineId::Postgres);
        pg.version = " ".into();
        pg.port = 0;
        pg.database = "test db".into();
        pg.user = String::new();
        pg.password = "a'b".into();
        let problems: Vec<_> = check(&config, EngineId::Postgres)
            .into_iter()
            .map(|i| (i.field, i.problem))
            .collect();
        assert_eq!(
            problems,
            vec![
                (Field::Version, Problem::Empty),
                (Field::Port, Problem::InvalidPort),
                (Field::Database, Problem::InvalidIdentifier),
                (Field::User, Problem::Empty),
                (Field::Password, Problem::UnsupportedCharacters),
            ]
        );
    }

    #[test]
    fn mysql_user_cannot_be_root() {
        let mut config = AppConfig::default();
        config.engine_mut(EngineId::MySql).user = "Root".into();
        assert_eq!(
            check(&config, EngineId::MySql)[0].problem,
            Problem::ReservedUser
        );
        config.engine_mut(EngineId::Postgres).user = "root".into();
        assert!(check(&config, EngineId::Postgres).is_empty());
    }

    #[test]
    fn sqlite_file_name() {
        let mut config = AppConfig::default();
        for bad in ["../x.db", ".hidden", "a/b.db", "a b.db"] {
            config.engine_mut(EngineId::Sqlite).database = bad.into();
            assert_eq!(
                check(&config, EngineId::Sqlite)[0].problem,
                Problem::InvalidFileName,
                "{bad}"
            );
        }
        config.engine_mut(EngineId::Sqlite).database = "my-test_1.sqlite".into();
        assert!(check(&config, EngineId::Sqlite).is_empty());
    }

    #[test]
    fn identifiers_and_tags() {
        assert!(is_identifier("testdb"));
        assert!(is_identifier("_x1"));
        assert!(!is_identifier("1abc"));
        assert!(!is_identifier("zażółć"));
        assert!(!is_identifier(&"a".repeat(64)));
        assert!(is_valid_tag("2022-latest"));
        assert!(is_valid_tag("17.2-alpine"));
        assert!(!is_valid_tag("-x"));
        assert!(!is_valid_tag("a:b"));
    }

    #[test]
    fn passwords_with_unsupported_characters() {
        for bad in [
            "with space",
            "quo\"te",
            "back\\slash",
            "semi;colon",
            "zażółć1A!",
        ] {
            assert_eq!(
                password_problem(bad),
                Some(Problem::UnsupportedCharacters),
                "{bad}"
            );
        }
        assert_eq!(password_problem("p@ss:w/rd$#%"), None);
    }

    #[test]
    fn memory_limit_must_fit_the_engine() {
        let mut config = AppConfig::default();
        config.engine_mut(EngineId::MsSql).memory_mb = 1024;
        assert_eq!(
            check(&config, EngineId::MsSql)[0].problem,
            Problem::MemoryTooLow(2048)
        );
        config.engine_mut(EngineId::MsSql).memory_mb = 2048;
        assert!(check(&config, EngineId::MsSql).is_empty());
        config.engine_mut(EngineId::Postgres).memory_mb = 100;
        assert_eq!(
            check(&config, EngineId::Postgres)[0].problem,
            Problem::MemoryTooLow(256)
        );
        config.engine_mut(EngineId::Postgres).memory_mb = 0;
        assert!(check(&config, EngineId::Postgres).is_empty());
    }
}
