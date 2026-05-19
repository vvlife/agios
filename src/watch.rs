use std::collections::HashMap;
use std::path::PathBuf;
use std::time::Duration;

use anyhow::Result;
use chrono::Local;
use globset::{Glob, GlobSet, GlobSetBuilder};
use notify::event::ModifyKind;
use notify::{Config, Event, EventKind, RecommendedWatcher, RecursiveMode, Watcher};
use tokio::sync::mpsc;

// ── Pipeline traits ──

pub trait WatchFilter: Send {
    fn include(&self, path: &std::path::Path, kind: &EventKind) -> bool;
}

pub trait WatchFormatter: Send {
    fn format(&self, event: &WatchEvent, opts: &WatchOpts) -> String;
}

// ── Default glob filter ──

struct GlobFilter {
    include: Option<GlobSet>,
    exclude: Option<GlobSet>,
}

impl GlobFilter {
    fn new(patterns: &[String], excludes: &[String]) -> Result<Self> {
        Ok(Self {
            include: if patterns.is_empty() {
                None
            } else {
                Some(build_globset(patterns)?)
            },
            exclude: if excludes.is_empty() {
                None
            } else {
                Some(build_globset(excludes)?)
            },
        })
    }
}

impl WatchFilter for GlobFilter {
    fn include(&self, path: &std::path::Path, _kind: &EventKind) -> bool {
        if let Some(ref gs) = self.include {
            if !gs.is_match(path) {
                return false;
            }
        }
        if let Some(ref gs) = self.exclude {
            if gs.is_match(path) {
                return false;
            }
        }
        true
    }
}

// ── Default template formatter ──

struct TemplateFormatter;

impl WatchFormatter for TemplateFormatter {
    fn format(&self, event: &WatchEvent, opts: &WatchOpts) -> String {
        if opts.json {
            serde_json::json!({
                "path": event.path.display().to_string(),
                "kind": event.kind,
                "time": event.timestamp,
            })
            .to_string()
        } else if !opts.format.is_empty() {
            opts.format
                .replace("{path}", &event.path.display().to_string())
                .replace("{event}", &event.kind)
                .replace("{timestamp}", &event.timestamp)
        } else {
            format!("{}  {}  {}", event.timestamp, event.kind, event.path.display())
        }
    }
}

#[derive(Debug, Clone)]
pub struct WatchOpts {
    pub paths: Vec<PathBuf>,
    pub recursive: bool,
    pub debounce_ms: u64,
    pub patterns: Vec<String>,
    pub excludes: Vec<String>,
    pub cmd: Option<String>,
    pub json: bool,
    pub format: String,
}

impl Default for WatchOpts {
    fn default() -> Self {
        Self {
            paths: vec![PathBuf::from(".")],
            recursive: true,
            debounce_ms: 300,
            patterns: vec![],
            excludes: vec![],
            cmd: None,
            json: false,
            format: "{event} {path}".into(),
        }
    }
}

#[derive(Debug, Clone)]
pub struct WatchEvent {
    pub path: PathBuf,
    pub kind: String,
    pub timestamp: String,
}

fn build_globset(patterns: &[String]) -> Result<GlobSet> {
    let mut builder = GlobSetBuilder::new();
    for p in patterns {
        builder.add(Glob::new(p)?);
    }
    Ok(builder.build()?)
}

fn matches_any(path: &std::path::Path, gs: &GlobSet) -> bool {
    gs.is_match(path)
}

fn event_kind_name(kind: &EventKind) -> &'static str {
    match kind {
        EventKind::Create(_) => "CREATE",
        EventKind::Modify(ModifyKind::Data(_)) => "MODIFY",
        EventKind::Modify(ModifyKind::Name(_)) => "RENAME",
        EventKind::Remove(_) => "DELETE",
        _ => "OTHER",
    }
}

pub async fn run_watch(opts: WatchOpts) -> Result<()> {
    let filter = GlobFilter::new(&opts.patterns, &opts.excludes)?;
    let formatter = TemplateFormatter;
    run_watch_with_pipeline(opts, filter, formatter).await
}

pub async fn run_watch_with_pipeline(
    opts: WatchOpts,
    filter: impl WatchFilter,
    formatter: impl WatchFormatter,
) -> Result<()> {
    let (tx, mut rx) = mpsc::unbounded_channel::<Event>();

    let mut watcher = RecommendedWatcher::new(
        move |res: Result<Event, notify::Error>| {
            if let Ok(event) = res {
                let _ = tx.send(event);
            }
        },
        Config::default(),
    )?;

    let rec_mode = if opts.recursive {
        RecursiveMode::Recursive
    } else {
        RecursiveMode::NonRecursive
    };

    for path in &opts.paths {
        watcher.watch(path, rec_mode)?;
        let display = if opts.recursive {
            format!("{} (recursive)", path.display())
        } else {
            format!("{}", path.display())
        };
        println!("  Watching {}", display);
    }
    println!("  Debounce: {}ms", opts.debounce_ms);

    let debounce = Duration::from_millis(opts.debounce_ms);
    let mut pending: HashMap<PathBuf, WatchEvent> = HashMap::new();
    let mut flush_after = tokio::time::Instant::now();

    loop {
        tokio::select! {
            Some(event) = rx.recv() => {
                for path in &event.paths {
                    if let Ok(meta) = path.metadata() {
                        if meta.is_dir() && !meta.file_type().is_symlink() {
                            continue;
                        }
                    }

                    if !filter.include(path, &event.kind) {
                        continue;
                    }

                    let kind = event_kind_name(&event.kind).to_string();
                    let ts = Local::now().format("%H:%M:%S").to_string();
                    pending.insert(path.clone(), WatchEvent {
                        path: path.clone(),
                        kind,
                        timestamp: ts,
                    });
                    flush_after = tokio::time::Instant::now() + debounce;
                }
            }
            _ = tokio::time::sleep_until(flush_after) => {
                if !pending.is_empty() {
                    flush_events(&pending, &opts, &formatter).await;
                    pending.clear();
                }
                flush_after = tokio::time::Instant::now() + Duration::from_secs(3600);
            }
        }
    }
}

async fn flush_events(
    events: &HashMap<PathBuf, WatchEvent>,
    opts: &WatchOpts,
    formatter: &impl WatchFormatter,
) {
    let mut sorted: Vec<&WatchEvent> = events.values().collect();
    sorted.sort_by(|a, b| a.path.cmp(&b.path));

    for ev in &sorted {
        println!("{}", formatter.format(ev, opts));
    }

    // Run shell command if specified
    if let Some(ref cmd_str) = opts.cmd {
        run_shell_cmd(cmd_str);
    }
}

fn run_shell_cmd(cmd_str: &str) {
    // Use shell on macOS/Linux, cmd on Windows
    let (shell, flag) = if cfg!(target_os = "windows") {
        ("cmd", "/C")
    } else {
        ("sh", "-c")
    };
    match std::process::Command::new(shell)
        .arg(flag)
        .arg(cmd_str)
        .spawn()
    {
        Ok(mut child) => {
            let _ = child.wait();
        }
        Err(e) => eprintln!("[watch] cmd error: {}", e),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_event_kind_names() {
        use notify::event::{CreateKind, ModifyKind, RemoveKind, RenameMode};

        assert_eq!(event_kind_name(&EventKind::Create(CreateKind::File)), "CREATE");
        assert_eq!(event_kind_name(&EventKind::Create(CreateKind::Folder)), "CREATE");
        assert_eq!(event_kind_name(&EventKind::Modify(ModifyKind::Data(notify::event::DataChange::Content))), "MODIFY");
        assert_eq!(event_kind_name(&EventKind::Modify(ModifyKind::Name(RenameMode::To))), "RENAME");
        assert_eq!(event_kind_name(&EventKind::Remove(RemoveKind::File)), "DELETE");
        assert_eq!(event_kind_name(&EventKind::Other), "OTHER");
    }

    #[test]
    fn test_glob_matching() {
        let gs = build_globset(&["*.rs".into(), "*.toml".into()]).unwrap();
        assert!(matches_any(std::path::Path::new("main.rs"), &gs));
        assert!(matches_any(std::path::Path::new("Cargo.toml"), &gs));
        assert!(!matches_any(std::path::Path::new("README.md"), &gs));
    }

    #[test]
    fn test_glob_exclude() {
        let gs = build_globset(&["target/*".into()]).unwrap();
        assert!(matches_any(std::path::Path::new("target/debug/foo"), &gs));
        assert!(!matches_any(std::path::Path::new("src/main.rs"), &gs));
    }

    #[test]
    fn test_empty_globset() {
        let gs = build_globset(&[]).unwrap();
        assert!(!matches_any(std::path::Path::new("any.txt"), &gs));
    }

    #[test]
    fn test_watch_opts_default() {
        let opts = WatchOpts::default();
        assert_eq!(opts.paths, vec![PathBuf::from(".")]);
        assert!(opts.recursive);
        assert_eq!(opts.debounce_ms, 300);
        assert!(opts.patterns.is_empty());
        assert!(opts.excludes.is_empty());
        assert!(opts.cmd.is_none());
        assert!(!opts.json);
        assert_eq!(opts.format, "{event} {path}");
    }

    #[test]
    fn test_event_creation() {
        let ev = WatchEvent {
            path: PathBuf::from("src/main.rs"),
            kind: "MODIFY".into(),
            timestamp: "12:00:00".into(),
        };
        assert_eq!(ev.path.display().to_string(), "src/main.rs");
        assert_eq!(ev.kind, "MODIFY");
    }
}
