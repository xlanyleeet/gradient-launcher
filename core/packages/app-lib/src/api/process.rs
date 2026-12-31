//! Theseus process management interface

use crate::state::ProcessMetadata;
pub use crate::{
    State,
    state::{Hooks, MemorySettings, Settings, WindowSize},
};
use uuid::Uuid;

// Gets each running stored process in the state
#[tracing::instrument]
pub async fn get_all() -> crate::Result<Vec<ProcessMetadata>> {
    let state = State::get().await?;
    let processes = state.process_manager.get_all();
    Ok(processes)
}

pub async fn resolve_instance_id(instance: &str) -> crate::Result<String> {
    let state = State::get().await?;
    resolve_instance_id_with_state(instance, &state)
        .await?
        .ok_or_else(|| {
            crate::ErrorKind::InputError(format!(
                "Unknown instance id or path: {instance}"
            ))
            .as_error()
        })
}

async fn resolve_instance_id_with_state(
    instance: &str,
    state: &State,
) -> crate::Result<Option<String>> {
    sqlx::query_scalar!(
        "
		SELECT id
		FROM instances
		WHERE id = ? OR path = ?
		ORDER BY CASE WHEN id = ? THEN 0 ELSE 1 END
		LIMIT 1
		",
        instance,
        instance,
        instance,
    )
    .fetch_optional(&state.pool)
    .await
    .map_err(Into::into)
}

// Gets the UUID of each stored process in the state by instance id
#[tracing::instrument]
pub async fn get_by_instance_id(
    instance_id: &str,
) -> crate::Result<Vec<ProcessMetadata>> {
    let state = State::get().await?;
    let processes = state
        .process_manager
        .get_all()
        .into_iter()
        .filter(|x| x.instance_id == instance_id)
        .collect();
    Ok(processes)
}

// Kill a child process stored in the state by UUID, as a string
#[tracing::instrument]
pub async fn kill(uuid: Uuid) -> crate::Result<()> {
    let state = State::get().await?;
    state.process_manager.kill(uuid).await?;

    Ok(())
}

// Wait for a child process stored in the state by UUID
#[tracing::instrument]
pub async fn wait_for(uuid: Uuid) -> crate::Result<()> {
    let state = State::get().await?;
    state.process_manager.wait_for(uuid).await?;

    Ok(())
}

/// Гра вже закривається, хоча її процес ще працює.
pub fn is_closing(instance_id: &str) -> bool {
    crate::state::is_closing(instance_id)
}

pub async fn get_instance_memory_mib(
    instance_id: &str,
) -> crate::Result<Option<u64>> {
    let state = State::get().await?;
    let pids = state.process_manager.get_instance_pids(instance_id);
    if pids.is_empty() {
        return Ok(None);
    }
    let total_bytes = tokio::task::spawn_blocking(move || {
        let sys_pids: Vec<sysinfo::Pid> =
            pids.into_iter().map(sysinfo::Pid::from_u32).collect();
        let mut system = sysinfo::System::new();
        system.refresh_processes_specifics(
            sysinfo::ProcessesToUpdate::Some(&sys_pids),
            true,
            sysinfo::ProcessRefreshKind::nothing().with_memory(),
        );
        sys_pids
            .iter()
            .filter_map(|pid| system.process(*pid))
            .map(|proc| proc.memory())
            .sum::<u64>()
    })
    .await?;
    Ok(Some(total_bytes / (1024 * 1024)))
}
