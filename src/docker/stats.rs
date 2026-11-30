//! Live CPU and memory use of the running databases (`docker stats`).

use std::collections::BTreeMap;
use std::time::Duration;

use serde::Deserialize;

use super::run;
use crate::compose::PROJECT;

/// Use of one container.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct ContainerStats {
    /// Percent of one CPU core (can exceed 100 on several cores).
    pub cpu: f32,
    pub memory: u64,
    /// The container's limit, or the memory Docker has.
    pub memory_limit: u64,
}

/// Stats by compose service (`postgres`, `mssql-2`).
pub type Stats = BTreeMap<String, ContainerStats>;

#[derive(Deserialize)]
struct Line {
    #[serde(rename = "Name", default)]
    name: String,
    #[serde(rename = "CPUPerc", default)]
    cpu: String,
    #[serde(rename = "MemUsage", default)]
    memory: String,
}

/// Reads the stats of the running DBDock containers. Takes a second or two:
/// Docker measures the CPU over an interval.
pub fn read() -> Result<Stats, String> {
    let args: Vec<String> = ["stats", "--no-stream", "--format", "{{json .}}"]
        .map(str::to_owned)
        .into();
    let out = run(&args, Duration::from_secs(20)).map_err(|e| e.to_string())?;
    if !out.success {
        return Err(out.stderr.trim().to_owned());
    }
    Ok(parse(&out.stdout))
}

/// Parses `docker stats --format '{{json .}}'` output, keeping containers of
/// the DBDock project (`dbdock-<service>-1`).
pub fn parse(output: &str) -> Stats {
    output
        .lines()
        .filter_map(|line| serde_json::from_str::<Line>(line.trim()).ok())
        .filter_map(|line| {
            let service = service_of(&line.name)?;
            let cpu = line.cpu.trim().trim_end_matches('%').parse().ok()?;
            let (used, limit) = line.memory.split_once('/')?;
            Some((
                service.to_owned(),
                ContainerStats {
                    cpu,
                    memory: parse_size(used)?,
                    memory_limit: parse_size(limit)?,
                },
            ))
        })
        .collect()
}

/// `postgres-2` of `dbdock-postgres-2-1`.
fn service_of(name: &str) -> Option<&str> {
    let rest = name.strip_prefix(PROJECT)?.strip_prefix('-')?;
    let (service, index) = rest.rsplit_once('-')?;
    index.chars().all(|c| c.is_ascii_digit()).then_some(service)
}

/// `45.6MiB`, `1.2GB`, `512kB`, `0B` in bytes.
fn parse_size(text: &str) -> Option<u64> {
    let text = text.trim();
    let split = text
        .find(|c: char| !(c.is_ascii_digit() || c == '.'))
        .unwrap_or(text.len());
    let (number, unit) = text.split_at(split);
    let number: f64 = number.parse().ok()?;
    let factor: f64 = match unit.trim() {
        "B" | "" => 1.0,
        "kB" | "KB" => 1e3,
        "KiB" => 1024.0,
        "MB" => 1e6,
        "MiB" => 1024.0 * 1024.0,
        "GB" => 1e9,
        "GiB" => 1024.0 * 1024.0 * 1024.0,
        "TB" => 1e12,
        "TiB" => 1024.0_f64.powi(4),
        _ => return None,
    };
    Some((number * factor).round() as u64)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_dbdock_containers_only() {
        let output = r#"{"CPUPerc":"1.25%","MemUsage":"45.6MiB / 15.53GiB","Name":"dbdock-postgres-2-1"}
{"CPUPerc":"0.00%","MemUsage":"1.7MiB / 2GiB","Name":"other-app-1"}
{"CPUPerc":"103.4%","MemUsage":"1.2GiB / 2GiB","Name":"dbdock-mssql-1"}
not json"#;
        let stats = parse(output);
        assert_eq!(stats.len(), 2);
        let pg = stats["postgres-2"];
        assert!((pg.cpu - 1.25).abs() < 1e-6);
        assert_eq!(pg.memory, 47_815_066);
        let ms = stats["mssql"];
        assert_eq!(ms.memory_limit, 2 * 1024 * 1024 * 1024);
    }

    #[test]
    fn sizes() {
        assert_eq!(parse_size("0B"), Some(0));
        assert_eq!(parse_size("512kB"), Some(512_000));
        assert_eq!(parse_size(" 1.5GB "), Some(1_500_000_000));
        assert_eq!(parse_size("1x"), None);
        assert_eq!(service_of("dbdock-mssql-2-init-1"), Some("mssql-2-init"));
        assert_eq!(service_of("dbdock-redis"), None);
    }
}
