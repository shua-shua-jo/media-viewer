//! Scanning a folder on a background thread, so a huge tree or a slow network drive never freezes
//! the window.
//!
//! `load_folder` starts a job and `poll_scan` runs once per frame and applies the result when it
//! arrives. Until then the previous folder stays on screen and usable. Starting another scan, or
//! cancelling, drops the running job, which tells its thread to stop.

use std::collections::HashSet;
use std::io;
use std::path::PathBuf;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::mpsc::{self, Receiver, TryRecvError};
use std::time::Duration;

use super::App;
use crate::config::{MAX_SCAN_FILES, SCAN_STATUS_REFRESH_MS};
use crate::media::{self, Scan, Sort};

/// What the scan thread sends back: the (already sorted) files and the favorites on disk.
struct Done {
    scan: io::Result<Scan>,
    favs: HashSet<PathBuf>,
}

/// Sets the flag when dropped, so a job that is replaced or cancelled stops its thread.
struct CancelOnDrop(Arc<AtomicBool>);

impl Drop for CancelOnDrop {
    fn drop(&mut self) {
        self.0.store(true, Ordering::Relaxed);
    }
}

/// A scan that is running (or has just finished and is waiting to be applied).
pub(super) struct ScanJob {
    folder: PathBuf,
    rx: Receiver<Done>,
    progress: Arc<AtomicUsize>,
    /// The sort order the thread used; if the user changed it meanwhile, we sort again.
    sort: Sort,
    /// A file to jump to once the list is ready (opened from Explorer, or kept across a rescan).
    select: Option<PathBuf>,
    /// Whether to report "Opened <name>." in the status bar after jumping to `select`.
    announce: bool,
    _cancel: CancelOnDrop,
}

impl App {
    /// Starts scanning `folder` in the background, replacing any scan already running.
    /// The folder on screen is replaced only when the new scan finishes.
    pub(super) fn start_scan(&mut self, folder: PathBuf, select: Option<PathBuf>, announce: bool) {
        let cancel = Arc::new(AtomicBool::new(false));
        let progress = Arc::new(AtomicUsize::new(0));
        let (tx, rx) = mpsc::channel();

        let recursive = self.include_subfolders;
        let sort = self.sort;
        let ctx = self.ctx.clone();

        let spawned = std::thread::Builder::new()
            .name("folder-scan".into())
            .spawn({
                let folder = folder.clone();
                let cancel = Arc::clone(&cancel);
                let progress = Arc::clone(&progress);
                move || {
                    let scan = match media::scan_cancellable(
                        &folder,
                        recursive,
                        MAX_SCAN_FILES,
                        &cancel,
                        &progress,
                    ) {
                        Ok(None) => return, // cancelled: nobody is waiting for an answer
                        Ok(Some(mut scan)) => {
                            // The scan already sorts by name, so only other orders need work.
                            if sort != Sort::NameAsc {
                                media::sort_media(&mut scan.items, sort);
                            }
                            Ok(scan)
                        }
                        Err(e) => Err(e),
                    };
                    let favs = media::load_favs(&folder);
                    if cancel.load(Ordering::Relaxed) {
                        return;
                    }
                    if tx.send(Done { scan, favs }).is_ok() {
                        ctx.request_repaint();
                    }
                }
            });

        match spawned {
            Ok(_) => {
                // Replacing the old job (if any) drops it, which cancels its thread.
                self.scan = Some(ScanJob {
                    folder,
                    rx,
                    progress,
                    sort,
                    select,
                    announce,
                    _cancel: CancelOnDrop(cancel),
                });
                self.ctx.request_repaint();
            }
            Err(e) => self.status = format!("Could not start scanning: {e}"),
        }
    }

    /// Files found so far, while a scan is running.
    pub(super) fn scan_progress(&self) -> Option<usize> {
        self.scan
            .as_ref()
            .map(|job| job.progress.load(Ordering::Relaxed))
    }

    /// The folder being scanned if there is a scan, otherwise the open folder.
    pub(super) fn scan_target(&self) -> Option<PathBuf> {
        match &self.scan {
            Some(job) => Some(job.folder.clone()),
            None => self.folder.clone(),
        }
    }

    /// Stops the running scan; whatever was on screen stays.
    pub(super) fn cancel_scan(&mut self) {
        if self.scan.take().is_some() {
            self.status = "Scan cancelled.".into();
        }
    }

    /// Called once per frame: applies the scan result if it has arrived.
    pub(super) fn poll_scan(&mut self) {
        let outcome = match &self.scan {
            Some(job) => job.rx.try_recv(),
            None => return,
        };
        match outcome {
            Ok(done) => {
                if let Some(job) = self.scan.take() {
                    self.finish_scan(job, done);
                }
            }
            Err(TryRecvError::Empty) => {
                // Still working: come back soon so the count in the status bar keeps moving.
                self.ctx
                    .request_repaint_after(Duration::from_millis(SCAN_STATUS_REFRESH_MS));
            }
            Err(TryRecvError::Disconnected) => {
                self.scan = None;
                self.status = "The folder scan stopped unexpectedly.".into();
            }
        }
    }

    /// Replaces the list on screen with a finished scan.
    fn finish_scan(&mut self, job: ScanJob, done: Done) {
        let ScanJob {
            folder,
            sort,
            select,
            announce,
            ..
        } = job;

        self.all = match done.scan {
            Ok(scan) => {
                self.status = if scan.truncated {
                    format!(
                        "Showing the first {} files; there are more than that.",
                        scan.items.len()
                    )
                } else {
                    format!("{} files loaded.", scan.items.len())
                };
                scan.items
            }
            Err(e) => {
                self.status = format!("Could not read folder: {e}");
                Vec::new()
            }
        };
        if sort != self.sort {
            media::sort_media(&mut self.all, self.sort); // the order was changed during the scan
        }
        self.favs = done.favs;
        self.folder = Some(folder);
        self.rotations.clear();
        self.cache.clear();
        self.failed.clear();
        self.last_wanted.clear();
        self.shown = None;
        self.index = 0;
        self.apply_filter(None);

        let Some(path) = select else {
            return;
        };
        let found = self.position_of(&path);
        if let Some(i) = found {
            self.index = i;
        }
        if announce {
            let name = path
                .file_name()
                .map(|n| n.to_string_lossy().to_string())
                .unwrap_or_default();
            self.status = if found.is_some() {
                format!("Opened {name}.")
            } else {
                format!("{name} isn't a supported photo or video; showing its folder.")
            };
        }
    }

    /// Tests only: waits for the running scan and applies it, as `poll_scan` would.
    #[cfg(test)]
    pub(super) fn wait_scan(&mut self) {
        if let Some(job) = self.scan.take()
            && let Ok(done) = job.rx.recv()
        {
            self.finish_scan(job, done);
        }
    }
}
