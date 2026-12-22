use super::{defaults, url_encode, ConnectionInfo, Engine, EngineId, Field, HOST};
use crate::compose::{self, ComposeContext, Yaml};
use crate::config::{Database, EngineSettings};
use crate::paths::AppPaths;

pub struct MongoDb;

impl Engine for MongoDb {
    fn id(&self) -> EngineId {
        EngineId::MongoDb
    }

    fn default_settings(&self) -> EngineSettings {
        EngineSettings {
            enabled: true,
            version: "8.0".into(),
            port: 27017,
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
            Field::Parameters,
        ]
    }

    fn version_suggestions(&self) -> &'static [&'static str] {
        &["9.0", "8.0", "7.0", "6.0"]
    }

    // 6.0 ended in July 2025.
    fn eol_versions(&self) -> &'static [&'static str] {
        &["6.0"]
    }

    fn repository(&self) -> &'static str {
        "mongo"
    }

    fn parameters_example(&self) -> &'static str {
        "wiredTigerCacheSizeGB=1"
    }

    fn server_args(&self, s: &EngineSettings) -> Vec<String> {
        super::dash_parameters(s)
    }

    fn services(&self, db: &Database, ctx: &ComposeContext<'_>) -> Vec<(String, Yaml)> {
        let s = &db.settings;
        // Seed and the user's scripts, see `compose::write_files`. The image
        // runs the `.js` files with mongosh in MONGO_INITDB_DATABASE.
        let volumes = vec![
            compose::volume(&db.volumes()[0], "/data/db"),
            compose::volume(&db.volumes()[1], "/data/configdb"),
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
                    ("MONGO_INITDB_DATABASE", s.database.as_str()),
                    ("MONGO_INITDB_ROOT_USERNAME", s.user.as_str()),
                    ("MONGO_INITDB_ROOT_PASSWORD", s.password.as_str()),
                ]),
            )
            .with("ports", compose::ports(s, 27017))
            .with("volumes", Yaml::Seq(volumes))
            .with(
                "healthcheck",
                // While the init scripts run, the image's temporary server
                // listens on 127.0.0.1 only; asking through the container's
                // own address waits for the final server.
                compose::healthcheck(
                    "mongosh --quiet --host \"$$HOSTNAME\" --eval \"db.adminCommand('ping').ok\" | grep -q 1",
                    3,
                    40,
                    5,
                ),
            );
        vec![(db.id.clone(), service)]
    }

    fn volume_suffixes(&self) -> &'static [&'static str] {
        &["data", "config"]
    }

    fn uses_initdb_dir(&self) -> bool {
        true
    }

    fn script_extension(&self) -> &'static str {
        "js"
    }

    fn run_scripts_args(&self, db: &Database) -> Option<Vec<String>> {
        let run = "mongosh --quiet -u \"$MONGO_INITDB_ROOT_USERNAME\" \
                   --password=\"$MONGO_INITDB_ROOT_PASSWORD\" --authenticationDatabase admin \
                   \"$MONGO_INITDB_DATABASE\" --file \"$f\"";
        Some(super::exec_args(
            db.service(),
            super::scripts_loop("/docker-entrypoint-initdb.d/20-*.js", run),
        ))
    }

    fn seed_sql(&self) -> Option<&'static str> {
        Some(include_str!("../../assets/seed/mongodb.js"))
    }

    fn console_args(&self, db: &Database) -> Option<Vec<String>> {
        let s = &db.settings;
        Some(super::console_exec(
            db.service(),
            &[],
            &[
                "mongosh",
                "-u",
                &s.user,
                // Joined, as a password may start with a dash.
                &format!("--password={}", s.password),
                "--authenticationDatabase",
                "admin",
                &s.database,
            ],
        ))
    }

    fn connection(&self, db: &Database, _paths: &AppPaths) -> ConnectionInfo {
        let s = &db.settings;
        // The user is created in `admin`, so clients authenticate there.
        let uri = format!(
            "mongodb://{}:{}@{HOST}:{}/{}?authSource=admin",
            url_encode(&s.user),
            url_encode(&s.password),
            s.port,
            url_encode(&s.database)
        );
        ConnectionInfo::server(s, s.database.clone(), &s.user, &s.password)
            .with("URI", uri.clone())
            .with("mongosh", format!("mongosh \"{uri}\""))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn connection_strings() {
        let mut db = Database::first(EngineId::MongoDb);
        db.settings.password = "p@ss:w/rd".into();
        let info = MongoDb.connection(&db, &AppPaths::new("/x"));
        assert_eq!(info.port, Some(27017));
        assert_eq!(
            info.strings[0].1,
            "mongodb://tester:p%40ss%3Aw%2Frd@localhost:27017/testdb?authSource=admin"
        );
    }

    #[test]
    fn run_now_runs_the_js_copies() {
        let db = Database::first(EngineId::MongoDb);
        let args = MongoDb.run_scripts_args(&db).unwrap();
        assert_eq!(args[2], "mongodb");
        assert!(args[5].contains("for f in /docker-entrypoint-initdb.d/20-*.js; do"));
        assert!(args[5].contains("--authenticationDatabase admin"));
    }

    #[test]
    fn a_password_with_a_dash_is_not_read_as_an_option() {
        let mut db = Database::first(EngineId::MongoDb);
        db.settings.password = "-secret".into();
        let console = MongoDb.console_args(&db).unwrap();
        assert!(console.contains(&"--password=-secret".to_owned()));
        let scripts = MongoDb.run_scripts_args(&db).unwrap();
        assert!(scripts[5].contains("--password=\"$MONGO_INITDB_ROOT_PASSWORD\""));
    }
}
