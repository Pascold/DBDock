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
            seed: false,
            lan_access: false,
            autostart: false,
        }
    }

    fn fields(&self) -> &'static [Field] {
        &[
            Field::Version,
            Field::Port,
            Field::Password,
            Field::LanAccess,
            Field::Autostart,
        ]
    }

    fn version_suggestions(&self) -> &'static [&'static str] {
        &["8.4", "8.2", "7.4", "7.2", "6.2"]
    }

    fn image(&self, s: &EngineSettings) -> String {
        format!("redis:{}", s.version)
    }

    fn services(&self, db: &Database, _ctx: &ComposeContext<'_>) -> Vec<(String, Yaml)> {
        let s = &db.settings;
        let password = compose::escape(&s.password);
        let service = compose::service(self.image(s))
            .with(
                "command",
                // The append-only file keeps every write, not only the last
                // periodic dump, so a stop never loses data.
                Yaml::strings([
                    "redis-server",
                    "--requirepass",
                    password.as_str(),
                    "--appendonly",
                    "yes",
                ]),
            )
            // redis-cli reads the password from REDISCLI_AUTH: the health
            // check and `docker exec … redis-cli` need no -a.
            .with(
                "environment",
                compose::environment([("REDISCLI_AUTH", s.password.as_str())]),
            )
            .with("ports", compose::ports(s, 6379))
            .with(
                "volumes",
                Yaml::Seq(vec![compose::volume(&db.volumes()[0], "/data")]),
            )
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
}
