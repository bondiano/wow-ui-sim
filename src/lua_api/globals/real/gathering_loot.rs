//! Forever world-object harvests and carried-bag loot transfers.
use crate::c_api::{bag_info::plan_bag_placement, global_val, item_spell::item_link_for_id};
use crate::lua_api::discord_chat_info::DiscordChatInfo;
use crate::lua_api::globals::{
    combat_verbs::start_node_cast,
    state_backed_queries::{dispatch_event_now, loot_slot_index},
    unit_misc::guid_for_unit,
};
use crate::lua_api::methods::{borrow_state, borrow_state_mut, call_function_state, create_string};
use crate::lua_api::spellcast_events::{fire_player_cast_event, fire_player_cast_start};
use crate::lua_api::state::{BagItem, LootSlot};
use crate::lua_bridge::{FromStack, TableBuilder};
use rilua::{LuaApiMut, LuaResult, Val, runtime_error, vm::state::LuaState};
use std::collections::BTreeSet;

pub(crate) mod fishing;

#[derive(Debug)]
struct Harvest {
    cast_id: u32,
    source: String,
    item: BagItem,
}

#[derive(Debug, Default)]
pub(crate) struct GatheringLoot {
    pending: Option<Harvest>,
    source: Option<(u32, String)>,
    fishing: fishing::Fishing,
    fishing_window: bool,
    chat_line_id: u32,
}

impl GatheringLoot {
    pub(crate) fn owns_cast(&self, cast_id: u32) -> bool {
        self.pending
            .as_ref()
            .is_some_and(|node| node.cast_id == cast_id)
    }

    pub(crate) fn is_fishing_window(&self) -> bool {
        self.fishing_window
    }

    pub(crate) fn clear_source(&mut self) {
        self.source = None;
        self.fishing_window = false;
    }
}

pub(crate) fn register(lua: &mut rilua::Lua) -> crate::Result<()> {
    LuaApiMut::register_function(lua, "GetLootSourceInfo", source_info)?;
    LuaApiMut::register_function(lua, "LootSlot", loot_slot)?;
    Ok(())
}

pub(crate) fn register_admin(b: TableBuilder) -> LuaResult<TableBuilder> {
    b.set_function("HarvestNode", harvest_node)?
        .set_function("QueueFishingBite", fishing::queue_bite)
}

fn is_object_guid(guid: &str) -> bool {
    let mut parts = guid.split('-');
    parts.next() == Some("GameObject")
        && (0..4).all(|_| parts.next().is_some_and(|field| !field.is_empty()))
        && parts
            .next()
            .and_then(|id| id.parse::<u32>().ok())
            .is_some_and(|id| id > 0)
        && parts.next().is_some_and(|spawn| !spawn.is_empty())
        && parts.next().is_none()
}

fn harvest_node(state: &mut LuaState) -> LuaResult<u32> {
    let source = String::from_stack(state, 1)?;
    let spell = u32::from_stack(state, 2)?;
    let duration = f64::from_stack(state, 3)?;
    let item_id = u32::from_stack(state, 4)?;
    let stack_count = i32::from_stack(state, 5)?;
    if !is_object_guid(&source)
        || spell == 0
        || !duration.is_finite()
        || duration < 0.0
        || stack_count <= 0
        || item_link_for_id(&*borrow_state(state)?, item_id).is_none()
    {
        return Err(runtime_error(
            "HarvestNode requires a game-object GUID, spell, nonnegative duration, and a known item with positive quantity",
        ));
    }

    let busy = {
        let sim = borrow_state(state)?;
        sim.casting.is_some() || sim.loot_frame_open
    };
    if busy {
        state.push(Val::Bool(false));
        return Ok(1);
    }
    let Some(cast_id) = start_node_cast(state, spell, duration) else {
        state.push(Val::Bool(false));
        return Ok(1);
    };
    borrow_state_mut(state)?.gathering_loot.pending = Some(Harvest {
        cast_id,
        source,
        item: BagItem {
            item_id,
            stack_count,
            hyperlink: None,
            durability: None,
            applied_transmog: None,
            owned_identity: None,
        },
    });
    fire_player_cast_start(state, cast_id, spell);
    state.push(Val::Bool(true));
    Ok(1)
}

/// Settle only the cast that opened this harvest, including when time is advanced manually.
pub(crate) fn tick(state: &mut LuaState) -> LuaResult<()> {
    let (cast_id, spell) = {
        let mut sim = borrow_state_mut(state)?;
        let Some(node) = &sim.gathering_loot.pending else {
            return Ok(());
        };
        let Some(cast) = sim.casting.as_ref().filter(|c| c.cast_id == node.cast_id) else {
            sim.gathering_loot.pending = None;
            return Ok(());
        };
        if sim.clock_elapsed().as_secs_f64() < cast.end_time() {
            return Ok(());
        }
        let ids = (cast.cast_id, cast.spell_id);
        let node = sim
            .gathering_loot
            .pending
            .take()
            .expect("checked harvest owner");
        sim.casting = None;
        sim.loot_slots = vec![LootSlot::Item(node.item)];
        sim.loot_claimed_slots.clear();
        sim.loot_frame_open = true;
        sim.gathering_loot.source = Some((node.cast_id, node.source));
        ids
    };
    fire_player_cast_event(state, "UNIT_SPELLCAST_STOP", cast_id, spell);
    fire_player_cast_event(state, "UNIT_SPELLCAST_SUCCEEDED", cast_id, spell);
    publish_loot_window(state, cast_id)
}

fn publish_loot_window(state: &mut LuaState, cast_id: u32) -> LuaResult<()> {
    if !window_is_open(state, cast_id)? {
        return Ok(());
    }
    dispatch_event_now(state, "LOOT_READY", &[Val::Bool(false)])?;
    if window_is_open(state, cast_id)? {
        dispatch_event_now(state, "LOOT_OPENED", &[Val::Bool(false), Val::Bool(false)])?;
    }
    Ok(())
}

fn window_is_open(state: &LuaState, cast_id: u32) -> LuaResult<bool> {
    let sim = borrow_state(state)?;
    Ok(sim.loot_frame_open
        && sim
            .gathering_loot
            .source
            .as_ref()
            .is_some_and(|(id, _)| *id == cast_id))
}

fn source_info(state: &mut LuaState) -> LuaResult<u32> {
    let index = loot_slot_index(state)?;
    let result = {
        let sim = borrow_state(state)?;
        match (&sim.gathering_loot.source, index, sim.loot_slot_at(0)) {
            (Some((_, guid)), Some(0), Some(LootSlot::Item(item))) if sim.loot_frame_open => {
                Some((guid.clone(), item.stack_count))
            }
            _ => None,
        }
    };
    let Some((guid, quantity)) = result else {
        return Ok(0);
    };
    let guid = create_string(state, &guid);
    state.push(guid);
    state.push(Val::Num(f64::from(quantity)));
    Ok(2)
}

fn loot_slot(state: &mut LuaState) -> LuaResult<u32> {
    let Some(index) = loot_slot_index(state)? else {
        return Ok(0);
    };
    let (received, bags, closed) = {
        let mut sim = borrow_state_mut(state)?;
        if !sim.loot_frame_open {
            return Ok(0);
        }
        let Some(slot) = sim.loot_slot_at(index) else {
            return Ok(0);
        };
        let mut bags = BTreeSet::new();
        let received = match slot {
            // Only Wrath creates coin slots. Leave them unclaimed in the Forever handler.
            LootSlot::Coin { .. } => return Ok(0),
            LootSlot::Currency { .. } => None,
            LootSlot::Item(item) => {
                let item = item.clone();
                let Some(placed) = plan_bag_placement(&sim, &sim.bag_items, [item.clone()]) else {
                    return Ok(0);
                };
                for (location, stack) in placed {
                    bags.insert(location.0);
                    sim.inventory_mut().insert_new_bag_item(location, stack);
                }
                sim.gathering_loot.chat_line_id = sim.gathering_loot.chat_line_id.wrapping_add(1);
                Some((item, sim.gathering_loot.chat_line_id))
            }
        };
        sim.clear_loot_slot(index);
        let closed = !sim.loot_frame_open;
        if closed {
            sim.gathering_loot.clear_source();
        }
        (received, bags, closed)
    };
    // Inventory and the claimed slot are committed before any listener can enter LootSlot again.
    dispatch_event_now(state, "LOOT_SLOT_CLEARED", &[Val::Num((index + 1) as f64)])?;
    if let Some((item, line_id)) = received {
        for bag in bags {
            dispatch_event_now(state, "BAG_UPDATE", &[Val::Num(f64::from(bag))])?;
        }
        dispatch_event_now(state, "BAG_UPDATE_DELAYED", &[])?;
        publish_loot_chat(state, item, line_id)?;
    }
    if closed && !borrow_state(state)?.loot_frame_open {
        dispatch_event_now(state, "LOOT_CLOSED", &[])?;
    }
    Ok(0)
}

fn publish_loot_chat(state: &mut LuaState, item: BagItem, line_id: u32) -> LuaResult<()> {
    let link = {
        let sim = borrow_state(state)?;
        item.hyperlink
            .or_else(|| item_link_for_id(&sim, item.item_id))
    };
    let Some(link) = link else {
        return Ok(());
    };
    let format_key = if item.stack_count == 1 {
        "LOOT_ITEM_SELF"
    } else {
        "LOOT_ITEM_SELF_MULTIPLE"
    };
    let template = global_val(state, format_key);
    let formatter = global_val(state, "format");
    let link = create_string(state, &link);
    let message = call_function_state(
        state,
        formatter,
        &[template, link, Val::Num(f64::from(item.stack_count))],
    )?;
    state.push(message);
    let (name, guid) = {
        let sim = borrow_state(state)?;
        (sim.player.name.clone(), guid_for_unit(&sim, "player"))
    };
    let name = create_string(state, &name);
    state.push(name);
    let guid = create_string(state, &guid);
    state.push(guid);
    let empty = create_string(state, "");
    state.push(empty);
    let zero = Val::Num(0.0);
    let no = Val::Bool(false);
    let discord = DiscordChatInfo::default().push_lua_table(state);
    // Pinned Forever ChatInfoDocumentation: ChatMsgLoot has 18 arguments.
    dispatch_event_now(
        state,
        "CHAT_MSG_LOOT",
        &[
            message,
            name,
            empty,
            empty,
            empty,
            empty,
            zero,
            zero,
            empty,
            zero,
            Val::Num(f64::from(line_id)),
            guid,
            zero,
            no,
            no,
            no,
            no,
            discord,
        ],
    )
}
