//! Reading `docker compose --progress json` output: readable lines for the
//! output window and the download progress of images being pulled.

use std::collections::BTreeMap;

use serde::Deserialize;

/// Download progress of the images a command pulls.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct PullProgress {
    /// Bytes downloaded of the layers whose size is known.
    pub current: u64,
    /// Size of the layers whose size is known so far.
    pub total: u64,
    pub layers_done: usize,
    pub layers: usize,
    /// Every layer is downloaded; Docker unpacks them.
    pub extracting: bool,
}

impl PullProgress {
    /// 0.0 to 1.0.
    pub fn fraction(&self) -> f32 {
        if self.total > 0 {
            (self.current as f64 / self.total as f64).clamp(0.0, 1.0) as f32
        } else if self.layers > 0 {
            self.layers_done as f32 / self.layers as f32
        } else {
            0.0
        }
    }
}

#[derive(Debug, Deserialize)]
struct Line {
    #[serde(default)]
    id: String,
    #[serde(default)]
    parent_id: String,
    #[serde(default)]
    status: String,
    #[serde(default)]
    text: String,
    #[serde(default)]
    details: String,
    #[serde(default)]
    current: Option<u64>,
    #[serde(default)]
    total: Option<u64>,
    #[serde(default)]
    error: bool,
    #[serde(default)]
    message: String,
}

#[derive(Debug, Default, Clone, Copy)]
struct Layer {
    current: u64,
    total: Option<u64>,
    done: bool,
    extracting: bool,
}

/// What one output line means.
#[derive(Debug, PartialEq, Eq)]
pub enum Parsed {
    /// Show this line in the output window.
    Text(String),
    /// A layer event: progress may have changed, nothing to show.
    Layer,
}

/// Follows the progress of every image a command pulls.
#[derive(Debug, Default)]
pub struct PullTracker {
    /// Layers by image (`Image postgres:17`) and layer id.
    images: BTreeMap<String, BTreeMap<String, Layer>>,
}

impl PullTracker {
    /// Reads one line. Lines that are not progress JSON are passed through.
    pub fn parse(&mut self, raw: &str) -> Parsed {
        let Ok(line) = serde_json::from_str::<Line>(raw.trim()) else {
            return Parsed::Text(raw.to_owned());
        };
        if line.error {
            return Parsed::Text(line.message);
        }
        if line.parent_id.starts_with("Image ") {
            let layer = self
                .images
                .entry(line.parent_id.clone())
                .or_default()
                .entry(line.id.clone())
                .or_default();
            match line.text.as_str() {
                "Downloading" => {
                    layer.current = line.current.unwrap_or(layer.current);
                    layer.total = line.total.or(layer.total);
                }
                "Extracting" => layer.extracting = true,
                "Download complete" | "Verifying Checksum" => {
                    if let Some(total) = layer.total {
                        layer.current = total;
                    }
                    layer.extracting = true;
                }
                "Pull complete" | "Already exists" => {
                    if let Some(total) = layer.total {
                        layer.current = total;
                    }
                    layer.done = true;
                }
                _ => {}
            }
            if line.status == "Error" {
                return Parsed::Text(format!("{}: {}", line.id, line.details));
            }
            return Parsed::Layer;
        }
        if line.id.starts_with("Image ") && matches!(line.status.as_str(), "Done" | "Error") {
            // Finished (or failed): no longer part of the progress.
            self.images.remove(&line.id);
        }
        let mut text = format!("{}: {}", line.id, line.text);
        if !line.details.is_empty() && line.status == "Error" {
            text.push_str(&format!(" ({})", line.details));
        }
        Parsed::Text(text)
    }

    /// Progress of the images still being pulled; `None` if none is.
    pub fn progress(&self) -> Option<PullProgress> {
        let layers: Vec<&Layer> = self.images.values().flat_map(|l| l.values()).collect();
        if layers.is_empty() {
            return None;
        }
        let mut progress = PullProgress {
            layers: layers.len(),
            ..PullProgress::default()
        };
        for layer in &layers {
            if let Some(total) = layer.total {
                progress.total += total;
                progress.current += layer.current.min(total);
            }
            if layer.done {
                progress.layers_done += 1;
            }
        }
        progress.extracting = layers.iter().all(|l| l.done || l.extracting);
        Some(progress)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const IMAGE: &str = r#""parent_id":"Image redis:7.2-alpine""#;

    fn layer(id: &str, rest: &str) -> String {
        format!(r#"{{"id":"{id}",{IMAGE},"status":"Working",{rest}}}"#)
    }

    #[test]
    fn follows_a_pull() {
        let mut tracker = PullTracker::default();
        assert_eq!(
            tracker.parse(r#"{"id":"Image redis:7.2-alpine","status":"Working","text":"Pulling"}"#),
            Parsed::Text("Image redis:7.2-alpine: Pulling".into())
        );
        assert_eq!(tracker.progress(), None);

        tracker.parse(&layer("a", r#""text":"Pulling fs layer","details":"0B""#));
        tracker.parse(&layer("b", r#""text":"Already exists""#));
        assert_eq!(
            tracker.parse(&layer(
                "a",
                r#""text":"Downloading","current":250,"total":1000,"percent":25"#
            )),
            Parsed::Layer
        );
        let progress = tracker.progress().unwrap();
        assert_eq!((progress.current, progress.total), (250, 1000));
        assert_eq!((progress.layers_done, progress.layers), (1, 2));
        assert!(!progress.extracting);
        assert!((progress.fraction() - 0.25).abs() < 1e-6);

        tracker.parse(&layer("a", r#""text":"Download complete""#));
        let progress = tracker.progress().unwrap();
        assert_eq!(progress.current, 1000);
        assert!(progress.extracting);

        tracker.parse(r#"{"id":"Image redis:7.2-alpine","status":"Done","text":"Pulled"}"#);
        assert_eq!(tracker.progress(), None);
    }

    #[test]
    fn passes_other_lines_and_errors_through() {
        let mut tracker = PullTracker::default();
        assert_eq!(
            tracker.parse("plain text"),
            Parsed::Text("plain text".into())
        );
        assert_eq!(
            tracker
                .parse(r#"{"id":"Container dbdock-postgres-1","status":"Done","text":"Started"}"#),
            Parsed::Text("Container dbdock-postgres-1: Started".into())
        );
        assert_eq!(
            tracker.parse(r#"{"error":true,"message":"Error response from daemon: not found"}"#),
            Parsed::Text("Error response from daemon: not found".into())
        );
    }

    #[test]
    fn fraction_without_sizes_counts_layers() {
        let progress = PullProgress {
            layers: 4,
            layers_done: 1,
            ..PullProgress::default()
        };
        assert!((progress.fraction() - 0.25).abs() < 1e-6);
    }
}
