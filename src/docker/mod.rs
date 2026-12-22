//! Running the Docker CLI.
//!
//! Everything here blocks; the UI only talks to [`worker::Docker`], which
//! runs these functions on background threads.

pub mod diagnose;
pub mod images;
pub mod progress;
pub mod stats;
pub mod status;
pub mod usage;
pub mod worker;

use std::io::{BufRead as _, BufReader, Read};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::{Arc, Mutex, OnceLock, PoisonError};
use std::time::{Duration, Instant};

use crate::compose::{MANUAL_PROFILE, PROJECT};

/// Outcome of the Docker availability check.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum DockerCheck {
    Ready {
        server_version: String,
        compose_version: String,
    },
    /// The `docker` executable was not found.
    NotInstalled,
    /// The CLI exists but the daemon does not answer (Docker Desktop not
    /// started, missing permissions, ...).
    DaemonDown(String),
    /// Docker works but the Compose v2 plugin is missing.
    ComposeMissing,
}

impl DockerCheck {
    pub fn is_ready(&self) -> bool {
        matches!(self, DockerCheck::Ready { .. })
    }
}

/// Result of a finished command.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CommandOutput {
    pub success: bool,
    pub stdout: String,
    pub stderr: String,
}

impl CommandOutput {
    /// Short error description: stderr, or stdout if stderr is empty.
    pub fn error_text(&self) -> String {
        let text = if self.stderr.trim().is_empty() {
            &self.stdout
        } else {
            &self.stderr
        };
        let text = text.trim();
        if text.is_empty() {
            "command failed without output".to_owned()
        } else {
            text.to_owned()
        }
    }
}

/// Path of the `docker` executable.
///
/// GUI applications on macOS start with a minimal `PATH`, so well-known
/// install locations are tried when `PATH` does not contain Docker.
pub fn docker_program() -> &'static Path {
    static PROGRAM: OnceLock<PathBuf> = OnceLock::new();
    PROGRAM.get_or_init(|| {
        // Unit tests must never reach the containers of the developer.
        if cfg!(test) && PROJECT == "dbdock" {
            return PathBuf::from("no-docker-in-unit-tests");
        }
        find_docker().unwrap_or_else(|| PathBuf::from("docker"))
    })
}

fn find_docker() -> Option<PathBuf> {
    let exe = if cfg!(windows) {
        "docker.exe"
    } else {
        "docker"
    };
    let from_path = std::env::var_os("PATH")
        .map(|path| std::env::split_paths(&path).collect::<Vec<_>>())
        .unwrap_or_default();

    let mut candidates: Vec<PathBuf> = from_path.into_iter().map(|dir| dir.join(exe)).collect();
    if cfg!(windows) {
        for var in ["ProgramFiles", "ProgramW6432"] {
            if let Some(dir) = std::env::var_os(var) {
                candidates.push(
                    PathBuf::from(dir)
                        .join("Docker")
                        .join("Docker")
                        .join("resources")
                        .join("bin")
                        .join(exe),
                );
            }
        }
    } else {
        candidates.extend(
            [
                "/usr/local/bin/docker",
                "/opt/homebrew/bin/docker",
                "/usr/bin/docker",
                "/Applications/Docker.app/Contents/Resources/bin/docker",
            ]
            .map(PathBuf::from),
        );
        if let Some(home) = std::env::var_os("HOME") {
            candidates.push(PathBuf::from(home).join(".docker").join("bin").join(exe));
        }
    }
    candidates.into_iter().find(|p| p.is_file())
}

/// A `docker` command that never opens a console window on Windows and does
/// not inherit stdin.
pub fn docker_command() -> Command {
    let mut command = Command::new(docker_program());
    command.stdin(Stdio::null());
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt as _;
        const CREATE_NO_WINDOW: u32 = 0x0800_0000;
        command.creation_flags(CREATE_NO_WINDOW);
    }
    command
}

/// Arguments for `docker compose` on the DBDock project. The manual profile
/// is always active so InterBase can be targeted and listed.
pub fn compose_args(file: &Path, args: &[&str]) -> Vec<String> {
    let mut all = vec![
        "compose".to_owned(),
        "-p".to_owned(),
        PROJECT.to_owned(),
        "-f".to_owned(),
        file.to_string_lossy().into_owned(),
        "--profile".to_owned(),
        MANUAL_PROFILE.to_owned(),
        "--ansi".to_owned(),
        "never".to_owned(),
    ];
    all.extend(args.iter().map(|a| (*a).to_owned()));
    all
}

/// Command line for the terminal of this system: arguments with anything a
/// shell could read (spaces, quotes, `&`, `#`, `~`, ...) are quoted, in double
/// quotes for cmd.exe and single quotes for sh, so passwords and scripts
/// reach Docker unchanged.
pub fn shell_command(args: &[String]) -> String {
    std::iter::once("docker".to_owned())
        .chain(args.iter().map(|a| quote_arg(a, cfg!(windows))))
        .collect::<Vec<_>>()
        .join(" ")
}

/// `arg` as one word for cmd.exe (`windows`) or sh.
fn quote_arg(arg: &str, windows: bool) -> String {
    // zsh, the default on macOS, expands a leading `=`.
    let plain = !arg.is_empty()
        && !arg.starts_with('=')
        && arg.chars().all(|c| {
            c.is_alphanumeric()
                || matches!(c, '-' | '_' | '.' | '/' | ':' | ',' | '=' | '+' | '@')
                || (windows && c == '\\')
        });
    if plain {
        arg.to_owned()
    } else if windows {
        // cmd.exe replaces `%NAME%` also between quotes, so `%` goes outside
        // of them with a caret.
        let quoted = arg.replace('"', "\\\"").replace('%', "\"^%\"");
        format!("\"{quoted}\"")
    } else {
        format!("'{}'", arg.replace('\'', "'\\''"))
    }
}

/// Printable command line (for logs and the "copy command" buttons).
pub fn display_command(args: &[String]) -> String {
    std::iter::once("docker".to_owned())
        .chain(args.iter().map(|a| {
            if a.is_empty() || a.contains([' ', '"', '\'']) {
                format!("\"{}\"", a.replace('"', "\\\""))
            } else {
                a.clone()
            }
        }))
        .collect::<Vec<_>>()
        .join(" ")
}

/// Runs `docker <args>` and waits at most `timeout`.
pub fn run(args: &[String], timeout: Duration) -> std::io::Result<CommandOutput> {
    let mut command = docker_command();
    command.args(args);
    run_command(command, timeout)
}

fn run_command(mut command: Command, timeout: Duration) -> std::io::Result<CommandOutput> {
    let mut child = command
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()?;

    // Drain both pipes on threads so a chatty command cannot block on a full
    // pipe while we wait for it.
    let stdout = child.stdout.take().map(PipeReader::start);
    let stderr = child.stderr.take().map(PipeReader::start);

    let deadline = Instant::now() + timeout;
    let status = loop {
        if let Some(status) = child.try_wait()? {
            break Some(status);
        }
        if Instant::now() >= deadline {
            // Best effort: the process may have exited in the meantime.
            let _ = child.kill();
            let _ = child.wait();
            break None;
        }
        std::thread::sleep(Duration::from_millis(25));
    };

    // After a timeout the Compose plugin that `docker` started may live on and
    // keep the pipes open, so only take what has arrived.
    let text = |reader: Option<PipeReader>| {
        reader.map_or_else(String::new, |r| r.finish(status.is_some()))
    };
    let stdout = text(stdout);
    let mut stderr = text(stderr);
    if status.is_none() {
        stderr.push_str(&format!("\ntimed out after {} s", timeout.as_secs()));
    }
    Ok(CommandOutput {
        success: status.is_some_and(|s| s.success()),
        stdout,
        stderr,
    })
}

/// Runs `docker <args>`, calling `on_line` for every line of stdout and
/// stderr as it arrives. Returns whether the command succeeded.
pub fn run_streaming(
    args: &[String],
    on_line: impl Fn(String) + Send + Sync + 'static,
) -> std::io::Result<bool> {
    let mut command = docker_command();
    command.args(args).env("COMPOSE_PROGRESS", "plain");
    stream_command(command, on_line)
}

fn stream_command(
    mut command: Command,
    on_line: impl Fn(String) + Send + Sync + 'static,
) -> std::io::Result<bool> {
    let mut child = command
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()?;

    let on_line = std::sync::Arc::new(on_line);
    let readers: Vec<_> = [
        child
            .stdout
            .take()
            .map(|r| Box::new(r) as Box<dyn Read + Send>),
        child
            .stderr
            .take()
            .map(|r| Box::new(r) as Box<dyn Read + Send>),
    ]
    .into_iter()
    .flatten()
    .map(|reader| {
        let on_line = std::sync::Arc::clone(&on_line);
        std::thread::spawn(move || {
            // Not `lines()`: scripts and dumps may print text that is not
            // UTF-8, and reading must go on or the command could not write.
            let mut reader = BufReader::new(reader);
            let mut bytes = Vec::new();
            while reader.read_until(b'\n', &mut bytes).is_ok_and(|n| n > 0) {
                let line = String::from_utf8_lossy(&bytes).into_owned();
                bytes.clear();
                // Progress output may use carriage returns to redraw a line.
                if let Some(last) = line.rsplit('\r').find(|part| !part.trim().is_empty()) {
                    on_line(last.trim_end().to_owned());
                }
            }
        })
    })
    .collect();

    let status = child.wait()?;
    for reader in readers {
        let _ = reader.join();
    }
    Ok(status.success())
}

/// Reads a pipe on its own thread.
struct PipeReader {
    bytes: Arc<Mutex<Vec<u8>>>,
    thread: std::thread::JoinHandle<()>,
}

impl PipeReader {
    fn start(mut reader: impl Read + Send + 'static) -> Self {
        let bytes = Arc::new(Mutex::new(Vec::new()));
        let sink = Arc::clone(&bytes);
        let thread = std::thread::spawn(move || {
            let mut buffer = [0; 8192];
            loop {
                match reader.read(&mut buffer) {
                    Ok(0) => break,
                    Ok(n) => sink
                        .lock()
                        .unwrap_or_else(PoisonError::into_inner)
                        .extend_from_slice(&buffer[..n]),
                    Err(e) if e.kind() == std::io::ErrorKind::Interrupted => {}
                    Err(_) => break,
                }
            }
        });
        Self { bytes, thread }
    }

    /// The text read: all of it with `wait`, otherwise what is there now.
    fn finish(self, wait: bool) -> String {
        if wait {
            let _ = self.thread.join();
        }
        let bytes = self.bytes.lock().unwrap_or_else(PoisonError::into_inner);
        String::from_utf8_lossy(&bytes).into_owned()
    }
}

/// Checks that the Docker CLI, the daemon and the Compose plugin work.
pub fn check() -> DockerCheck {
    const TIMEOUT: Duration = Duration::from_secs(20);
    let args = |a: &[&str]| a.iter().map(|s| (*s).to_owned()).collect::<Vec<_>>();

    let server = match run(
        &args(&["version", "--format", "{{.Server.Version}}"]),
        TIMEOUT,
    ) {
        Err(_) => return DockerCheck::NotInstalled,
        Ok(out) if !out.success || out.stdout.trim().is_empty() => {
            return DockerCheck::DaemonDown(out.error_text())
        }
        Ok(out) => out.stdout.trim().to_owned(),
    };
    match run(&args(&["compose", "version", "--short"]), TIMEOUT) {
        Ok(out) if out.success => DockerCheck::Ready {
            server_version: server,
            compose_version: out.stdout.trim().to_owned(),
        },
        _ => DockerCheck::ComposeMissing,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn shell_command_quotes_operators_for_the_terminal() {
        let args: Vec<String> = ["exec", "-e", "PGPASSWORD=a&b|c", "postgres", "psql"]
            .map(str::to_owned)
            .into();
        let quoted = if cfg!(windows) {
            "\"PGPASSWORD=a&b|c\""
        } else {
            "'PGPASSWORD=a&b|c'"
        };
        assert_eq!(
            shell_command(&args),
            format!("docker exec -e {quoted} postgres psql")
        );
    }

    #[test]
    fn compose_args_select_project_file_and_profile() {
        let args = compose_args(
            Path::new("/x/docker-compose.yml"),
            &["up", "-d", "postgres"],
        );
        assert_eq!(
            display_command(&args),
            "docker compose -p dbdock -f /x/docker-compose.yml --profile interbase \
             --ansi never up -d postgres"
        );
    }

    /// A shell command, for trying the runners without Docker.
    fn shell(windows: &str, unix: &str) -> Command {
        if cfg!(windows) {
            let mut command = Command::new("cmd");
            command.args(["/D", "/C", windows]);
            command
        } else {
            let mut command = Command::new("sh");
            command.args(["-c", unix]);
            command
        }
    }

    #[test]
    fn a_timeout_does_not_wait_for_children_that_keep_the_pipes() {
        // As `docker`, which starts the Compose plugin: killing the parent
        // leaves the child with the output pipes open.
        let command = shell(
            "echo first& ping -n 9 127.0.0.1",
            "echo first; sleep 8; echo late",
        );
        let started = Instant::now();
        let out = run_command(command, Duration::from_secs(1)).unwrap();
        assert!(started.elapsed() < Duration::from_secs(5), "hung");
        assert!(!out.success);
        assert!(out.stdout.contains("first"), "{:?}", out.stdout);
        assert!(out.stderr.contains("timed out after 1 s"));
    }

    #[test]
    fn output_that_is_not_utf8_does_not_end_the_stream() {
        let dir = tempfile::tempdir().unwrap();
        let file = dir.path().join("out.txt");
        std::fs::write(&file, b"one\nza\xBF\xF3\xB3\xE6\r\ntwo\n").unwrap();
        let mut command = shell("type out.txt", "cat out.txt");
        command.current_dir(dir.path());
        let lines = std::sync::Arc::new(std::sync::Mutex::new(Vec::new()));
        let sink = std::sync::Arc::clone(&lines);
        let ok = stream_command(command, move |line| sink.lock().unwrap().push(line)).unwrap();
        assert!(ok);
        let lines = lines.lock().unwrap();
        assert_eq!(lines.len(), 3, "{lines:?}");
        assert_eq!(lines[0], "one");
        assert!(lines[1].starts_with("za"));
        assert_eq!(lines[2], "two");
    }

    #[test]
    fn shell_commands_quote_everything_the_shell_reads() {
        let quoted = |arg: &str, windows| quote_arg(arg, windows);
        for plain in [
            "compose",
            "/home/u/docker-compose.yml",
            "C:\\x\\a.yml",
            "A=b,c:d@e+f",
        ] {
            assert_eq!(quoted(plain, true), plain);
        }
        assert_eq!(quoted("/home/u/a.yml", false), "/home/u/a.yml");
        // A comment, home folder, patterns and line breaks in sh.
        for special in [
            "#pass", "~", "a[bc]", "a?", "{a,b}", "a\tb", "a\nb", "C:\\x", "", "=ls",
        ] {
            assert_eq!(quoted(special, false), format!("'{special}'"));
        }
        assert_eq!(quoted("it's", false), "'it'\\''s'");
        assert_eq!(quoted("a&b", true), "\"a&b\"");
        assert_eq!(quoted("a\"b", true), "\"a\\\"b\"");
        // cmd.exe replaces %PATH% also between quotes.
        assert_eq!(quoted("x%PATH%", true), "\"x\"^%\"PATH\"^%\"\"");
    }

    #[test]
    fn display_command_quotes_spaces() {
        let args = vec!["compose".to_owned(), "C:\\My Files\\a.yml".to_owned()];
        assert_eq!(
            display_command(&args),
            "docker compose \"C:\\My Files\\a.yml\""
        );
    }

    #[test]
    fn error_text_prefers_stderr() {
        let out = CommandOutput {
            success: false,
            stdout: "out".into(),
            stderr: " err \n".into(),
        };
        assert_eq!(out.error_text(), "err");
        let out = CommandOutput {
            stderr: String::new(),
            ..out
        };
        assert_eq!(out.error_text(), "out");
    }
}
