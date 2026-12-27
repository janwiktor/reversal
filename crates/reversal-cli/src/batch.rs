// This Source Code Form is subject to the terms of the Mozilla Public License, v. 2.0. If a copy of the MPL was not distributed with this file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! Background work on a list of frames, so the page stays usable and can show progress.

use std::collections::VecDeque;
use std::panic::{catch_unwind, AssertUnwindSafe};
use std::sync::{Arc, Mutex, MutexGuard};

use serde::Serialize;

/// A frame that failed, or finished with something the user should know.
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct Issue {
    pub file: String,
    pub message: String,
}

/// What a frame's work returns: where the result went, and anything to report about it. The default is work
/// that leaves no file and has nothing to report.
#[derive(Default)]
pub struct Done {
    pub path: String,
    pub warning: Option<String>,
}

#[derive(Default, Serialize)]
pub struct Progress {
    /// What's being done, for the page: "save", "roll" (applying a roll's film base) or
    /// "roll-read" (reading each frame's film base first) or "roll-reset".
    pub task: &'static str,
    /// The page's name for this work, see [`Batch::is`]. Empty if it gave none.
    pub id: String,
    pub total: usize,
    pub done: usize,
    /// Frames that failed. A frame with only a warning counts as done.
    pub failed: usize,
    pub active: Vec<String>,
    pub issues: Vec<Issue>,
    pub canceled: bool,
    /// The latest file written.
    pub last_path: Option<String>,
    /// Every file written, for a shell that hands them to other apps.
    pub saved_paths: Vec<String>,
    pub running: bool,
    #[serde(skip)]
    queue: VecDeque<String>,
    #[serde(skip)]
    workers_left: usize,
}

/// Lock, also after a panic elsewhere left the mutex poisoned: a request that failed
/// mustn't take every later one down with it.
pub fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(|e| e.into_inner())
}

#[derive(Clone, Default)]
pub struct Batch(Arc<Mutex<Progress>>);

impl Batch {
    /// Start `work` on `files` with `workers` threads. Refuses while a batch is running.
    pub fn start<F>(&self, files: Vec<String>, workers: usize, work: F) -> Result<(), String>
    where
        F: Fn(&str) -> Result<Done, String> + Send + Sync + 'static,
    {
        self.start_then("save", files, workers, work, || None)
    }

    /// Like [`Batch::start`], with a last step once all frames are through: unless canceled,
    /// `then` runs on the last worker, and an error it returns is reported as an issue.
    pub fn start_then<F, T>(
        &self,
        task: &'static str,
        files: Vec<String>,
        workers: usize,
        work: F,
        then: T,
    ) -> Result<(), String>
    where
        F: Fn(&str) -> Result<Done, String> + Send + Sync + 'static,
        T: FnOnce() -> Option<String> + Send + 'static,
    {
        let workers = workers.max(1).min(files.len());
        {
            let mut progress = lock(&self.0);
            if progress.running {
                return Err("another task is still running".to_string());
            }
            *progress = Progress {
                task,
                total: files.len(),
                running: !files.is_empty(),
                queue: files.into(),
                workers_left: workers,
                ..Progress::default()
            };
        }
        let work = Arc::new(work);
        let then = Arc::new(Mutex::new(Some(then)));
        for _ in 0..workers {
            let (batch, work, then) = (self.clone(), work.clone(), then.clone());
            std::thread::spawn(move || {
                batch.work_through(work.as_ref());
                batch.finish_last(&then);
            });
        }
        Ok(())
    }

    fn work_through<F: Fn(&str) -> Result<Done, String>>(&self, work: &F) {
        while let Some(file) = self.next_file() {
            // A bad file mustn't stop the rest, or leave the batch running for ever.
            let result = catch_unwind(AssertUnwindSafe(|| work(&file)))
                .unwrap_or_else(|_| Err("the conversion failed unexpectedly".to_string()));
            self.finish(&file, result);
        }
    }

    /// An empty queue and no active frames can still leave a worker about to ask for
    /// its first or next frame. It must exit before a new batch can reuse the queue.
    fn finish_last<T: FnOnce() -> Option<String>>(&self, then: &Mutex<Option<T>>) {
        let mut progress = lock(&self.0);
        progress.workers_left -= 1;
        if progress.workers_left != 0 {
            return;
        }
        let Some(then) = lock(then).take() else {
            return;
        };
        let canceled = progress.canceled;
        drop(progress);
        let issue = if canceled {
            None
        } else {
            catch_unwind(AssertUnwindSafe(then))
                .unwrap_or_else(|_| Some("the last step failed unexpectedly".to_string()))
        };
        let mut progress = lock(&self.0);
        if let Some(message) = issue {
            progress.issues.push(Issue {
                file: String::new(),
                message,
            });
        }
        progress.running = false;
    }

    fn next_file(&self) -> Option<String> {
        let mut progress = lock(&self.0);
        let file = progress.queue.pop_front()?;
        progress.active.push(file.clone());
        Some(file)
    }

    fn finish(&self, file: &str, result: Result<Done, String>) {
        let mut progress = lock(&self.0);
        progress.active.retain(|f| f != file);
        let mut report = |message| {
            progress.issues.push(Issue {
                file: file.to_string(),
                message,
            })
        };
        match result {
            Ok(done) => {
                if let Some(warning) = done.warning {
                    report(warning);
                }
                progress.done += 1;
                // Work that writes no file of its own, such as reading a roll, has no path.
                if !done.path.is_empty() {
                    progress.saved_paths.push(done.path.clone());
                    progress.last_path = Some(done.path);
                }
            }
            Err(message) => {
                report(message);
                progress.failed += 1;
            }
        }
    }

    /// Frames being worked on finish; the rest don't start. A save has written each frame it
    /// finished, so stopping it on the last one stops nothing. Other tasks only write in their
    /// last step, which can still be called off while any frame is at work.
    pub fn cancel(&self) {
        let mut progress = lock(&self.0);
        let to_write = progress.task != "save" && !progress.active.is_empty();
        progress.canceled |= to_write || !progress.queue.is_empty();
        progress.queue.clear();
    }

    /// Whether `id` names the latest work, running or not. A late request must not reach the
    /// work that came after its own.
    pub fn is(&self, id: &str) -> bool {
        !id.is_empty() && lock(&self.0).id == id
    }

    pub fn set_id(&self, id: String) {
        lock(&self.0).id = id;
    }

    /// Stop was accepted, but the list may still be offered on reopening.
    pub fn report_stop_error(&self, error: std::io::Error) {
        lock(&self.0).issues.push(Issue {
            file: String::new(),
            message: format!("Could not clear the remaining saves: {error}"),
        });
    }

    pub fn is_running(&self) -> bool {
        lock(&self.0).running
    }

    pub fn status(&self) -> serde_json::Value {
        let progress = lock(&self.0);
        let mut status = serde_json::to_value(&*progress).expect("progress serializes");
        status["queued"] = progress.queue.len().into();
        status
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::mpsc;
    use std::time::Duration;

    fn names(n: usize) -> Vec<String> {
        (0..n).map(|i| format!("f{i}")).collect()
    }

    fn wait(batch: &Batch) -> serde_json::Value {
        for _ in 0..1000 {
            let status = batch.status();
            if status["running"] == false {
                return status;
            }
            std::thread::sleep(Duration::from_millis(2));
        }
        panic!("batch didn't finish");
    }

    #[test]
    fn a_warning_counts_as_done_and_only_a_failure_as_failed() {
        let batch = Batch::default();
        batch
            .start(names(3), 1, |file| match file {
                "f0" => Err("no good".to_string()),
                "f1" => Ok(Done {
                    path: file.to_string(),
                    warning: Some("look again".to_string()),
                }),
                _ => Ok(Done {
                    path: file.to_string(),
                    warning: None,
                }),
            })
            .unwrap();
        let status = wait(&batch);
        assert_eq!(status["done"], 2);
        assert_eq!(status["failed"], 1);
        assert_eq!(status["issues"].as_array().unwrap().len(), 2);
        assert_eq!(status["saved_paths"], serde_json::json!(["f1", "f2"]));
    }

    #[test]
    fn a_bad_frame_is_reported_and_the_rest_still_finish() {
        let batch = Batch::default();
        batch
            .start(names(6), 2, |file| match file {
                "f1" => Err("no good".to_string()),
                "f2" => panic!("boom"),
                _ => Ok(Done {
                    path: format!("{file}.dng"),
                    warning: (file == "f3").then(|| "look again".to_string()),
                }),
            })
            .unwrap();
        let status = wait(&batch);
        assert_eq!(status["total"], 6);
        assert_eq!(status["done"], 4);
        assert_eq!(status["issues"].as_array().unwrap().len(), 3);
        assert_eq!(status["active"].as_array().unwrap().len(), 0);
    }

    #[test]
    fn an_idle_worker_cannot_cross_into_the_next_batch() {
        let batch = Batch::default();
        // One worker got through the whole queue before the other was scheduled.
        *lock(&batch.0) = Progress {
            running: true,
            workers_left: 2,
            ..Progress::default()
        };
        let then = Mutex::new(Some(|| None));
        batch.finish_last(&then);
        assert!(batch.start(names(1), 1, |_| Ok(Done::default())).is_err());
        assert_eq!(batch.next_file(), None);
        batch.finish_last(&then);
        assert!(!batch.is_running());
    }

    #[test]
    fn the_last_step_runs_once_after_all_frames_and_reports_its_error() {
        let batch = Batch::default();
        let done = Arc::new(Mutex::new(0));
        let seen = done.clone();
        let count = Arc::new(Mutex::new(0));
        let runs = count.clone();
        batch
            .start_then(
                "test",
                names(8),
                3,
                move |file| {
                    *seen.lock().unwrap() += 1;
                    Ok(Done {
                        path: file.to_string(),
                        warning: None,
                    })
                },
                move || {
                    *runs.lock().unwrap() += 1;
                    Some("couldn't finish".to_string())
                },
            )
            .unwrap();
        let status = wait(&batch);
        assert_eq!(*done.lock().unwrap(), 8);
        assert_eq!(*count.lock().unwrap(), 1);
        assert_eq!(status["issues"][0]["message"], "couldn't finish");
    }

    #[test]
    fn frames_already_in_progress_are_no_longer_queued() {
        let batch = Batch::default();
        let (started, active) = mpsc::channel();
        let (release, gate) = mpsc::channel();
        let gate = Mutex::new(gate);
        batch
            .start(names(2), 2, move |_| {
                started.send(()).unwrap();
                gate.lock().unwrap().recv().unwrap();
                Ok(Done::default())
            })
            .unwrap();
        for _ in 0..2 {
            active.recv_timeout(Duration::from_secs(2)).unwrap();
        }
        let status = batch.status();
        assert_eq!(status["queued"], 0);
        assert_eq!(status["running"], true);
        batch.cancel();
        release.send(()).unwrap();
        release.send(()).unwrap();
        let status = wait(&batch);
        assert_eq!(status["done"], 2);
        assert_eq!(status["canceled"], false);
    }

    #[test]
    fn cancel_on_the_last_frame_calls_off_the_last_step_but_not_a_save() {
        for (task, stopped) in [("roll", true), ("roll-reset", true), ("save", false)] {
            let batch = Batch::default();
            let (release, gate) = mpsc::channel::<()>();
            let gate = Mutex::new(gate);
            let (wrote, written) = mpsc::channel();
            let work = move |_: &str| {
                gate.lock().unwrap().recv().unwrap();
                Ok(Done::default())
            };
            let last = move || {
                wrote.send(()).unwrap();
                None
            };
            batch.start_then(task, names(1), 1, work, last).unwrap();
            while batch.status()["active"].as_array().unwrap().is_empty() {
                std::thread::yield_now();
            }
            batch.cancel();
            release.send(()).unwrap();
            assert_eq!(wait(&batch)["canceled"], stopped, "{task}");
            assert_eq!(written.try_recv().is_err(), stopped, "{task}");
        }
    }

    #[test]
    fn cancel_stops_frames_that_havent_started_and_allows_a_new_batch() {
        let batch = Batch::default();
        let (release, gate) = mpsc::channel::<()>();
        let gate = Mutex::new(gate);
        batch
            .start(names(5), 1, move |file| {
                gate.lock().unwrap().recv().unwrap();
                Ok(Done {
                    path: file.to_string(),
                    warning: None,
                })
            })
            .unwrap();
        while batch.status()["active"].as_array().unwrap().is_empty() {
            std::thread::yield_now();
        }
        assert_eq!(batch.status()["queued"], 4);
        assert!(batch
            .start(names(1), 1, |_| Err("refused".to_string()))
            .is_err());
        batch.cancel();
        assert_eq!(batch.status()["queued"], 0);
        release.send(()).unwrap();
        let status = wait(&batch);
        assert_eq!(status["done"], 1);
        assert_eq!(status["canceled"], true);
        batch
            .start(names(2), 1, |file| {
                Ok(Done {
                    path: file.to_string(),
                    warning: None,
                })
            })
            .unwrap();
        assert_eq!(wait(&batch)["done"], 2);
    }
}
