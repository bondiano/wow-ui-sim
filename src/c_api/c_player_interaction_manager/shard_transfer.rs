//! Forever shard transfer offers and the countdown consumed by Blizzard_SocialToast.
use super::*;
use crate::lua_api::globals::state_backed_queries::dispatch_event_now;
use crate::lua_bridge::TableBuilder;
use rilua::Val;
use rilua::vm::{gc::arena::GcRef, table::Table};

#[derive(Debug, Default)]
pub struct ShardTransfer {
    pending: Option<PendingTransfer>,
    pub confirmed: Option<String>,
}

#[derive(Debug)]
struct PendingTransfer {
    destination: Option<String>,
    deadline: f64,
}

pub(super) fn register(state: &mut LuaState, ns: GcRef<Table>) -> LuaResult<()> {
    table_set_rust_fn_static(state, ns, "ShardTransferConfirm", confirm)?;
    table_set_rust_fn_static(state, state.global, "GetEvictionTimeRemaining", remaining)
}

pub(crate) fn register_admin(builder: TableBuilder) -> LuaResult<TableBuilder> {
    builder
        .set_function("SetShardTransferOffer", supply)?
        .set_function("SetShardTransfer", set_countdown)
}

fn supply(state: &mut LuaState) -> LuaResult<u32> {
    let destination = String::from_stack(state, 1)?;
    let seconds = f64::from_stack(state, 2)?;
    if destination.is_empty() || !seconds.is_finite() || seconds < 0.0 {
        return Err(rilua::runtime_error("invalid shard offer"));
    }
    let mut sim = borrow_state_mut(state)?;
    let deadline = sim.clock_elapsed().as_secs_f64() + seconds;
    sim.shard_transfer.pending = Some(PendingTransfer {
        destination: Some(destination),
        deadline,
    });
    Ok(0)
}

fn set_countdown(state: &mut LuaState) -> LuaResult<u32> {
    let seconds = Option::<f64>::from_stack(state, 1)?;
    if seconds.is_some_and(|seconds| !seconds.is_finite() || seconds < 0.0) {
        return Err(rilua::runtime_error(
            "Usage: A_Admin.SetShardTransfer(seconds|nil)",
        ));
    }

    let event = {
        let mut sim = borrow_state_mut(state)?;
        if let Some(seconds) = seconds {
            let deadline = sim.clock_elapsed().as_secs_f64() + seconds;
            sim.shard_transfer.pending = Some(PendingTransfer {
                destination: None,
                deadline,
            });
            "SHARD_TRANSFER_IMMINENT"
        } else if sim.shard_transfer.pending.take().is_some() {
            "SHARD_TRANSFER_CANCELLED"
        } else {
            return Ok(0);
        }
    };
    dispatch_event_now(state, event, &[])?;
    Ok(0)
}

fn remaining(state: &mut LuaState) -> LuaResult<u32> {
    let sim = borrow_state(state)?;
    let now = sim.clock_elapsed().as_secs_f64();
    let seconds = sim
        .shard_transfer
        .pending
        .as_ref()
        .map_or(0.0, |offer| (offer.deadline - now).max(0.0));
    drop(sim);
    state.push(Val::Num(seconds));
    Ok(1)
}

fn confirm(state: &mut LuaState) -> LuaResult<u32> {
    {
        let mut sim = borrow_state_mut(state)?;
        // Named offers wait until combat ends. Countdown-only scenarios can
        // complete as soon as the original confirmation is clicked.
        let in_combat = sim.player.in_combat;
        let Some(pending) = sim
            .shard_transfer
            .pending
            .take_if(|pending| !in_combat || pending.destination.is_none())
        else {
            return Ok(0);
        };
        if let Some(destination) = pending.destination {
            sim.shard_transfer.confirmed = Some(destination);
        }
    }
    dispatch_event_now(state, "SHARD_TRANSFER", &[])?;
    Ok(0)
}
