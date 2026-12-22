//! Logical dumps: a database written to a file by its own tools (`pg_dump`,
//! `mysqldump`, `BACKUP DATABASE`, `gbak`, `sqlite3 .dump`, `mongodump`) and
//! such files, or plain scripts, read back into a database.
//!
//! Unlike snapshots (copies of the data volume, tied to one version), a dump
//! can be read by newer versions of the engine and sent to someone else.
//! "Upgrade with data" is a dump of the old version read into the new one.
//!
//! Files travel with `docker compose cp`; the scripts run with `docker compose
//! exec` in the server container and wait until the server answers, so they
//! also work right after a start.

use std::path::Path;

use crate::config::Database;
use crate::docker::compose_args;
use crate::engines::{firebird, EngineId};
use crate::paths::AppPaths;
use crate::snapshots::{bind, helper};

/// Where a dump is written inside the container.
const DUMP: &str = "/tmp/dbdock-dump";
/// Prefix of an imported file inside the container (the extension follows).
const IMPORT: &str = "/tmp/dbdock-import";
/// The server answers within this many checks, two seconds apart.
const WAIT_CHECKS: u32 = 90;

/// Extension of the dumps DBDock writes for `engine`, if it can.
pub fn dump_extension(engine: EngineId) -> Option<&'static str> {
    match engine {
        EngineId::Postgres | EngineId::MariaDb | EngineId::MySql | EngineId::Sqlite => Some("sql"),
        EngineId::MsSql => Some("bak"),
        EngineId::Firebird => Some("fbk"),
        EngineId::MongoDb => Some("gz"),
        EngineId::InterBase | EngineId::Redis => None,
    }
}

/// `shop-2026-11-30_10-00-00.sql` (`.archive.gz` for MongoDB).
pub fn dump_file_name(db: &Database, stamp: &str) -> Option<String> {
    let extension = match db.engine {
        EngineId::MongoDb => "archive.gz",
        engine => dump_extension(engine)?,
    };
    Some(format!("{}-{stamp}.{extension}", db.id))
}

/// Extensions of the files that can be read into a database of `engine`.
pub fn import_extensions(engine: EngineId) -> &'static [&'static str] {
    match engine {
        EngineId::Postgres => &["sql", "dump", "backup"],
        EngineId::MariaDb | EngineId::MySql | EngineId::Sqlite => &["sql"],
        EngineId::MsSql => &["sql", "bak"],
        EngineId::Firebird => &["sql", "fbk", "gbk"],
        EngineId::MongoDb => &["js", "gz", "archive"],
        EngineId::InterBase | EngineId::Redis => &[],
    }
}

/// Lower-case extension of `file`.
fn extension(file: &Path) -> String {
    file.extension()
        .and_then(|e| e.to_str())
        .unwrap_or_default()
        .to_ascii_lowercase()
}

/// True if `file` can be read into a database of `engine`.
pub fn accepts(engine: EngineId, file: &Path) -> bool {
    import_extensions(engine).contains(&extension(file).as_str())
}

/// True if the file replaces the whole database when read (a backup, an
/// archive), so the "clean first" choice does not apply.
pub fn replaces_everything(engine: EngineId, file: &Path) -> bool {
    matches!(
        (engine, extension(file).as_str()),
        (EngineId::MsSql, "bak") | (EngineId::Firebird, "fbk" | "gbk")
    )
}

/// Bytes read from the start of a dump to find its extensions: they are
/// created before any table, in plain and in custom-format dumps.
const EXTENSIONS_SCAN: u64 = 8 * 1024 * 1024;

/// Extensions a PostgreSQL dump creates (`CREATE EXTENSION [IF NOT EXISTS]
/// name`), lower-case, from the start of `file`.
pub fn dump_extensions(file: &Path) -> Vec<String> {
    use std::io::Read;
    let mut bytes = Vec::new();
    let Ok(f) = std::fs::File::open(file) else {
        return Vec::new();
    };
    if f.take(EXTENSIONS_SCAN).read_to_end(&mut bytes).is_err() {
        return Vec::new();
    }
    extensions_in(&String::from_utf8_lossy(&bytes))
}

fn extensions_in(text: &str) -> Vec<String> {
    const CREATE: &str = "CREATE EXTENSION ";
    let mut found: Vec<String> = Vec::new();
    for (start, _) in text.match_indices(CREATE) {
        let rest = &text[start + CREATE.len()..];
        let rest = rest.strip_prefix("IF NOT EXISTS ").unwrap_or(rest);
        let name: String = match rest.strip_prefix('"') {
            Some(quoted) => quoted.chars().take_while(|&c| c != '"').collect(),
            None => rest
                .chars()
                .take_while(|c| c.is_ascii_alphanumeric() || *c == '_' || *c == '-')
                .collect(),
        };
        let name = name.to_ascii_lowercase();
        if !name.is_empty() && !found.contains(&name) {
            found.push(name);
        }
    }
    found
}

/// The image variant one of `extensions` needs, if `db` uses another image:
/// the dump would fail at `CREATE EXTENSION`. An image typed in by the user
/// may have any extension, so it is never blocked.
pub fn missing_variant(
    db: &Database,
    extensions: &[String],
) -> Option<&'static crate::engines::Variant> {
    let engine = db.engine.engine();
    let custom = !db.settings.image.trim().is_empty() && engine.variant(&db.settings).is_none();
    if custom {
        return None;
    }
    let current = engine.image_repository(&db.settings);
    engine.variants().iter().find(|variant| {
        variant.repository != current
            && extensions
                .iter()
                .any(|e| variant.extensions.contains(&e.as_str()))
    })
}

/// Shell lines that repeat `check` until it succeeds (the server answers).
fn wait_for(check: &str) -> String {
    format!(
        "i=0\n\
         until {check} > /dev/null 2>&1; do\n  \
           i=$((i+1))\n  \
           if [ $i -gt {WAIT_CHECKS} ]; then echo 'DBDock: the database does not answer' >&2; exit 1; fi\n  \
           sleep 2\n\
         done\n"
    )
}

/// MySQL and MariaDB: client, dump tool and the root password variable.
fn mysql_tools(engine: EngineId) -> (&'static str, &'static str, &'static str) {
    if engine == EngineId::MariaDb {
        // MariaDB 11 has only the `mariadb-*` names.
        (
            "mariadb",
            "$(command -v mariadb-dump || command -v mysqldump)",
            "MARIADB_ROOT_PASSWORD",
        )
    } else {
        ("mysql", "mysqldump", "MYSQL_ROOT_PASSWORD")
    }
}

const SQLCMD: &str =
    "/opt/mssql-tools18/bin/sqlcmd -C -S localhost -U sa -P \"$MSSQL_SA_PASSWORD\"";
const MONGO_AUTH: &str = "--host \"$HOSTNAME\" -u \"$MONGO_INITDB_ROOT_USERNAME\" \
                          --password=\"$MONGO_INITDB_ROOT_PASSWORD\" --authenticationDatabase admin";
const FB_BIN: &str = "/opt/firebird/bin";

/// Script that waits for the server and writes the dump to [`DUMP`].
/// Names come from validated settings (plain identifiers), passwords from
/// the container environment.
fn export_script(db: &Database) -> Option<String> {
    let s = &db.settings;
    let name = &s.database;
    let script = match db.engine {
        EngineId::Postgres => format!(
            "{}pg_dump -U \"$POSTGRES_USER\" -d \"$POSTGRES_DB\" --no-owner --no-privileges -f {DUMP}\n",
            wait_for("pg_isready -h 127.0.0.1 -U \"$POSTGRES_USER\" -d \"$POSTGRES_DB\"")
        ),
        EngineId::MariaDb | EngineId::MySql => {
            let (client, dump, password) = mysql_tools(db.engine);
            format!(
                "export MYSQL_PWD=\"${password}\"\n{}{dump} -uroot --single-transaction --routines \
                 --triggers --events --no-tablespaces {name} > {DUMP}\n",
                wait_for(&format!("{client} -uroot -h127.0.0.1 -e 'SELECT 1'"))
            )
        }
        EngineId::MsSql => format!(
            "{}{SQLCMD} -b -Q \"BACKUP DATABASE [{name}] TO DISK = N'{DUMP}' WITH INIT, COPY_ONLY\"\n",
            wait_for(&format!("{SQLCMD} -d {name} -Q 'SELECT 1'"))
        ),
        EngineId::Firebird => {
            let path = firebird::database_path(s);
            format!(
                "{}{FB_BIN}/gbak -b -user SYSDBA -password \"$FIREBIRD_ROOT_PASSWORD\" localhost:{path} {DUMP}\n",
                wait_for(&firebird_check(&path))
            )
        }
        EngineId::MongoDb => format!(
            "{}mongodump --quiet {MONGO_AUTH} --db {name} --archive={DUMP} --gzip\n",
            wait_for(&format!("mongosh --quiet {MONGO_AUTH} --eval 'db.runCommand({{ping: 1}}).ok'"))
        ),
        EngineId::Sqlite | EngineId::InterBase | EngineId::Redis => return None,
    };
    Some(format!("set -e\nrm -f {DUMP}\n{script}"))
}

fn firebird_check(path: &str) -> String {
    format!(
        "echo 'SELECT 1 FROM RDB$DATABASE;' | {FB_BIN}/isql -b -q -user SYSDBA \
         -password \"$FIREBIRD_ROOT_PASSWORD\" localhost:{path}"
    )
}

/// Script that waits for the server and reads `file` (copied to `target`).
/// With `clean` the database is emptied first, so a full dump does not
/// collide with the sample data.
fn import_script(db: &Database, ext: &str, target: &str, clean: bool) -> Option<String> {
    let s = &db.settings;
    let name = &s.database;
    let body = match db.engine {
        EngineId::Postgres => {
            let wait =
                wait_for("pg_isready -h 127.0.0.1 -U \"$POSTGRES_USER\" -d \"$POSTGRES_DB\"");
            let clean = if clean {
                "psql -v ON_ERROR_STOP=1 -q -U \"$POSTGRES_USER\" -d postgres \
                 -c \"DROP DATABASE IF EXISTS \\\"$POSTGRES_DB\\\" WITH (FORCE)\" \
                 -c \"CREATE DATABASE \\\"$POSTGRES_DB\\\"\"\n"
            } else {
                ""
            };
            // Custom-format dumps start with PGDMP and need pg_restore.
            format!(
                "{wait}{clean}if [ \"$(head -c 5 {target})\" = PGDMP ]; then\n  \
                   pg_restore -U \"$POSTGRES_USER\" -d \"$POSTGRES_DB\" --no-owner --no-privileges --exit-on-error {target}\n\
                 else\n  \
                   psql -v ON_ERROR_STOP=1 -q -o /dev/null -U \"$POSTGRES_USER\" -d \"$POSTGRES_DB\" -f {target}\n\
                 fi\n"
            )
        }
        EngineId::MariaDb | EngineId::MySql => {
            let (client, _, password) = mysql_tools(db.engine);
            let wait = wait_for(&format!("{client} -uroot -h127.0.0.1 -e 'SELECT 1'"));
            let clean = if clean {
                format!(
                    "{client} -uroot -e 'DROP DATABASE IF EXISTS `{name}`; CREATE DATABASE `{name}`'\n"
                )
            } else {
                String::new()
            };
            format!(
                "export MYSQL_PWD=\"${password}\"\n{wait}{clean}{client} -uroot {name} < {target}\n"
            )
        }
        EngineId::MsSql if ext == "bak" => {
            let user = &s.user;
            // The logical file names of the backup decide the MOVE clauses;
            // the first data file gets .mdf, logs .ldf.
            format!(
                "{wait}{SQLCMD} -h -1 -W -s '|' -Q \"SET NOCOUNT ON; RESTORE FILELISTONLY FROM DISK = N'{target}'\" > /tmp/dbdock-files\n\
                 moves=$(awk -F'|' -v db={name} 'NF > 2 {{ n++; ext = ($3 == \"L\") ? \"ldf\" : (n == 1 ? \"mdf\" : \"ndf\"); \
                 printf \", MOVE N'\\''%s'\\'' TO N'\\''/var/opt/mssql/data/%s_%d.%s'\\''\", $1, db, n, ext }}' /tmp/dbdock-files)\n\
                 rm -f /tmp/dbdock-files\n\
                 {SQLCMD} -b -Q \"IF DB_ID(N'{name}') IS NOT NULL ALTER DATABASE [{name}] SET SINGLE_USER WITH ROLLBACK IMMEDIATE; \
                 RESTORE DATABASE [{name}] FROM DISK = N'{target}' WITH REPLACE$moves; ALTER DATABASE [{name}] SET MULTI_USER\"\n\
                 {SQLCMD} -d {name} -Q \"IF EXISTS (SELECT 1 FROM sys.database_principals WHERE name = N'{user}') \
                 ALTER USER [{user}] WITH LOGIN = [{user}] ELSE CREATE USER [{user}] FOR LOGIN [{user}]; \
                 ALTER ROLE db_owner ADD MEMBER [{user}]\" || true\n",
                wait = wait_for(&format!("{SQLCMD} -Q 'SELECT 1'"))
            )
        }
        EngineId::MsSql => format!(
            "{}{SQLCMD} -b -d {name} -i {target}\n",
            wait_for(&format!("{SQLCMD} -d {name} -Q 'SELECT 1'"))
        ),
        EngineId::Firebird => {
            let path = firebird::database_path(s);
            let pass = "-user SYSDBA -password \"$FIREBIRD_ROOT_PASSWORD\"";
            let run = if matches!(ext, "fbk" | "gbk") {
                // The one who restores owns the database, and only the owner
                // may create tables: so the user, as when the image created
                // it. Into a new file first, as a failed `gbak -rep` leaves
                // no database at all.
                format!(
                    "new={path}.restore\n\
                     rm -f \"$new\"\n\
                     {FB_BIN}/gbak -c -user \"$FIREBIRD_USER\" -password \"$FIREBIRD_PASSWORD\" \
                     -role 'RDB$ADMIN' {target} \"localhost:$new\"\n\
                     {FB_BIN}/gfix -shut full -force 0 {pass} localhost:{path}\n\
                     mv \"$new\" {path}\n"
                )
            } else {
                format!("{FB_BIN}/isql -b -q {pass} -i {target} localhost:{path}\n")
            };
            format!("{}{run}", wait_for(&firebird_check(&path)))
        }
        EngineId::MongoDb => {
            let wait = wait_for(&format!(
                "mongosh --quiet {MONGO_AUTH} --eval 'db.runCommand({{ping: 1}}).ok'"
            ));
            let clean = if clean {
                format!(
                    "mongosh --quiet {MONGO_AUTH} {name} --eval 'db.dropDatabase()' > /dev/null\n"
                )
            } else {
                String::new()
            };
            let run = if ext == "js" {
                format!("mongosh --quiet {MONGO_AUTH} {name} --file {target}\n")
            } else {
                // Archives written with --gzip start with 1f 8b. The
                // collections land in this card's database, whatever
                // database they were dumped from.
                format!(
                    "gz=\n\
                     if [ \"$(head -c 2 {target} | od -An -tx1 | tr -d ' \\n')\" = 1f8b ]; then gz=--gzip; fi\n\
                     mongorestore --quiet {MONGO_AUTH} $gz --archive={target} --drop \
                     --nsFrom '$db$.$coll$' --nsTo '{name}.$coll$'\n"
                )
            };
            format!("{wait}{clean}{run}")
        }
        EngineId::Sqlite | EngineId::InterBase | EngineId::Redis => return None,
    };
    // The copy belongs to root; a server that runs as another user (SQL
    // Server) cannot delete it, which must not fail the import.
    Some(format!(
        "set -e\ntrap 'rm -f {target} 2> /dev/null || true' EXIT\n{body}"
    ))
}

fn exec(service: &str, script: String) -> Vec<String> {
    ["exec", "-T", service, "sh", "-c"]
        .map(str::to_owned)
        .into_iter()
        .chain([script])
        .collect()
}

/// Docker invocations that write a dump of `db` to `target` on this
/// computer, through `compose_file`. The server has to run (it is waited
/// for); SQLite needs its file.
pub fn export_commands(
    paths: &AppPaths,
    compose_file: &Path,
    db: &Database,
    target: &Path,
) -> Option<Vec<Vec<String>>> {
    if db.engine == EngineId::Sqlite {
        let dir = target.parent()?;
        let file = target.file_name()?.to_str()?;
        return Some(vec![helper(
            &[
                bind(&paths.sqlite_dir(&db.id), "/data", true),
                bind(dir, "/out", false),
            ],
            &[("DB", &db.settings.database), ("OUT", file)],
            "apk add --no-cache sqlite > /dev/null; sqlite3 \"/data/$DB\" .dump > \"/out/$OUT\"",
        )]);
    }
    let script = export_script(db)?;
    let service = db.service();
    let target = target.to_string_lossy();
    let args = |a: &[&str]| compose_args(compose_file, a);
    Some(vec![
        args(
            &exec(service, script)
                .iter()
                .map(String::as_str)
                .collect::<Vec<_>>(),
        ),
        args(&["cp", &format!("{service}:{DUMP}"), &target]),
        args(&["exec", "-T", service, "rm", "-f", DUMP]),
    ])
}

/// Docker invocations that read `file` into `db` through `compose_file`.
/// With `clean` the database is emptied first (where that applies).
pub fn import_commands(
    paths: &AppPaths,
    compose_file: &Path,
    db: &Database,
    file: &Path,
    clean: bool,
    owner: Option<(u32, u32)>,
) -> Option<Vec<Vec<String>>> {
    let ext = extension(file);
    if !accepts(db.engine, file) {
        return None;
    }
    if db.engine == EngineId::Sqlite {
        let dir = file.parent()?;
        let name = file.file_name()?.to_str()?;
        let clean = if clean { "rm -f \"/data/$DB\"; " } else { "" };
        let chown = owner
            .map(|(uid, gid)| format!("; chown {uid}:{gid} \"/data/$DB\""))
            .unwrap_or_default();
        return Some(vec![helper(
            &[
                bind(&paths.sqlite_dir(&db.id), "/data", false),
                bind(dir, "/in", true),
            ],
            &[("DB", &db.settings.database), ("IN", name)],
            &format!(
                "apk add --no-cache sqlite > /dev/null; {clean}sqlite3 -bail \"/data/$DB\" < \"/in/$IN\"{chown}"
            ),
        )]);
    }
    let target = format!("{IMPORT}.{ext}");
    let script = import_script(db, &ext, &target, clean)?;
    let service = db.service();
    let args = |a: &[&str]| compose_args(compose_file, a);
    Some(vec![
        args(&[
            "cp",
            &file.to_string_lossy(),
            &format!("{service}:{target}"),
        ]),
        args(
            &exec(service, script)
                .iter()
                .map(String::as_str)
                .collect::<Vec<_>>(),
        ),
    ])
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::PathBuf;

    fn joined(commands: &[Vec<String>]) -> Vec<String> {
        commands.iter().map(|c| c.join(" ")).collect()
    }

    #[test]
    fn dumps_need_the_image_of_their_extensions() {
        let text = "-- Name: postgis; Type: EXTENSION\n\
            CREATE EXTENSION IF NOT EXISTS postgis WITH SCHEMA public;\n\
            CREATE EXTENSION \"uuid-ossp\";\nCREATE EXTENSION pg_trgm;\n\
            CREATE EXTENSION IF NOT EXISTS postgis WITH SCHEMA public;\n";
        let extensions = extensions_in(text);
        assert_eq!(extensions, ["postgis", "uuid-ossp", "pg_trgm"]);

        let mut db = Database::first(EngineId::Postgres);
        assert_eq!(missing_variant(&db, &extensions).unwrap().label, "PostGIS");
        db.settings.image = "pgvector/pgvector".into();
        assert_eq!(missing_variant(&db, &extensions).unwrap().label, "PostGIS");
        db.settings.image = "postgis/postgis".into();
        assert!(missing_variant(&db, &extensions).is_none());
        // Extensions of the official image, and images typed in, pass.
        db.settings.image.clear();
        assert!(missing_variant(&db, &extensions_in("CREATE EXTENSION pg_trgm;")).is_none());
        db.settings.image = "example/postgres".into();
        assert!(missing_variant(&db, &extensions).is_none());
        // Read from a file.
        let dir = tempfile::tempdir().unwrap();
        let file = dir.path().join("x.sql");
        std::fs::write(&file, text).unwrap();
        assert_eq!(dump_extensions(&file).len(), 3);
        assert!(dump_extensions(&dir.path().join("none.sql")).is_empty());
    }

    #[test]
    fn extensions_per_engine() {
        assert!(accepts(EngineId::Postgres, Path::new("x/shop.SQL")));
        assert!(accepts(EngineId::Postgres, Path::new("shop.dump")));
        assert!(!accepts(EngineId::MySql, Path::new("shop.bak")));
        assert!(accepts(EngineId::MsSql, Path::new("shop.bak")));
        assert!(accepts(EngineId::MongoDb, Path::new("shop.archive.gz")));
        assert!(!accepts(EngineId::Redis, Path::new("dump.rdb")));
        assert!(replaces_everything(EngineId::Firebird, Path::new("a.fbk")));
        assert!(!replaces_everything(EngineId::Firebird, Path::new("a.sql")));
        let db = Database::first(EngineId::MongoDb);
        assert_eq!(
            dump_file_name(&db, "2026-11-30_10-00-00").unwrap(),
            "mongodb-2026-11-30_10-00-00.archive.gz"
        );
        assert!(dump_file_name(&Database::first(EngineId::Redis), "x").is_none());
    }

    #[test]
    fn postgres_export_waits_dumps_and_copies_out() {
        let paths = AppPaths::new("/x");
        let db = Database::new(EngineId::Postgres, "postgres-2", "Shop");
        let commands = export_commands(
            &paths,
            Path::new("/x/docker-compose.yml"),
            &db,
            Path::new("/home/u/shop.sql"),
        )
        .unwrap();
        let lines = joined(&commands);
        assert_eq!(lines.len(), 3);
        assert!(lines[0].contains("exec -T postgres-2 sh -c set -e"));
        assert!(lines[0].contains("until pg_isready"));
        assert!(lines[0].contains("pg_dump -U \"$POSTGRES_USER\""));
        assert!(lines[1].ends_with("cp postgres-2:/tmp/dbdock-dump /home/u/shop.sql"));
        assert!(lines[2].ends_with("exec -T postgres-2 rm -f /tmp/dbdock-dump"));
    }

    #[test]
    fn import_copies_in_and_runs_the_right_tool() {
        let paths = AppPaths::new("/x");
        let file = Path::new("/home/u/shop.bak");
        let db = Database::first(EngineId::MsSql);
        let lines =
            joined(&import_commands(&paths, Path::new("/c.yml"), &db, file, true, None).unwrap());
        assert!(lines[0].ends_with("cp /home/u/shop.bak mssql:/tmp/dbdock-import.bak"));
        assert!(lines[1].contains("RESTORE FILELISTONLY"));
        assert!(lines[1].contains("RESTORE DATABASE [testdb]"));
        assert!(lines[1].contains("trap 'rm -f /tmp/dbdock-import.bak 2> /dev/null || true' EXIT"));

        let mysql = Database::first(EngineId::MariaDb);
        let lines = joined(
            &import_commands(
                &paths,
                Path::new("/c.yml"),
                &mysql,
                Path::new("a.sql"),
                true,
                None,
            )
            .unwrap(),
        );
        assert!(lines[1].contains("export MYSQL_PWD=\"$MARIADB_ROOT_PASSWORD\""));
        assert!(lines[1].contains("DROP DATABASE IF EXISTS `testdb`"));
        assert!(lines[1].contains("mariadb -uroot testdb < /tmp/dbdock-import.sql"));
        // Not accepted: nothing to run.
        assert!(import_commands(
            &paths,
            Path::new("/c.yml"),
            &mysql,
            Path::new("a.bak"),
            true,
            None
        )
        .is_none());
    }

    #[test]
    fn a_firebird_backup_is_restored_by_the_user_into_a_new_file() {
        let db = Database::first(EngineId::Firebird);
        let script = import_script(&db, "fbk", "/tmp/x.fbk", true).unwrap();
        // The user has to own the database to create tables in it.
        let restore = script
            .lines()
            .find(|l| l.contains("/gbak -c "))
            .expect("a restore that does not replace the database");
        assert!(restore.contains("-user \"$FIREBIRD_USER\""));
        assert!(restore.contains("-role 'RDB$ADMIN'"));
        assert!(!script.contains("-rep"));
        let line = |text: &str| script.find(text).unwrap();
        assert!(line("/gbak -c ") < line("/gfix -shut") && line("/gfix -shut") < line("mv "));
    }

    #[test]
    fn sqlite_uses_a_helper_container() {
        let paths = AppPaths::new("/x");
        let db = Database::first(EngineId::Sqlite);
        let out = PathBuf::from("/home/u/test.sql");
        let lines = joined(&export_commands(&paths, Path::new("/c.yml"), &db, &out).unwrap());
        assert_eq!(lines.len(), 1);
        assert!(lines[0].starts_with("run --rm --mount type=bind,source="));
        assert!(lines[0].contains("sqlite,target=/data,readonly"));
        assert!(lines[0].contains("sqlite3 \"/data/$DB\" .dump > \"/out/$OUT\""));
        let lines = joined(
            &import_commands(
                &paths,
                Path::new("/c.yml"),
                &db,
                &out,
                false,
                Some((1000, 1000)),
            )
            .unwrap(),
        );
        assert!(lines[0].contains("sqlite3 -bail \"/data/$DB\" < \"/in/$IN\"; chown 1000:1000"));
        assert!(!lines[0].contains("rm -f \"/data/$DB\""));
    }
}

/// Writes the export and import scripts of every engine to the folder in
/// `DBDOCK_SCRIPTS_OUT`, for trying them against real containers by hand.
#[cfg(test)]
#[test]
#[ignore = "writes files for a manual Docker check"]
fn write_scripts_for_manual_check() {
    let Some(out) = std::env::var_os("DBDOCK_SCRIPTS_OUT") else {
        return;
    };
    let out = std::path::PathBuf::from(out);
    std::fs::create_dir_all(&out).unwrap();
    for engine in EngineId::ALL {
        let db = Database::first(engine);
        if let Some(script) = export_script(&db) {
            std::fs::write(out.join(format!("{}-export.sh", engine.key())), script).unwrap();
        }
        for &ext in import_extensions(engine) {
            let target = format!("{IMPORT}.{ext}");
            if let Some(script) = import_script(&db, ext, &target, true) {
                std::fs::write(
                    out.join(format!("{}-import-{ext}.sh", engine.key())),
                    script,
                )
                .unwrap();
            }
        }
    }
}

/// `docker compose up -d` of the services of `db` (the progress as JSON,
/// like every start). Dumps need the server; a running one stays as it is.
pub fn up_command(compose_file: &Path, db: &Database) -> Vec<String> {
    let mut args = vec![crate::docker::worker::PROGRESS, "json", "up", "-d"];
    let services = db.services();
    args.extend(services.iter().map(String::as_str));
    compose_args(compose_file, &args)
}

/// Docker invocations that move the data of `old` to `new` (the same
/// database after its version changed): a snapshot of the old data first if
/// one is given, a dump by the old version (run from `previous_file`, the
/// compose file of the old settings) to `dump`, the old containers and data
/// volumes removed, the new version started from the current compose file
/// and the dump read into it.
pub fn upgrade_commands(
    paths: &AppPaths,
    previous_file: &Path,
    old: &Database,
    new: &Database,
    dump: &Path,
    snapshot: Option<&crate::snapshots::Snapshot>,
    owner: Option<(u32, u32)>,
) -> Option<Vec<Vec<String>>> {
    let services = old.services();
    let previous = |verb: &[&str]| {
        let mut args = verb.to_vec();
        args.extend(services.iter().map(String::as_str));
        compose_args(previous_file, &args)
    };
    let mut commands = Vec::new();
    if let Some(snapshot) = snapshot {
        commands.push(previous(&["stop"]));
        commands.extend(crate::snapshots::save_commands(
            paths, old, snapshot, false, false, owner,
        ));
    }
    commands.push(up_command(previous_file, old));
    commands.extend(export_commands(paths, previous_file, old, dump)?);
    // As "Reset data": the containers and data volumes of the old version.
    commands.push(previous(&["rm", "--stop", "--force", "--volumes"]));
    let volumes: Vec<String> = old
        .volumes()
        .iter()
        .map(|v| format!("{}_{v}", crate::compose::PROJECT))
        .collect();
    if !volumes.is_empty() {
        let mut args = vec!["volume".to_owned(), "rm".to_owned(), "--force".to_owned()];
        args.extend(volumes);
        commands.push(args);
    }
    let compose = paths.compose_file();
    commands.push(up_command(&compose, new));
    commands.extend(import_commands(paths, &compose, new, dump, true, owner)?);
    Some(commands)
}

/// Writes the compose files and the upgrade commands of a PostgreSQL 13 to
/// 17 move into `DBDOCK_UPGRADE_DIR`, one JSON array per line, for running
/// them by hand against a test project. `DBDOCK_UPGRADE_IMAGE`,
/// `DBDOCK_UPGRADE_FROM` and `DBDOCK_UPGRADE_TO` pick another image and
/// versions (`postgis/postgis`, `17-3.7`, `18-3.7`), `DBDOCK_UPGRADE_TO_IMAGE`
/// another image for the new version (empty for the official one).
#[cfg(test)]
#[test]
#[ignore = "writes files for a manual Docker check"]
fn write_upgrade_for_manual_check() {
    let Some(dir) = std::env::var_os("DBDOCK_UPGRADE_DIR") else {
        return;
    };
    let env = |name: &str, default: &str| std::env::var(name).unwrap_or_else(|_| default.into());
    let (image, from, to) = (
        env("DBDOCK_UPGRADE_IMAGE", ""),
        env("DBDOCK_UPGRADE_FROM", "13"),
        env("DBDOCK_UPGRADE_TO", "17"),
    );
    let paths = AppPaths::new(dir);
    let ctx = crate::compose::ComposeContext {
        paths: &paths,
        owner: None,
    };
    let mut config = crate::config::AppConfig::default();
    config
        .databases
        .retain(|db| db.engine == EngineId::Postgres);
    let db = &mut config.databases[0];
    db.settings.port = 15432;
    db.settings.image = image.clone();
    db.settings.version = from.clone();
    let old = db.clone();
    let previous = paths.base().join("docker-compose.previous.yml");
    crate::compose::write_files(&config, &ctx).unwrap();
    std::fs::rename(paths.compose_file(), &previous).unwrap();
    config.databases[0].settings.version = to;
    if let Ok(image) = std::env::var("DBDOCK_UPGRADE_TO_IMAGE") {
        config.databases[0].settings.image = image;
    }
    let new = config.databases[0].clone();
    crate::compose::write_files(&config, &ctx).unwrap();
    let snapshot = crate::snapshots::prepare(&paths, &old, &from, &image, true).unwrap();
    let dump = paths.base().join("dumps").join("upgrade.sql");
    std::fs::create_dir_all(dump.parent().unwrap()).unwrap();
    let commands =
        upgrade_commands(&paths, &previous, &old, &new, &dump, Some(&snapshot), None).unwrap();
    let lines: Vec<String> = commands
        .iter()
        .map(|c| serde_json::to_string(c).unwrap())
        .collect();
    std::fs::write(paths.base().join("commands.jsonl"), lines.join("\n")).unwrap();
}
