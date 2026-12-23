//! Inbox claims shared by the legacy mail verbs and C_Mail.IsCommandPending.

#[cfg(feature = "client-wowforever")]
pub(crate) mod account;
#[cfg(any(feature = "client-retail", feature = "client-wowforever"))]
mod crafting_order;

use crate::c_api::bag_info::plan_bag_placement;
use crate::client_profile::{ACTIVE, ClientProfile};
use crate::lua_api::globals::state_backed_queries::dispatch_event_now;
use crate::lua_api::methods::{borrow_state, borrow_state_mut};
use crate::lua_api::state::{BagItem, SimState};
use crate::lua_api::state_types::{InboxClaim, InboxClaimPart, MailAttachment};
use crate::lua_api::timer_layout::defer_rust_event;
use crate::lua_bridge::table_set_rust_fn_static;
use rilua::vm::{gc::arena::GcRef, state::LuaState, table::Table};
use rilua::{LuaResult, Val};
use std::collections::BTreeSet;

pub(crate) fn register(state: &mut LuaState, namespace: GcRef<Table>) -> LuaResult<()> {
    if matches!(ACTIVE, ClientProfile::Retail | ClientProfile::WowForever) {
        table_set_rust_fn_static(state, namespace, "IsCommandPending", is_command_pending)?;
    }
    #[cfg(any(feature = "client-retail", feature = "client-wowforever"))]
    crafting_order::register(state)?;
    #[cfg(feature = "client-wowforever")]
    table_set_rust_fn_static(state, namespace, "IsCODEnabled", is_cod_enabled)?;
    Ok(())
}

#[cfg(feature = "client-wowforever")]
fn is_cod_enabled(state: &mut LuaState) -> LuaResult<u32> {
    let enabled = borrow_state(state)?.player.mail_cod_enabled;
    state.push(Val::Bool(enabled));
    Ok(1)
}

#[cfg(feature = "client-wowforever")]
pub(crate) fn set_cod_enabled(state: &mut LuaState) -> LuaResult<u32> {
    use crate::lua_bridge::FromStack;
    let enabled = bool::from_stack(state, 1)?;
    let mut sim = borrow_state_mut(state)?;
    if sim.player.mail_cod_enabled != enabled {
        sim.player.mail_cod_enabled = enabled;
        let open = sim
            .active_player_interactions
            .contains(&super::c_player_interaction_manager::MAIL_INFO_INTERACTION);
        drop(sim);
        if open {
            dispatch_event_now(state, "MAIL_SEND_INFO_UPDATE", &[])?;
        }
    }
    Ok(0)
}

fn is_command_pending(state: &mut LuaState) -> LuaResult<u32> {
    let pending = {
        let sim = borrow_state(state)?;
        sim.player.mail_command_pending || sim.player.pending_inbox_claim.is_some()
    };
    state.push(Val::Bool(pending));
    Ok(1)
}

pub(crate) fn request_claim(
    state: &mut LuaState,
    mail_index: usize,
    part: InboxClaimPart,
) -> LuaResult<u32> {
    let claim = {
        let sim = borrow_state(state)?;
        let player = &sim.player;
        if player.pending_inbox_claim.is_some() {
            return Ok(0);
        }
        let Some(mail) = player.inbox.get(mail_index) else {
            return Ok(0);
        };
        let has_payload = match part {
            InboxClaimPart::Money => mail.money > 0,
            InboxClaimPart::Attachment(slot) => mail.items.get(slot).is_some(),
            InboxClaimPart::All => mail.money > 0 || !mail.items.is_empty(),
        };
        if !has_payload {
            return Ok(0);
        }
        InboxClaim {
            mail_id: mail.id,
            part,
        }
    };

    if ACTIVE == ClientProfile::WowForever {
        // The post-hook on the request still sees the original letter.
        defer_rust_event(state, settle_pending_claim, "C_Mail.ClaimResponse")?;
        borrow_state_mut(state)?.player.pending_inbox_claim = Some(claim);
    } else {
        settle_claim(state, claim)?;
    }
    Ok(0)
}

fn settle_pending_claim(state: &mut LuaState) -> LuaResult<u32> {
    let claim = borrow_state_mut(state)?.player.pending_inbox_claim.take();
    if let Some(claim) = claim {
        settle_claim(state, claim)?;
    }
    Ok(0)
}

#[cfg(feature = "client-wowforever")]
pub(crate) fn resume_after_ui_reload(state: &mut LuaState) -> LuaResult<()> {
    account::resume_pending_send(state)?;
    if borrow_state(state)?.player.pending_inbox_claim.is_some() {
        defer_rust_event(state, settle_pending_claim, "C_Mail.ClaimResponse")?;
    }
    Ok(())
}

struct InboxTransfer {
    money_changed: bool,
    bags: BTreeSet<i32>,
    attachment_item_id: Option<u32>,
}

enum InboxClaimRefusal {
    Unavailable,
    BagsFull { cod: bool },
}

fn settle_claim(state: &mut LuaState, claim: InboxClaim) -> LuaResult<()> {
    execute_retrieval(state, |state| settle_claim_and_notify(state, claim))
}

pub(crate) fn execute_retrieval<T>(
    state: &mut LuaState,
    command: impl FnOnce(&mut LuaState) -> LuaResult<T>,
) -> LuaResult<T> {
    // Notification callbacks can query or nest a retrieval before this one returns.
    let previous = std::mem::replace(
        &mut borrow_state_mut(state)?.player.mail_command_pending,
        true,
    );
    let result = command(state);
    borrow_state_mut(state)?.player.mail_command_pending = previous;
    result
}

fn settle_claim_and_notify(state: &mut LuaState, claim: InboxClaim) -> LuaResult<()> {
    #[cfg(feature = "client-wowforever")]
    let transfer = {
        let mut sim = borrow_state_mut(state)?;
        if sim.mail_account.is_some() {
            let result = account::claim(&mut sim, claim);
            drop(sim);
            match result {
                Ok(transfer) => transfer.ok_or(InboxClaimRefusal::Unavailable),
                Err(error) => {
                    dispatch_event_now(state, "MAIL_FAILED", &[])?;
                    return Err(rilua::runtime_error(error.to_string()));
                }
            }
        } else {
            apply_claim_with_refusal(&mut sim, claim)
        }
    };
    #[cfg(not(feature = "client-wowforever"))]
    let transfer = apply_claim_with_refusal(&mut *borrow_state_mut(state)?, claim);
    let transfer = match transfer {
        Ok(transfer) => transfer,
        Err(refusal) => {
            if ACTIVE == ClientProfile::Retail
                && matches!(claim.part, InboxClaimPart::Attachment(_))
                && matches!(refusal, InboxClaimRefusal::BagsFull { cod: false })
            {
                // INFERRED R88h243: use the shipped inventory error for this refusal.
                let code = crate::c_api::global_val(state, "LE_GAME_ERR_INV_FULL");
                let message = crate::c_api::global_val(state, "ERR_INV_FULL");
                dispatch_event_now(state, "UI_ERROR_MESSAGE", &[code, message])?;
            }
            return dispatch_event_now(state, "MAIL_FAILED", &[]);
        }
    };

    if transfer.money_changed {
        dispatch_event_now(state, "PLAYER_MONEY", &[])?;
    }
    if !transfer.bags.is_empty() {
        for bag in transfer.bags {
            dispatch_event_now(state, "BAG_UPDATE", &[Val::Num(f64::from(bag))])?;
        }
        dispatch_event_now(state, "BAG_UPDATE_DELAYED", &[])?;
    }
    if let Some(item_id) = transfer.attachment_item_id {
        dispatch_event_now(state, "MAIL_SUCCESS", &[Val::Num(f64::from(item_id))])?;
    } else {
        dispatch_event_now(state, "MAIL_SUCCESS", &[])?;
    }
    dispatch_event_now(state, "MAIL_INBOX_UPDATE", &[])
}

#[cfg(feature = "client-wowforever")]
fn apply_claim(sim: &mut SimState, claim: InboxClaim) -> Option<InboxTransfer> {
    apply_claim_with_refusal(sim, claim).ok()
}

fn apply_claim_with_refusal(
    sim: &mut SimState,
    claim: InboxClaim,
) -> Result<InboxTransfer, InboxClaimRefusal> {
    use InboxClaimRefusal::{BagsFull, Unavailable};
    let mail_index = sim
        .player
        .inbox
        .iter()
        .position(|mail| mail.id == claim.mail_id)
        .ok_or(Unavailable)?;
    let mail = &sim.player.inbox[mail_index];
    let (claimed_money, attachments) = match claim.part {
        InboxClaimPart::Money => (mail.money, &[][..]),
        InboxClaimPart::Attachment(slot) => (
            0,
            std::slice::from_ref(mail.items.get(slot).ok_or(Unavailable)?),
        ),
        InboxClaimPart::All => (mail.money, mail.items.as_slice()),
    };
    if claimed_money == 0 && attachments.is_empty() {
        return Err(Unavailable);
    }
    let cod = if attachments.is_empty() {
        0
    } else {
        i64::try_from(mail.cod_amount).map_err(|_| Unavailable)?
    };
    let money_before = sim.player.money;
    if cod > 0 && money_before < cod {
        return Err(Unavailable);
    }
    let money_after = (money_before - cod)
        .checked_add(i64::try_from(claimed_money).map_err(|_| Unavailable)?)
        .ok_or(Unavailable)?;
    let placed = plan_bag_placement(
        sim,
        &sim.bag_items,
        attachments.iter().map(attachment_in_bag),
    )
    .ok_or(BagsFull { cod: cod > 0 })?;
    let attachment_item_id = (attachments.len() == 1).then(|| attachments[0].item_id);

    let mail = &mut sim.player.inbox[mail_index];
    if claimed_money > 0 {
        mail.money = 0;
    }
    if cod > 0 {
        mail.cod_amount = 0;
    }
    match claim.part {
        InboxClaimPart::Money => {}
        InboxClaimPart::Attachment(slot) => {
            mail.items.remove(slot);
        }
        InboxClaimPart::All => mail.items.clear(),
    }
    sim.player.money = money_after;
    let bags = placed.keys().map(|(bag, _)| *bag).collect();
    for (slot, item) in placed {
        sim.inventory_mut().insert_new_bag_item(slot, item);
    }
    Ok(InboxTransfer {
        money_changed: money_after != money_before,
        bags,
        attachment_item_id,
    })
}

fn attachment_in_bag(attachment: &MailAttachment) -> BagItem {
    BagItem {
        item_id: attachment.item_id,
        stack_count: attachment.count,
        hyperlink: attachment.hyperlink.clone(),
        durability: None,
        applied_transmog: None,
        owned_identity: None,
    }
}
