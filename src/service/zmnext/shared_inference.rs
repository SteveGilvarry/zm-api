//! What `[zmnext.share_inference].enabled = "auto"` does once workers run.
//!
//! A worker that sends its detections to `zm-infer` has no model of its own, so
//! while `zm-infer` is down it detects nothing. Nobody asked for shared
//! inference under `"auto"`, so a worker it keeps failing is restarted with its
//! own model. `zm-infer` is stopped once no worker uses it.

use std::collections::HashMap;
use std::sync::Arc;
use std::time::{Duration, Instant};

use crate::daemon::DaemonManager;
use crate::streaming::source::SourceRouter;

const EVERY: Duration = Duration::from_secs(10);
/// How long a worker goes without detections before it gets its own model.
/// `zm-infer` can take 40 s to load one the first time.
const PATIENCE: Duration = Duration::from_secs(120);
/// How long it has to work again for the trouble before to be forgotten. A
/// `zm-infer` that crashes over and over works for a moment each time.
const RECOVERED: Duration = Duration::from_secs(60);
/// The name a worker reports `zm-infer` under.
const COMPONENT: &str = "zm-infer";

/// How long `zm-infer` has been failing one worker.
#[derive(Default)]
struct Trouble {
    since: Option<Instant>,
    fine_since: Option<Instant>,
}

impl Trouble {
    /// Take in how it is now. `true` when the worker has waited long enough.
    fn note(&mut self, failing: bool, now: Instant) -> bool {
        if failing {
            self.fine_since = None;
            now.duration_since(*self.since.get_or_insert(now)) >= PATIENCE
        } else {
            if now.duration_since(*self.fine_since.get_or_insert(now)) >= RECOVERED {
                self.since = None;
            }
            false
        }
    }
}

pub struct Watch {
    manager: Arc<DaemonManager>,
    router: Option<Arc<SourceRouter>>,
    trouble: HashMap<u32, Trouble>,
    unused_since: Option<Instant>,
}

impl Watch {
    pub fn new(manager: Arc<DaemonManager>, router: Option<Arc<SourceRouter>>) -> Self {
        Self {
            manager,
            router,
            trouble: HashMap::new(),
            unused_since: None,
        }
    }

    pub fn spawn(mut self) {
        tokio::spawn(async move {
            let mut ticker = tokio::time::interval(EVERY);
            ticker.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Delay);
            loop {
                ticker.tick().await;
                self.check(Instant::now()).await;
            }
        });
    }

    /// Look at every worker that uses `zm-infer` once.
    pub async fn check(&mut self, now: Instant) {
        let monitors = self.manager.shared_inference_monitors().await;
        self.trouble.retain(|id, _| monitors.contains(id));
        if monitors.is_empty() {
            if now.duration_since(*self.unused_since.get_or_insert(now)) >= RECOVERED {
                if let Err(e) = self.manager.stop_unused_infer_daemon().await {
                    tracing::warn!("Can't stop zm-infer: {e}");
                }
            }
            return;
        }
        self.unused_since = None;

        let running = self.manager.infer_daemon_running().await;
        for id in monitors {
            let failing = !running || self.reports_trouble(id);
            if !self.trouble.entry(id).or_default().note(failing, now) {
                continue;
            }
            tracing::error!(
                "zm-infer has not worked for monitor {id} for {} seconds. Restarting its worker \
                 with its own model, which uses more memory. Shared inference is tried again when \
                 zm-api restarts; set zmnext.share_inference.enabled = false to turn it off",
                PATIENCE.as_secs()
            );
            if let Err(e) = self.manager.stop_sharing_inference(id).await {
                tracing::error!("Can't restart monitor {id}'s worker: {e}");
            }
        }
    }

    fn reports_trouble(&self, monitor_id: u32) -> bool {
        self.router
            .as_ref()
            .and_then(|r| r.worker_status(monitor_id))
            .is_some_and(|w| w.degraded.contains_key(COMPONENT))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_lasting_trouble_counts() {
        let start = Instant::now();
        let at = |s| start + Duration::from_secs(s);

        // A slow first load, then fine.
        let mut t = Trouble::default();
        assert!(!t.note(true, at(0)));
        assert!(!t.note(true, at(50)));
        assert!(!t.note(false, at(60)));
        assert!(!t.note(false, at(120)));
        assert!(!t.note(true, at(130)), "a new trouble starts from nothing");
        assert!(!t.note(true, at(240)));
        assert!(t.note(true, at(250)));

        // A crash loop, up for ten seconds at a time.
        let mut t = Trouble::default();
        let gave_up = (0..30).find(|i| t.note(i % 2 == 0, at(i * 10)));
        assert_eq!(gave_up, Some(12));
    }
}
