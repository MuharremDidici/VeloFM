use crate::model::WorkerEvent;
use crossbeam_channel::{unbounded, RecvTimeoutError, Sender};
use notify::{Event, EventKind, RecommendedWatcher, RecursiveMode, Watcher};
use std::collections::HashMap;
use std::path::{Component, Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use std::thread::{self, JoinHandle};
use std::time::{Duration, Instant};

const DEFAULT_DEBOUNCE_MS: u64 = 120;
const MAX_COALESCE_WINDOW: Duration = Duration::from_millis(600);
const DEFAULT_SELF_WRITE_COOLDOWN: Duration = Duration::from_millis(350);

enum WatcherSignal {
    FsEvent(Event),
    Shutdown,
}

struct PendingChange {
    path: PathBuf,
    first_seen: Instant,
    deadline: Instant,
}

/// Watches active pane directories for external filesystem changes via `notify` with
/// configurable debounce, event coalescing, and self-write cooldown suppression.
pub struct DirectoryWatcher {
    watcher: RecommendedWatcher,
    watched_panes: Arc<Mutex<HashMap<usize, PathBuf>>>,
    suppressed_dirs: Arc<Mutex<Vec<(PathBuf, Instant)>>>,
    debounce_ms: Arc<AtomicU64>,
    signal_tx: Sender<WatcherSignal>,
    debounce_thread: Option<JoinHandle<()>>,
}

impl DirectoryWatcher {
    pub fn new(tx: Sender<WorkerEvent>, ctx: egui::Context) -> Result<Self, String> {
        Self::with_debounce_ms(tx, ctx, DEFAULT_DEBOUNCE_MS)
    }

    pub fn with_debounce_ms(
        tx: Sender<WorkerEvent>,
        ctx: egui::Context,
        debounce_ms: u64,
    ) -> Result<Self, String> {
        let watched_panes: Arc<Mutex<HashMap<usize, PathBuf>>> =
            Arc::new(Mutex::new(HashMap::new()));
        let suppressed_dirs: Arc<Mutex<Vec<(PathBuf, Instant)>>> =
            Arc::new(Mutex::new(Vec::new()));
        let debounce_ms = Arc::new(AtomicU64::new(debounce_ms.clamp(30, 5000)));
        let (signal_tx, signal_rx) = unbounded::<WatcherSignal>();

        let event_tx = signal_tx.clone();
        let watcher = notify::recommended_watcher(move |res: notify::Result<Event>| {
            if let Ok(ev) = res {
                if !matches!(ev.kind, EventKind::Access(_)) {
                    let _ = event_tx.send(WatcherSignal::FsEvent(ev));
                }
            }
        })
        .map_err(|e| format!("Failed to initialize filesystem watcher: {e}"))?;

        let panes_ref = Arc::clone(&watched_panes);
        let suppressed_ref = Arc::clone(&suppressed_dirs);
        let debounce_ref = Arc::clone(&debounce_ms);

        let debounce_thread = thread::Builder::new()
            .name("velofm-watcher-debounce".to_string())
            .spawn(move || {
                let mut pending: HashMap<usize, PendingChange> = HashMap::new();

                loop {
                    let next_signal = if pending.is_empty() {
                        // Zero idle CPU: park until a filesystem event or shutdown arrives.
                        match signal_rx.recv() {
                            Ok(sig) => Some(sig),
                            Err(_) => break,
                        }
                    } else {
                        let now = Instant::now();
                        let next_deadline = pending
                            .values()
                            .map(|entry| entry.deadline)
                            .min()
                            .unwrap_or(now);
                        let timeout = next_deadline.saturating_duration_since(now);
                        match signal_rx.recv_timeout(timeout) {
                            Ok(sig) => Some(sig),
                            Err(RecvTimeoutError::Timeout) => None,
                            Err(RecvTimeoutError::Disconnected) => break,
                        }
                    };

                    if let Some(sig) = next_signal {
                        match sig {
                            WatcherSignal::Shutdown => break,
                            WatcherSignal::FsEvent(ev) => {
                                let now = Instant::now();
                                let debounce_window =
                                    Duration::from_millis(debounce_ref.load(Ordering::Relaxed));

                                let panes = panes_ref.lock().unwrap();
                                let mut suppressed = suppressed_ref.lock().unwrap();
                                suppressed.retain(|(_, until)| *until > now);

                                for (&pane_id, watched_dir) in panes.iter() {
                                    if suppressed
                                        .iter()
                                        .any(|(dir, _)| paths_equal_ci(dir, watched_dir))
                                    {
                                        continue;
                                    }
                                    if event_touches_dir(&ev, watched_dir) {
                                        pending
                                            .entry(pane_id)
                                            .and_modify(|entry| {
                                                let max_deadline =
                                                    entry.first_seen + MAX_COALESCE_WINDOW;
                                                entry.deadline =
                                                    (now + debounce_window).min(max_deadline);
                                            })
                                            .or_insert_with(|| PendingChange {
                                                path: watched_dir.clone(),
                                                first_seen: now,
                                                deadline: now + debounce_window,
                                            });
                                    }
                                }
                            }
                        }
                    }

                    // Flush any pane whose debounce/coalesce window has elapsed.
                    let now = Instant::now();
                    let ready_ids: Vec<usize> = pending
                        .iter()
                        .filter_map(|(&pane_id, entry)| {
                            if now >= entry.deadline {
                                Some(pane_id)
                            } else {
                                None
                            }
                        })
                        .collect();

                    let mut emitted_any = false;
                    for pane_id in ready_ids {
                        if let Some(entry) = pending.remove(&pane_id) {
                            let still_watching = panes_ref
                                .lock()
                                .unwrap()
                                .get(&pane_id)
                                .is_some_and(|p| paths_equal_ci(p, &entry.path));
                            let is_suppressed = {
                                let mut suppressed = suppressed_ref.lock().unwrap();
                                suppressed.retain(|(_, until)| *until > now);
                                suppressed
                                    .iter()
                                    .any(|(dir, _)| paths_equal_ci(dir, &entry.path))
                            };
                            if still_watching && !is_suppressed {
                                let _ = tx.send(WorkerEvent::DirChanged {
                                    pane_id,
                                    path: entry.path,
                                });
                                emitted_any = true;
                            }
                        }
                    }

                    // Only request UI repaint when actual relevant FS changes passed debounce.
                    if emitted_any {
                        ctx.request_repaint();
                    }
                }
            })
            .map_err(|e| format!("Failed to spawn watcher debounce thread: {e}"))?;

        Ok(Self {
            watcher,
            watched_panes,
            suppressed_dirs,
            debounce_ms,
            signal_tx,
            debounce_thread: Some(debounce_thread),
        })
    }

    /// Updates the debounce window (in milliseconds, clamped to `[30, 5000]`).
    pub fn set_debounce_ms(&self, ms: u64) {
        self.debounce_ms.store(ms.clamp(30, 5000), Ordering::Relaxed);
    }

    /// Suppresses watcher `DirChanged` notifications for `dir` for a brief cooldown window
    /// after VeloFM performs its own filesystem mutation (prevents redundant double rescans).
    pub fn suppress_dir(&self, dir: &Path) {
        self.suppress_dir_for(dir, DEFAULT_SELF_WRITE_COOLDOWN);
    }

    /// Suppresses watcher `DirChanged` notifications for `dir` for `duration`.
    pub fn suppress_dir_for(&self, dir: &Path, duration: Duration) {
        let now = Instant::now();
        let until = now + duration;
        let mut suppressed = self.suppressed_dirs.lock().unwrap();
        suppressed.retain(|(_, exp)| *exp > now);
        if let Some((_, existing_until)) = suppressed
            .iter_mut()
            .find(|(existing_dir, _)| paths_equal_ci(existing_dir, dir))
        {
            if until > *existing_until {
                *existing_until = until;
            }
        } else {
            suppressed.push((dir.to_path_buf(), until));
        }
    }

    pub fn watch(&mut self, pane_id: usize, path: &Path) -> Result<(), String> {
        if crate::model::unc_server_root(path).is_some() {
            self.unwatch_pane(pane_id);
            return Ok(());
        }
        if !path.is_dir() {
            return Err(format!("Cannot watch non-directory {}", path.display()));
        }

        let prev = {
            let panes = self.watched_panes.lock().unwrap();
            panes.get(&pane_id).cloned()
        };

        if let Some(ref old_path) = prev {
            if paths_equal_ci(old_path, path) {
                return Ok(());
            }
        }

        self.unwatch_pane(pane_id);

        self.watcher
            .watch(path, RecursiveMode::NonRecursive)
            .map_err(|e| format!("Failed to watch {}: {e}", path.display()))?;

        self.watched_panes
            .lock()
            .unwrap()
            .insert(pane_id, path.to_path_buf());
        Ok(())
    }

    pub fn unwatch_pane(&mut self, pane_id: usize) {
        let old_path = {
            let mut panes = self.watched_panes.lock().unwrap();
            panes.remove(&pane_id)
        };

        if let Some(path) = old_path {
            let still_used = {
                let panes = self.watched_panes.lock().unwrap();
                panes.values().any(|p| paths_equal_ci(p, &path))
            };
            if !still_used {
                let _ = self.watcher.unwatch(&path);
            }
        }
    }
}

impl Drop for DirectoryWatcher {
    fn drop(&mut self) {
        let _ = self.signal_tx.send(WatcherSignal::Shutdown);
        if let Some(handle) = self.debounce_thread.take() {
            let _ = handle.join();
        }
    }
}

fn is_git_internal_path(p: &Path) -> bool {
    p.components()
        .any(|c| c.as_os_str().eq_ignore_ascii_case(".git"))
}

fn event_touches_dir(ev: &Event, watched_dir: &Path) -> bool {
    if matches!(ev.kind, notify::EventKind::Access(_)) {
        return false;
    }
    ev.paths.iter().any(|p| {
        if is_git_internal_path(p) {
            return false;
        }
        paths_equal_ci(p, watched_dir)
            || p.parent()
                .is_some_and(|parent| paths_equal_ci(parent, watched_dir))
    })
}

fn component_eq_ci(a: Component<'_>, b: Component<'_>) -> bool {
    match (a.as_os_str().to_str(), b.as_os_str().to_str()) {
        (Some(sa), Some(sb)) => {
            if sa.is_ascii() && sb.is_ascii() {
                sa.eq_ignore_ascii_case(sb)
            } else {
                let mut ca = sa.chars().flat_map(char::to_lowercase);
                let mut cb = sb.chars().flat_map(char::to_lowercase);
                loop {
                    match (ca.next(), cb.next()) {
                        (Some(xa), Some(xb)) if xa == xb => continue,
                        (None, None) => return true,
                        _ => return false,
                    }
                }
            }
        }
        _ => a.as_os_str().eq_ignore_ascii_case(b.as_os_str()),
    }
}

/// Zero-allocation case-insensitive path comparison across components.
pub fn paths_equal_ci(a: &Path, b: &Path) -> bool {
    let mut ca = a.components();
    let mut cb = b.components();
    loop {
        match (ca.next(), cb.next()) {
            (Some(xa), Some(xb)) => {
                if !component_eq_ci(xa, xb) {
                    return false;
                }
            }
            (None, None) => return true,
            _ => return false,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crossbeam_channel::unbounded;
    use std::fs;
    use std::time::{SystemTime, UNIX_EPOCH};

    fn make_temp_dir(label: &str) -> PathBuf {
        let nanos = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap_or_default()
            .as_nanos();
        let dir = std::env::temp_dir().join(format!(
            "velofm_watcher_test_{label}_{}_{nanos}",
            std::process::id()
        ));
        fs::create_dir_all(&dir).expect("create temp dir");
        dir
    }

    #[test]
    fn watcher_debounces_and_emits_dir_changed() {
        let dir = make_temp_dir("debounce");
        let (tx, rx) = unbounded();
        let mut watcher = DirectoryWatcher::new(tx, egui::Context::default()).expect("new watcher");
        watcher.watch(0, &dir).expect("watch dir");

        // Trigger multiple rapid writes inside the 120ms debounce window.
        fs::write(dir.join("one.txt"), b"1").unwrap();
        fs::write(dir.join("two.txt"), b"2").unwrap();

        let ev = rx.recv_timeout(Duration::from_secs(3)).expect("DirChanged");
        match ev {
            WorkerEvent::DirChanged { pane_id, path } => {
                assert_eq!(pane_id, 0);
                assert!(paths_equal_ci(&path, &dir));
            }
            other => panic!("unexpected event: {other:?}"),
        }

        drop(watcher);
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn event_touches_dir_ignores_git_internals() {
        let dir = PathBuf::from(r"C:\repo");
        let git_ev = Event {
            kind: notify::EventKind::Modify(notify::event::ModifyKind::Any),
            paths: vec![dir.join(".git"), dir.join(".git").join("index")],
            attrs: Default::default(),
        };
        assert!(!event_touches_dir(&git_ev, &dir));

        let normal_ev = Event {
            kind: notify::EventKind::Modify(notify::event::ModifyKind::Any),
            paths: vec![dir.join("Cargo.toml")],
            attrs: Default::default(),
        };
        assert!(event_touches_dir(&normal_ev, &dir));
    }

    #[test]
    fn paths_equal_ci_handles_case_and_trailing_slash() {
        assert!(paths_equal_ci(
            Path::new(r"C:\Work\VeloFM\"),
            Path::new(r"c:/work/velofm")
        ));
        assert!(!paths_equal_ci(
            Path::new(r"C:\Work\VeloFM"),
            Path::new(r"C:\Work\Other")
        ));
    }
}
