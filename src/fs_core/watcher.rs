use crate::model::WorkerEvent;
use crossbeam_channel::{unbounded, RecvTimeoutError, Sender};
use notify::{Event, EventKind, RecommendedWatcher, RecursiveMode, Watcher};
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::thread::{self, JoinHandle};
use std::time::{Duration, Instant};

const DEBOUNCE_WINDOW: Duration = Duration::from_millis(120);

enum WatcherSignal {
    FsEvent(Event),
    Shutdown,
}

/// Watches active pane directories for external filesystem changes via `notify` with ~120ms debounce.
pub struct DirectoryWatcher {
    watcher: RecommendedWatcher,
    watched_panes: Arc<Mutex<HashMap<usize, PathBuf>>>,
    signal_tx: Sender<WatcherSignal>,
    debounce_thread: Option<JoinHandle<()>>,
}

impl DirectoryWatcher {
    pub fn new(tx: Sender<WorkerEvent>, ctx: egui::Context) -> Result<Self, String> {
        let watched_panes: Arc<Mutex<HashMap<usize, PathBuf>>> =
            Arc::new(Mutex::new(HashMap::new()));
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
        let debounce_thread = thread::Builder::new()
            .name("velofm-watcher-debounce".to_string())
            .spawn(move || {
                let mut pending: HashMap<usize, (PathBuf, Instant)> = HashMap::new();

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
                            .map(|(_, deadline)| *deadline)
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
                                let panes = panes_ref.lock().unwrap();
                                let deadline = Instant::now() + DEBOUNCE_WINDOW;
                                for (&pane_id, watched_dir) in panes.iter() {
                                    if event_touches_dir(&ev, watched_dir) {
                                        pending
                                            .insert(pane_id, (watched_dir.clone(), deadline));
                                    }
                                }
                            }
                        }
                    }

                    // Flush any pane whose debounce window has elapsed.
                    let now = Instant::now();
                    let ready_ids: Vec<usize> = pending
                        .iter()
                        .filter_map(|(&pane_id, (_, deadline))| {
                            if now >= *deadline {
                                Some(pane_id)
                            } else {
                                None
                            }
                        })
                        .collect();

                    for pane_id in ready_ids {
                        if let Some((path, _)) = pending.remove(&pane_id) {
                            let still_watching = panes_ref
                                .lock()
                                .unwrap()
                                .get(&pane_id)
                                .is_some_and(|p| paths_equal_ci(p, &path));
                            if still_watching {
                                let _ = tx.send(WorkerEvent::DirChanged { pane_id, path });
                                ctx.request_repaint();
                            }
                        }
                    }
                }
            })
            .map_err(|e| format!("Failed to spawn watcher debounce thread: {e}"))?;

        Ok(Self {
            watcher,
            watched_panes,
            signal_tx,
            debounce_thread: Some(debounce_thread),
        })
    }

    pub fn watch(&mut self, pane_id: usize, path: &Path) -> Result<(), String> {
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

fn paths_equal_ci(a: &Path, b: &Path) -> bool {
    let sa = a.to_string_lossy().trim_end_matches(['\\', '/']).to_string();
    let sb = b.to_string_lossy().trim_end_matches(['\\', '/']).to_string();
    sa.eq_ignore_ascii_case(&sb)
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
}
