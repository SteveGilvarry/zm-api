//! The alarm of a monitor zm-next captures. zmc keeps a monitor's alarm state in
//! shared memory and takes orders there. A zm-next worker reports the state over
//! its socket and takes the `trigger` command (zm-next
//! `docs/Worker_Control_Protocol.md`, "Trigger and alarm state").

use std::collections::HashMap;
use std::time::Duration;

use serde_json::json;

use crate::error::{AppError, AppResult};
use crate::server::state::AppState;
use crate::streaming::source::command::CommandError;
use crate::streaming::source::worker_status::WorkerAlarm;

/// How long a worker gets to answer. It answers at once or is not there.
const ANSWER_WITHIN: Duration = Duration::from_secs(3);

/// What to tell the worker, in its words. zm-api's `off` cancels a forced
/// alarm, as `cancel` does. The worker's `off` holds alarms off.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Order {
    /// Alarm until cancelled.
    Force { cause: String, score: u32 },
    /// No alarms until cancelled.
    Disable,
    /// Back to following what the camera sees.
    Cancel,
}

/// The monitors whose alarms are held off, and the worker process that was told
/// to. The worker doesn't report it, and forgets it when it exits.
#[derive(Default)]
pub struct HeldOff(std::sync::Mutex<HashMap<u32, u32>>);

impl HeldOff {
    fn set(&self, monitor_id: u32, worker: Option<u32>) {
        let mut held = self.0.lock().unwrap_or_else(|p| p.into_inner());
        match worker {
            Some(pid) => held.insert(monitor_id, pid),
            None => held.remove(&monitor_id),
        };
    }

    fn by(&self, monitor_id: u32) -> Option<u32> {
        let held = self.0.lock().unwrap_or_else(|p| p.into_inner());
        held.get(&monitor_id).copied()
    }
}

/// The alarm state, or `None` while there is no worker to ask.
pub fn current(state: &AppState, monitor_id: u32) -> Option<WorkerAlarm> {
    state
        .source_router
        .as_ref()?
        .worker_status(monitor_id)?
        .alarm()
}

/// Whether the monitor's alarms are held off.
pub async fn held_off(state: &AppState, monitor_id: u32) -> bool {
    match state.alarms_held_off.by(monitor_id) {
        Some(pid) => worker_pid(state, monitor_id).await == Some(pid),
        None => false,
    }
}

async fn worker_pid(state: &AppState, monitor_id: u32) -> Option<u32> {
    let manager = state.daemon_manager.as_ref()?;
    manager.zmnext_worker_status(monitor_id).await?.pid
}

/// Give the monitor's worker an order and wait until it has taken it.
pub async fn send(state: &AppState, monitor_id: u32, order: Order) -> AppResult<()> {
    let router = state.source_router.as_ref().ok_or_else(|| {
        AppError::ServiceUnavailableError(
            "live streaming is disabled, so there is no connection to the zm-next worker".into(),
        )
    })?;
    let mut command = json!({ "cmd": "trigger" });
    command["action"] = match &order {
        Order::Force { cause, score } => {
            command["cause"] = json!(cause);
            command["score"] = json!((*score).min(255));
            "on".into()
        }
        Order::Disable => "off".into(),
        Order::Cancel => "cancel".into(),
    };
    // Before the command: a worker that dies on it must not be taken for the
    // next one.
    let worker = worker_pid(state, monitor_id).await;
    router
        .send_control(monitor_id, command, ANSWER_WITHIN)
        .await
        .map_err(|e| refused(monitor_id, e))?;
    state.alarms_held_off.set(
        monitor_id,
        worker.filter(|_| matches!(order, Order::Disable)),
    );
    Ok(())
}

fn refused(monitor_id: u32, error: CommandError) -> AppError {
    AppError::ServiceUnavailableError(match error {
        CommandError::NotConnected(_)
        | CommandError::Disconnected
        | CommandError::Timeout(_)
        | CommandError::NoResult(_) => {
            format!("monitor {monitor_id}'s zm-next worker is not running or not answering")
        }
        // A worker from before the trigger command.
        CommandError::Refused { message, .. } if message.starts_with("unknown_command") => {
            format!("monitor {monitor_id}'s zm-next is too old to force or cancel alarms")
        }
        other => other.to_string(),
    })
}
