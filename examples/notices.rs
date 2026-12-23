//! Writes `THIRD-PARTY-NOTICES.txt`: the licenses of everything that is
//! compiled into the released programs.
//!
//! `cargo run --example notices`
//!
//! The crates come from `cargo tree` for the released targets, the texts from
//! the crates themselves, or from `assets/licenses` for projects that publish
//! their crates without them.

use std::collections::{BTreeMap, BTreeSet};
use std::error::Error;
use std::fmt::Write as _;
use std::path::{Path, PathBuf};
use std::process::Command;

use serde_json::Value;

/// The targets of `.github/workflows/release.yml`.
const TARGETS: [&str; 4] = [
    "x86_64-pc-windows-msvc",
    "x86_64-unknown-linux-gnu",
    "x86_64-apple-darwin",
    "aarch64-apple-darwin",
];
/// Repositories whose crates have no license file -> its copy in
/// `assets/licenses`.
const FROM_REPOSITORY: [(&str, &str); 4] = [
    ("github.com/AccessKit/accesskit", "accesskit.txt"),
    ("github.com/DoumanAsh/clipboard-win", "clipboard-win.txt"),
    ("github.com/emilk/egui", "egui.txt"),
    ("github.com/madsmtm/objc2", "objc2.txt"),
];
const OUTPUT: &str = "THIRD-PARTY-NOTICES.txt";
const RULE: &str =
    "================================================================================";

/// What one crate contributes.
struct Crate {
    name: String,
    version: String,
    license: String,
    source: String,
    authors: String,
    dir: PathBuf,
}

fn main() -> Result<(), Box<dyn Error>> {
    let crates = linked_crates()?;
    let mut without_text = Vec::new();
    // Text -> crates that ship it.
    let mut texts: BTreeMap<String, BTreeSet<String>> = BTreeMap::new();
    for krate in crates.values() {
        let id = format!("{} {}", krate.name, krate.version);
        let found = license_texts(krate)?;
        if found.is_empty() {
            without_text.push(krate);
        }
        for text in found {
            texts.entry(text).or_default().insert(id.clone());
        }
    }

    let mut out = String::from(
        "DBDock: third-party notices\n\n\
         DBDock itself is licensed under MIT OR Apache-2.0. The released programs also\n\
         contain the Rust crates and fonts below, under their own licenses. The database\n\
         servers are not part of DBDock: Docker downloads their images, which have\n\
         licenses of their own.\n\n\
         The source code of each crate is at the address below its name and on\n\
         https://crates.io. Some crates are only in the programs for one system.\n\n\
         This file is generated: cargo run --example notices\n\n",
    );
    writeln!(out, "{RULE}\nContents\n{RULE}\n")?;
    writeln!(
        out,
        "Rust standard library (MIT OR Apache-2.0)\n    \
         Copyright The Rust Project Developers (see https://thanks.rust-lang.org)\n    \
         https://github.com/rust-lang/rust"
    )?;
    for krate in crates.values() {
        writeln!(
            out,
            "{} {} ({})\n    {}",
            krate.name, krate.version, krate.license, krate.source
        )?;
    }

    writeln!(
        out,
        "\n{RULE}\nCrates published without a license file\n{RULE}\n\n\
         They name their license and authors only in Cargo.toml. DBDock uses them under\n\
         the MIT license, whose text follows.\n"
    )?;
    for krate in &without_text {
        if !krate.license.contains("MIT") {
            return Err(format!("{} needs a text in assets/licenses", krate.name).into());
        }
        writeln!(
            out,
            "{} {}: {}\n    Authors: {}",
            krate.name, krate.version, krate.license, krate.authors
        )?;
    }

    let mit = std::fs::read_to_string("LICENSE-MIT")?;
    let start = mit
        .find("Permission is")
        .ok_or("LICENSE-MIT has no MIT text")?;
    writeln!(out, "\n{}", mit[start..].trim_end())?;

    let mut texts: Vec<_> = texts.into_iter().collect();
    texts.sort_by(|a, b| a.1.cmp(&b.1));
    for (text, users) in &texts {
        let users: Vec<&str> = users.iter().map(String::as_str).collect();
        writeln!(out, "\n{RULE}\n{}\n{RULE}\n\n{text}", wrap(&users))?;
    }
    std::fs::write(OUTPUT, &out)?;
    println!(
        "{OUTPUT}: {} crates, {} texts, {} KiB",
        crates.len(),
        texts.len(),
        out.len() / 1024
    );
    for krate in without_text {
        println!(
            "no license file: {} {} {}",
            krate.name, krate.version, krate.source
        );
    }
    Ok(())
}

/// The crates DBDock links on any target, by name and version (no build
/// scripts, macros or test crates).
fn linked_crates() -> Result<BTreeMap<String, Crate>, Box<dyn Error>> {
    let mut linked = BTreeSet::new();
    for target in TARGETS {
        let tree = cargo(&[
            "tree",
            "--locked",
            "--edges=normal,no-proc-macro",
            "--prefix=none",
            "--format={p}",
            "--target",
            target,
        ])?;
        for line in tree.lines() {
            // "serde v1.0.229 (*)"
            let mut words = line.split_whitespace();
            if let (Some(name), Some(version)) = (words.next(), words.next()) {
                linked.insert(format!("{name} {}", version.trim_start_matches('v')));
            }
        }
    }
    let metadata: Value =
        serde_json::from_str(&cargo(&["metadata", "--format-version=1", "--locked"])?)?;
    let mut crates = BTreeMap::new();
    for package in metadata["packages"].as_array().into_iter().flatten() {
        let (name, version) = (text(&package["name"]), text(&package["version"]));
        let id = format!("{name} {version}");
        // DBDock itself has no source.
        if package["source"].is_null() || !linked.contains(&id) {
            continue;
        }
        let authors: Vec<&str> = package["authors"]
            .as_array()
            .into_iter()
            .flatten()
            .filter_map(Value::as_str)
            // Names are enough; no need to spread mail addresses.
            .map(|a| a.split('<').next().unwrap_or(a).trim())
            .filter(|a| !a.is_empty())
            .collect();
        let krate = Crate {
            license: text(&package["license"]),
            source: match package["repository"].as_str() {
                Some(url) => url.to_owned(),
                None => format!("https://crates.io/crates/{name}"),
            },
            authors: match authors.as_slice() {
                [] => format!("the {name} authors"),
                names => names.join(", "),
            },
            dir: Path::new(&text(&package["manifest_path"]))
                .parent()
                .ok_or("a manifest without a folder")?
                .to_owned(),
            name,
            version,
        };
        crates.insert(id, krate);
    }
    // Every crate but DBDock itself.
    if crates.len() + 1 != linked.len() {
        return Err(format!("{} crates linked, {} found", linked.len(), crates.len()).into());
    }
    Ok(crates)
}

fn cargo(args: &[&str]) -> Result<String, Box<dyn Error>> {
    let output = Command::new(env!("CARGO")).args(args).output()?;
    if !output.status.success() {
        return Err(String::from_utf8_lossy(&output.stderr).into());
    }
    Ok(String::from_utf8(output.stdout)?)
}

fn text(value: &Value) -> String {
    value.as_str().unwrap_or_default().to_owned()
}

/// The different license and notice texts in the folder of `krate`. Of a
/// choice that includes MIT only the MIT text is kept.
fn license_texts(krate: &Crate) -> Result<BTreeSet<String>, Box<dyn Error>> {
    let mut files = Vec::new();
    find(&krate.dir, 0, &mut files)?;
    if files.is_empty() {
        let copy = FROM_REPOSITORY
            .iter()
            .find(|(repository, _)| krate.source.contains(repository));
        files.extend(copy.map(|(_, file)| Path::new("assets/licenses").join(file)));
    }
    let is_mit = |file: &Path| file_name(file).contains("mit");
    let choice = krate.license.contains(" OR ") || krate.license.contains('/');
    if choice && !krate.license.contains(" AND ") && files.iter().any(|f| is_mit(f)) {
        files.retain(|f| is_mit(f) || !file_name(f).contains("licen"));
    }
    let mut texts = BTreeSet::new();
    for file in files {
        let bytes = std::fs::read(&file)?;
        let text = String::from_utf8_lossy(&bytes);
        let lines: Vec<&str> = text
            .trim_start_matches('\u{feff}')
            .lines()
            .map(str::trim_end)
            .collect();
        texts.insert(lines.join("\n").trim_matches('\n').to_owned());
    }
    texts.remove("");
    Ok(texts)
}

fn file_name(path: &Path) -> String {
    path.file_name()
        .map(|n| n.to_string_lossy().to_lowercase())
        .unwrap_or_default()
}

/// License files in `dir` and below, where bundled C code and fonts have
/// theirs.
fn find(dir: &Path, depth: usize, files: &mut Vec<PathBuf>) -> std::io::Result<()> {
    const NAMES: [&str; 6] = [
        "license",
        "licence",
        "copying",
        "notice",
        "copyright",
        "unlicense",
    ];
    const FONT_LICENSES: [&str; 3] = ["ofl.txt", "ufl.txt", "hack-regular.txt"];
    const CODE: [&str; 8] = [".rs", ".c", ".h", ".go", ".py", ".html", ".sh", ".toml"];
    let mut entries: Vec<PathBuf> = std::fs::read_dir(dir)?
        .filter_map(|e| Some(e.ok()?.path()))
        .collect();
    entries.sort();
    for path in entries {
        let name = file_name(&path);
        if path.is_dir() {
            let skipped = ["tests", "test", "examples", "benches", "target", ".git"];
            if depth < 6 && !skipped.contains(&name.as_str()) {
                find(&path, depth + 1, files)?;
            }
        } else if (NAMES.iter().any(|n| name.contains(n)) || FONT_LICENSES.contains(&name.as_str()))
            && !CODE.iter().any(|c| name.ends_with(c))
        {
            files.push(path);
        }
    }
    Ok(())
}

/// The names in lines of at most 80 characters.
fn wrap(names: &[&str]) -> String {
    let mut out = String::new();
    let mut width = 0;
    for (i, name) in names.iter().enumerate() {
        if i > 0 {
            out.push(',');
            if width + name.len() + 3 > 80 {
                out.push('\n');
                width = 0;
            } else {
                out.push(' ');
                width += 2;
            }
        }
        out.push_str(name);
        width += name.len();
    }
    out
}
