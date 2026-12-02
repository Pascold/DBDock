use super::{defaults, url_encode, ConnectionInfo, Engine, EngineId, Field, HOST};
use crate::compose::{self, ComposeContext, Yaml};
use crate::config::{Database, EngineSettings};
use crate::paths::AppPaths;

pub struct Redis;

/// The account a password-only client logs in as (Redis 6+ ACL).
const USER: &str = "default";

impl Engine for Redis {
    fn id(&self) -> EngineId {
        EngineId::Redis
    }

    fn default_settings(&self) -> EngineSettings {
        EngineSettings {
            enabled: true,
            version: "8.2".into(),
            port: 6379,
            database: String::new(),
            user: String::new(),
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
            Field::Password,
            Field::Seed,
            Field::LanAccess,
            Field::Memory,
            Field::Autostart,
            Field::Parameters,
        ]
    }

    fn version_suggestions(&self) -> &'static [&'static str] {
        &["8.4", "8.2", "7.4", "7.2", "6.2"]
    }

    fn repository(&self) -> &'static str {
        "redis"
    }

    fn parameters_example(&self) -> &'static str {
        "maxmemory=256mb"
    }

    fn services(&self, db: &Database, ctx: &ComposeContext<'_>) -> Vec<(String, Yaml)> {
        let s = &db.settings;
        let mut volumes = vec![compose::volume(&db.volumes()[0], "/data")];
        if s.seed {
            volumes.push(compose::bind(
                &ctx.paths.seed_file(EngineId::Redis),
                SEED,
                true,
            ));
        }
        let service = compose::service(self.image(s))
            .with(
                "command",
                Yaml::strings(
                    [
                        "sh".to_owned(),
                        "-c".to_owned(),
                        start_script(s.seed),
                        "redis".to_owned(),
                    ]
                    .into_iter()
                    .chain(server_parameters(s).iter().map(|a| compose::escape(a))),
                ),
            )
            // redis-cli reads the password from REDISCLI_AUTH: the health
            // check and `docker exec … redis-cli` need no -a.
            .with(
                "environment",
                compose::environment([("REDISCLI_AUTH", s.password.as_str())]),
            )
            .with("ports", compose::ports(s, 6379))
            .with("volumes", Yaml::Seq(volumes))
            .with(
                "healthcheck",
                compose::healthcheck("redis-cli ping | grep -q PONG", 2, 30, 3),
            );
        vec![(db.id.clone(), service)]
    }

    fn volume_suffixes(&self) -> &'static [&'static str] {
        &["data"]
    }

    fn custom_scripts(&self) -> bool {
        false
    }

    /// The seed is a list of redis-cli commands.
    fn script_extension(&self) -> &'static str {
        "redis"
    }

    fn seed_sql(&self) -> Option<&'static str> {
        Some(include_str!("../../assets/seed/redis.redis"))
    }

    fn console_args(&self, db: &Database) -> Option<Vec<String>> {
        // The password comes from REDISCLI_AUTH.
        Some(super::console_exec(db.service(), &[], &["redis-cli"]))
    }

    fn connection(&self, db: &Database, _paths: &AppPaths) -> ConnectionInfo {
        let s = &db.settings;
        ConnectionInfo::server(s, "0".into(), USER, &s.password)
            .with(
                "URL",
                format!("redis://:{}@{HOST}:{}/0", url_encode(&s.password), s.port),
            )
            .with(
                "StackExchange.Redis",
                format!("{HOST}:{},password={}", s.port, s.password),
            )
            .with(
                "redis-cli",
                format!(
                    "docker exec -it {}-{}-1 redis-cli",
                    crate::compose::PROJECT,
                    db.id
                ),
            )
    }
}

/// Where the seed is mounted.
const SEED: &str = "/dbdock/seed.redis";

/// Starts the server with a password and the append-only file (every write
/// is kept, so a stop never loses data). On an empty volume, with `seed`,
/// the sample data is loaded first by a server on a private port, which the
/// health check does not see. The final server runs through the image's
/// entrypoint, which hands the files to the `redis` user.
fn start_script(seed: bool) -> String {
    let load = if seed {
        format!(
            "if [ -z \"$$(ls -A /data)\" ]; then\n  \
               redis-server --port 6380 --bind 127.0.0.1 --requirepass \"$$REDISCLI_AUTH\" \
             --appendonly yes --dir /data &\n  \
               until redis-cli -p 6380 ping 2>/dev/null | grep -q PONG; do sleep 0.2; done\n  \
               echo \"DBDock: loading the sample data\"\n  \
               redis-cli -p 6380 < {SEED} > /dev/null\n  \
               redis-cli -p 6380 shutdown\n  \
               wait\n\
             fi\n"
        )
    } else {
        String::new()
    };
    format!(
        "set -e\n{load}exec docker-entrypoint.sh redis-server \
         --requirepass \"$$REDISCLI_AUTH\" --appendonly yes \"$$@\"\n"
    )
}

/// Server parameters as `redis-server` arguments: `--name` and the words of
/// the value (`save=900 1` gives `--save 900 1`). The start script passes
/// them on with `"$@"`.
fn server_parameters(s: &EngineSettings) -> Vec<String> {
    s.parameter_pairs()
        .into_iter()
        .flat_map(|(name, value)| {
            let words: Vec<String> = value.split_whitespace().map(str::to_owned).collect();
            std::iter::once(format!("--{name}")).chain(words)
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn connection_strings() {
        let mut db = Database::first(EngineId::Redis);
        db.settings.password = "p@ss".into();
        let info = Redis.connection(&db, &AppPaths::new("/x"));
        assert_eq!(info.port, Some(6379));
        assert_eq!(info.user, "default");
        assert_eq!(info.strings[0].1, "redis://:p%40ss@localhost:6379/0");
        assert_eq!(info.strings[1].1, "localhost:6379,password=p@ss");
        assert_eq!(
            info.strings[2].1,
            "docker exec -it dbdock-redis-1 redis-cli"
        );
    }

    #[test]
    fn parameters_go_to_the_server() {
        let mut s = Redis.default_settings();
        s.parameters = "maxmemory=256mb\nsave=900 1 300 10".into();
        assert_eq!(
            server_parameters(&s),
            ["--maxmemory", "256mb", "--save", "900", "1", "300", "10"]
        );
        assert!(start_script(false).ends_with("--appendonly yes \"$$@\"\n"));
    }
}
