//! RAII scoped `lock(l) { ... }` and port-level lock acquisition/release for `v0.2` `E3` (`R3`).

use std::collections::BTreeMap;

use crate::check::e3::model::{CompiledFlow, CompiledStep, FlowModel, PortDef};

use super::State;

/// Result of attempting to acquire enclosing RAII lock scopes and port locks before a step.
pub(super) enum LockAcquireResult {
    /// All required locks were acquired (or already held by this actor).
    Acquired(State),
    /// Another actor currently owns `lock_idx`.
    Blocked(usize),
    /// This actor attempted to re-acquire non-reentrant `lock_idx`.
    SelfDeadlock(usize),
}

/// Acquires any newly entered RAII `lock(l) { ... }` scopes for `step_idx` followed by `port.acquires_locks`.
pub(super) fn try_acquire_step_locks(
    model: &FlowModel,
    state: &State,
    flow: &CompiledFlow,
    step_idx: usize,
    port: &PortDef,
    actor_idx: usize,
) -> LockAcquireResult {
    let mut base_state = state.clone();
    let actor_u8 = u8::try_from(actor_idx).unwrap_or(0);
    let step = &flow.steps[step_idx];

    // Count required scoped lock depth per lock index for this step.
    let mut needed_scopes: BTreeMap<usize, u8> = BTreeMap::new();
    for &(_, l_idx) in &step.enclosing_lock_blocks {
        let entry = needed_scopes.entry(l_idx).or_insert(0);
        *entry = entry.saturating_add(1);
    }

    for (l_idx, need_depth) in needed_scopes {
        match base_state.locks[l_idx] {
            None => {
                if need_depth > 1 && !model.locks[l_idx].reentrant {
                    return LockAcquireResult::SelfDeadlock(l_idx);
                }
                base_state.locks[l_idx] = Some((actor_u8, 0, need_depth));
            }
            Some((owner, port_depth, scope_depth)) if owner == actor_u8 => {
                if need_depth > scope_depth {
                    let already_held = port_depth > 0 || scope_depth > 0;
                    let entering_multiple = need_depth.saturating_sub(scope_depth) > 1;
                    if !model.locks[l_idx].reentrant && (already_held || entering_multiple) {
                        return LockAcquireResult::SelfDeadlock(l_idx);
                    }
                    base_state.locks[l_idx] = Some((owner, port_depth, need_depth));
                }
            }
            Some(_) => return LockAcquireResult::Blocked(l_idx),
        }
    }

    for &l_idx in &port.acquires_locks {
        match base_state.locks[l_idx] {
            None => base_state.locks[l_idx] = Some((actor_u8, 1, 0)),
            Some((owner, port_depth, scope_depth)) if owner == actor_u8 => {
                if !model.locks[l_idx].reentrant {
                    return LockAcquireResult::SelfDeadlock(l_idx);
                }
                base_state.locks[l_idx] = Some((owner, port_depth.saturating_add(1), scope_depth));
            }
            Some(_) => return LockAcquireResult::Blocked(l_idx),
        }
    }

    LockAcquireResult::Acquired(base_state)
}

/// Releases any RAII `lock(l) { ... }` block exited when transitioning from `from_step` to `next_step`.
///
/// Handles normal fallthrough, nested block exits, adjacent blocks on the same lock (distinct
/// `block_id`s), and early-exit `goto` jumping out of a `lock(...)` block (`faro-self/host.faro`).
pub(super) fn release_exited_lock_scopes(
    from_step: &CompiledStep,
    next_step: Option<&CompiledStep>,
    actor_u8: u8,
    locks: &mut [Option<(u8, u8, u8)>],
) {
    for &(block_id, l_idx) in from_step.enclosing_lock_blocks.iter().rev() {
        let still_inside = next_step.is_some_and(|ns| {
            ns.enclosing_lock_blocks
                .iter()
                .any(|&(nb_id, nl_idx)| nb_id == block_id && nl_idx == l_idx)
        });
        if !still_inside
            && let Some((owner, port_depth, scope_depth)) = locks[l_idx]
            && owner == actor_u8
        {
            let new_scope = scope_depth.saturating_sub(1);
            locks[l_idx] =
                (port_depth > 0 || new_scope > 0).then_some((owner, port_depth, new_scope));
        }
    }
}

/// Decrements port-level lock depth for every lock in `port.releases_locks`.
pub(super) fn release_port_locks(port: &PortDef, actor_u8: u8, locks: &mut [Option<(u8, u8, u8)>]) {
    for &l_idx in &port.releases_locks {
        if let Some((owner, port_depth, scope_depth)) = locks[l_idx]
            && owner == actor_u8
        {
            let new_port = port_depth.saturating_sub(1);
            locks[l_idx] =
                (new_port > 0 || scope_depth > 0).then_some((owner, new_port, scope_depth));
        }
    }
}

/// Releases all locks owned by `actor_u8` (used on terminal exit and actor crash).
pub(super) fn release_actor_locks(locks: &mut [Option<(u8, u8, u8)>], actor_u8: u8) {
    for slot in locks {
        if matches!(*slot, Some((owner, _, _)) if owner == actor_u8) {
            *slot = None;
        }
    }
}
