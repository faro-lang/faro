//! Busy-safe soft eviction of warm idle chat session actors.

use std::time::{Duration, SystemTime, UNIX_EPOCH};

use crate::agent_tools::has_pending_for_agent;
use crate::api::{AgentService, ChatSessionCatalogService, WorkspaceLiveIndex};
use crate::config::AppConfig;
use crate::registry::ActorRegistry;
use crate::CoreError;

const REAPER_TICK: Duration = Duration::from_secs(30);

/// Spawn the idle reaper on the current Tokio/Actix runtime (ChatWorker system).
///
/// Soft-stops warm actors that are past `idle_timeout_minutes` and not busy
/// (no in-flight turn, no stream task, no pending tool permission).
pub fn spawn_session_idle_reaper() {
    actix_rt::spawn(async move {
        loop {
            tokio::time::sleep(REAPER_TICK).await;
            if let Err(error) = reap_idle_sessions_once().await {
                tracing::warn!(
                    event_name = "core.session.idle_reaper.error",
                    error = %error,
                    "idle reaper tick failed"
                );
            }
        }
    });
}

/// Soft-evict warm idle sessions once. Reads timeout from [`AppConfig`].
pub(crate) async fn reap_idle_sessions_once() -> Result<(), CoreError> {
    let timeout_minutes = AppConfig::global().agent.idle_timeout_minutes;
    reap_idle_sessions_with_timeout(timeout_minutes).await
}

/// Soft-evict warm idle sessions using an explicit timeout (minutes).
///
/// `timeout_minutes == 0` disables reaping (early return).
pub(crate) async fn reap_idle_sessions_with_timeout(
    timeout_minutes: u64,
) -> Result<(), CoreError> {
    if timeout_minutes == 0 {
        return Ok(());
    }

    let timeout = Duration::from_secs(timeout_minutes.saturating_mul(60));
    let now = SystemTime::now();
    let agents = WorkspaceLiveIndex::all_agents()?;

    for agent_id in agents {
        if has_pending_for_agent(&agent_id.0) {
            continue;
        }

        let Some(addr) = ActorRegistry::global()
            .get::<crate::actors::agent::AgentActor, _>(&agent_id)
        else {
            let _ = WorkspaceLiveIndex::remove_agent(&agent_id);
            continue;
        };

        let busy = match addr.send(crate::actors::agent::GetSessionBusy).await {
            Ok(busy) => busy,
            Err(error) => {
                tracing::warn!(
                    agent_id = %agent_id.0,
                    error = %error,
                    "idle reaper: GetSessionBusy delivery failed"
                );
                continue;
            }
        };
        if busy {
            continue;
        }

        let session = match ChatSessionCatalogService::get(&agent_id.0).await {
            Ok(session) => session,
            Err(CoreError::NotFound { .. }) => {
                // Live actor without catalog row (legacy/test) — do not idle-evict.
                continue;
            }
            Err(error) => {
                tracing::warn!(
                    agent_id = %agent_id.0,
                    error = %error,
                    "idle reaper: failed to load chat session"
                );
                continue;
            }
        };

        let Some(last_activity) = parse_sqlite_utc(&session.last_activity_at) else {
            tracing::warn!(
                agent_id = %agent_id.0,
                last_activity_at = %session.last_activity_at,
                "idle reaper: unparseable last_activity_at"
            );
            continue;
        };

        let idle_for = match now.duration_since(last_activity) {
            Ok(duration) => duration,
            Err(_) => continue,
        };
        if idle_for < timeout {
            continue;
        }

        tracing::info!(
            event_name = "core.agent.idle_evicted",
            operation = "session_idle_reaper",
            agent_id = %agent_id.0,
            idle_timeout_minutes = timeout_minutes,
            "soft-stopping idle warm session"
        );
        if let Err(error) = AgentService::soft_stop_agent(&agent_id).await {
            tracing::warn!(
                agent_id = %agent_id.0,
                error = %error,
                "idle reaper: soft_stop_agent failed"
            );
        }
    }

    Ok(())
}

/// Parse SQLite `strftime('%Y-%m-%dT%H:%M:%SZ', 'now')` into a [`SystemTime`].
fn parse_sqlite_utc(value: &str) -> Option<SystemTime> {
    let trimmed = value.trim();
    let trimmed = trimmed.strip_suffix('Z').unwrap_or(trimmed);
    let (date, time) = trimmed.split_once('T')?;
    let mut date_parts = date.split('-');
    let year: i64 = date_parts.next()?.parse().ok()?;
    let month: i64 = date_parts.next()?.parse().ok()?;
    let day: i64 = date_parts.next()?.parse().ok()?;
    let time = time.split('.').next()?;
    let mut time_parts = time.split(':');
    let hour: i64 = time_parts.next()?.parse().ok()?;
    let minute: i64 = time_parts.next()?.parse().ok()?;
    let second: i64 = time_parts.next()?.parse().ok()?;
    let unix = days_from_civil(year, month, day)
        .checked_mul(86_400)?
        .checked_add(hour.checked_mul(3_600)?)?
        .checked_add(minute.checked_mul(60)?)?
        .checked_add(second)?;
    if unix < 0 {
        return None;
    }
    UNIX_EPOCH.checked_add(Duration::from_secs(unix as u64))
}

/// Howard Hinnant civil-from-days inverse: days since Unix epoch for Y-M-D.
fn days_from_civil(year: i64, month: i64, day: i64) -> i64 {
    let y = if month <= 2 { year - 1 } else { year };
    let era = if y >= 0 { y } else { y - 399 } / 400;
    let yoe = y - era * 400;
    let mprime = if month > 2 { month - 3 } else { month + 9 };
    let doy = (153 * mprime + 2) / 5 + day - 1;
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
    era * 146_097 + doe - 719_468
}

