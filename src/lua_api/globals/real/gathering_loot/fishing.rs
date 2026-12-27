//! A supplied server bite belongs to one player channel and one bobber.
use crate::c_api::item_spell::item_link_for_id;
use crate::lua_api::game_data::CastingState;
use crate::lua_api::globals::missing_surface::professions::fishing_is_learned;
use crate::lua_api::methods::{borrow_state, borrow_state_mut};
use crate::lua_api::state::{BagItem, LootSlot};
use crate::lua_bridge::FromStack;
use rilua::{LuaResult, runtime_error, vm::state::LuaState};
use std::collections::VecDeque;

const DURATION: f64 = 20.0;

#[derive(Debug)]
struct Bite {
    delay: f64,
    fish: BagItem,
}

#[derive(Default, Debug)]
pub(super) struct Fishing {
    queue: VecDeque<Bite>,
    bobber: Option<(u32, Bite)>,
}

pub(super) fn queue_bite(state: &mut LuaState) -> LuaResult<u32> {
    let delay = f64::from_stack(state, 1)?;
    let item_id = u32::from_stack(state, 2)?;
    let stack_count = i32::from_stack(state, 3)?;
    if !(0.0..DURATION).contains(&delay)
        || stack_count < 1
        || item_link_for_id(&*borrow_state(state)?, item_id).is_none()
    {
        return Err(runtime_error(
            "expected a bite before channel end, known item and positive quantity",
        ));
    }
    let fish = BagItem {
        item_id,
        stack_count,
        hyperlink: None,
        durability: None,
        applied_transmog: None,
        owned_identity: None,
    };
    borrow_state_mut(state)?
        .gathering_loot
        .fishing
        .queue
        .push_back(Bite { delay, fish });
    Ok(0)
}

pub(crate) fn cast(state: &mut LuaState) -> LuaResult<()> {
    if !fishing_is_learned(state) {
        return Ok(());
    }
    let start_time = {
        let mut sim = borrow_state_mut(state)?;
        if sim.loot_frame_open {
            return Ok(());
        }
        let id = sim.next_cast_id;
        let fishing = &mut sim.gathering_loot.fishing;
        fishing.bobber = fishing.queue.pop_front().map(|bite| (id, bite));
        sim.clock_elapsed().as_secs_f64()
    };
    crate::lua_api::channeling::replace(
        state,
        CastingState {
            spell_id: 7620,
            spell_name: "Fishing".into(),
            icon_path: "Interface\\Icons\\Trade_Fishing".into(),
            start_time,
            duration: DURATION,
            cast_id: 0,
            target: None,
            empower: None,
            delay_time: 0.0,
            item: None,
        },
    )
}

fn bobber_guid(id: u32) -> String {
    format!("GameObject-0-1-0-0-35591-{id:X}")
}

pub(crate) fn soft_target_guid(sim: &crate::lua_api::SimState) -> Option<String> {
    let cast = sim.channeling.as_ref()?;
    (sim.soft_interact_target.is_none()
        && cast.spell_id == 7620
        && sim.clock_elapsed().as_secs_f64() < cast.completion_time())
    .then(|| bobber_guid(cast.cast_id))
}

pub(crate) fn hook_bobber(state: &mut LuaState) -> LuaResult<bool> {
    let id = {
        let mut sim = borrow_state_mut(state)?;
        let Some(channel) = &sim.channeling else {
            return Ok(false);
        };
        let Some((id, bite)) = &sim.gathering_loot.fishing.bobber else {
            return Ok(false);
        };
        let now = sim.clock_elapsed().as_secs_f64();
        if sim.loot_frame_open
            || sim.soft_interact_target.is_some()
            || channel.cast_id != *id
            || now < channel.start_time + bite.delay
            || now >= channel.completion_time()
        {
            return Ok(false);
        }
        let (id, bite) = sim
            .gathering_loot
            .fishing
            .bobber
            .take()
            .expect("checked bobber owner");
        sim.loot_slots = vec![LootSlot::Item(bite.fish)];
        sim.loot_claimed_slots.clear();
        sim.loot_frame_open = true;
        sim.gathering_loot.source = Some((id, bobber_guid(id)));
        sim.gathering_loot.fishing_window = true;
        id
    };
    crate::lua_api::channeling::stop(state, true)?;
    super::publish_loot_window(state, id)?;
    Ok(true)
}

#[cfg(test)]
mod tests {
    use crate::lua_api::WowLuaEnv;

    #[test]
    fn any_interact_prefers_an_eligible_target_before_the_fishing_bobber() {
        let env = WowLuaEnv::new().unwrap();
        env.exec(
            r#"
            A_Admin.SetManualClock(0)
            A_Admin.SetCraftingSkill(356, 125, 225)
            A_Admin.QueueFishingBite(2, 6291, 2)
            CastSpellByID(7620)
            A_Admin.AdvanceTime(2)
            A_Admin.SetTarget("Liora", 60, 1, false)
            local interact = C_PlayerInteractionManager.InteractUnit
            function AssertAnyInteract()
                local function check_result(...)
                    assert(select('#', ...) == 1 and ... == true)
                end
                check_result(interact("anyinteract", true, false))
            end
            "#,
        )
        .unwrap();
        let target_guid = {
            let mut sim = env.state().borrow_mut();
            let target = sim.current_target.as_mut().unwrap();
            target.interaction.interactable = true;
            target.interaction.in_range = true;
            target.guid.clone()
        };

        env.exec(
            r#"
            fishingBobber = assert(UnitGUID("softinteract"))
            AssertAnyInteract()
            assert(not IsFishingLoot() and UnitGUID("softinteract") == fishingBobber)
            "#,
        )
        .unwrap();
        {
            let mut sim = env.state().borrow_mut();
            assert_eq!(
                sim.last_interacted_guid.as_deref(),
                Some(target_guid.as_str())
            );
            sim.current_target.as_mut().unwrap().interaction.in_range = false;
        }
        env.exec(
            r#"
            AssertAnyInteract()
            assert(IsFishingLoot() and GetLootSourceInfo(1) == fishingBobber)
            "#,
        )
        .unwrap();
    }

    #[test]
    fn only_a_live_bite_transfers_its_catch_once() {
        let env = WowLuaEnv::new().unwrap();
        env.exec(
            r#"
            local admin, interact = A_Admin, C_PlayerInteractionManager.InteractUnit
            admin.ClearBags()
            admin.SetManualClock(0)
            CastSpellByID(7620)
            assert(not UnitChannelInfo("player"))
            admin.SetCraftingSkill(356, 125, 225)
            assert(select(3, GetProfessionInfo(select(4, GetProfessions()))) == 125)
            admin.QueueFishingBite(2, 6291, 2)
            CastSpellByName("Fishing")
            assert(UnitChannelInfo("player") == "Fishing")
            assert(not interact("softinteract") and not IsFishingLoot())
            SpellStopCasting()
            admin.AdvanceTime(3)
            assert(not interact("softinteract"))
            admin.QueueFishingBite(2, 6291, 2)
            CastSpellByID(7620)
            admin.AdvanceTime(20)
            assert(not UnitChannelInfo("player") and not interact("softinteract"))
            admin.QueueFishingBite(2, 6291, 2)
            CastSpellByID(7620)
            admin.AdvanceTime(2)
            local guid = assert(UnitGUID("softinteract"))
            assert(not interact("player") and interact("softinteract"))
            assert(not UnitGUID("softinteract") and GetLootSourceInfo(1) == guid)
            assert(not UnitChannelInfo("player") and IsFishingLoot())
            assert(not interact("softinteract") and GetNumLootItems() == 1)
            assert(C_Item.GetItemCount(6291) == 0 and select(2, GetLootSourceInfo(1)) == 2)
            LootSlot(1)
            LootSlot(1)
            assert(C_Item.GetItemCount(6291) == 2 and not IsFishingLoot())
            admin.AddLootItem(6358, 1)
            assert(not IsFishingLoot())
        "#,
        )
        .unwrap();
    }
}
