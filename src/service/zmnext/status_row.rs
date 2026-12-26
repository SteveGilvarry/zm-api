//! The `Monitor_Status` rows of the monitors zm-next captures. zmc writes its
//! own; a zm-next worker has no database, so zm-api writes the row for it.
//! ZoneMinder's console and filters read it, and the audit
//! (`service::maintenance::audit`) takes a monitor with no fresh `Connected`
//! row for one that has stopped recording.

use std::sync::Arc;
use std::time::Duration;

use rust_decimal::Decimal;
use sea_orm::DatabaseConnection;

use crate::daemon::{process::ProcessState, DaemonManager};
use crate::entity::sea_orm_active_enums::Status;
use crate::error::AppResult;
use crate::repo;
use crate::streaming::source::protocol::WorkerRates;
use crate::streaming::source::SourceRouter;

/// zmc's interval. zmstats drops a row not written for a minute.
const EVERY: Duration = Duration::from_secs(10);

pub struct StatusRows {
    db: Arc<DatabaseConnection>,
    manager: Arc<DaemonManager>,
    router: Option<Arc<SourceRouter>>,
}

impl StatusRows {
    pub fn new(
        db: Arc<DatabaseConnection>,
        manager: Arc<DaemonManager>,
        router: Option<Arc<SourceRouter>>,
    ) -> Self {
        Self {
            db,
            manager,
            router,
        }
    }

    pub fn spawn(self) {
        tokio::spawn(async move {
            let mut ticker = tokio::time::interval(EVERY);
            ticker.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Delay);
            loop {
                ticker.tick().await;
                if let Err(e) = self.write().await {
                    tracing::warn!("Can't write the zm-next monitors' status: {e}");
                }
            }
        });
    }

    /// Write the row of every zm-next monitor this server runs.
    pub async fn write(&self) -> AppResult<()> {
        let switched = repo::zmnext_monitor::enabled_ids(self.db.as_ref()).await?;
        if switched.is_empty() {
            return Ok(());
        }
        for (id, server) in repo::monitors::servers_of(self.db.as_ref(), &switched).await? {
            if crate::cluster::owner(self.manager.server_id(), server)
                == crate::cluster::Owner::Here
            {
                let (status, rates) = self.status(id).await;
                repo::monitor_status::report(
                    self.db.as_ref(),
                    id,
                    status,
                    fps(rates.capture_milli_fps),
                    fps(rates.analysis_milli_fps),
                )
                .await?;
            }
        }
        Ok(())
    }

    /// In zmc's words: `Running` is a process with no camera yet. The rates are
    /// zero until there is one.
    async fn status(&self, monitor_id: u32) -> (Status, WorkerRates) {
        let process = self.manager.zmnext_worker_status(monitor_id).await;
        if process.is_none_or(|p| p.state != ProcessState::Running) {
            return (Status::NotRunning, WorkerRates::default());
        }
        let worker = self
            .router
            .as_ref()
            .and_then(|r| r.worker_status(monitor_id));
        match worker {
            Some(w) if w.is_capturing() => (Status::Connected, w.rates),
            _ => (Status::Running, WorkerRates::default()),
        }
    }
}

/// Two decimal places, which is what the columns hold.
fn fps(milli: u32) -> Decimal {
    Decimal::new(milli.into(), 3).round_dp(2)
}
