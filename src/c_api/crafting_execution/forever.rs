//! Timed Forever craft settlement for the player cast owned by a recipe.

use super::{
    CRAFTING_CAST_DURATION_SECONDS, CraftPlan, DEFAULT_CRAFTING_ICON, consume_reagents, craft_plan,
    crafting_plan, publish_bag_changes, publish_crafting_result,
};
use crate::c_api::bag_info::plan_bag_placement;
use crate::c_api::item_location::ItemSlot;
use crate::c_api::item_spell::item_guid_for_bag_slot;
use crate::c_api::item_upgrade_eligibility::discard_location;
use crate::lua_api::game_data::{CastingState, SpellCooldownState};
use crate::lua_api::globals::{profession_data, real::bank_reagents};
use crate::lua_api::methods::{borrow_state, borrow_state_mut};
use crate::lua_api::script_helpers::fire_named_event_state;
use crate::lua_api::spellcast_events::{fire_player_cast_event, fire_player_cast_start};
use crate::lua_api::state::{BagItem, SimState};
use crate::lua_bridge::{FromStack, TableBuilder, stack_val};
use rilua::vm::state::LuaState;
use rilua::{LuaResult, Val, runtime_error};
use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet, VecDeque};

#[derive(Debug, Clone, Default)]
pub(crate) struct ForeverCraftingState {
    active: Option<ActiveCraft>,
    focus_ids: HashSet<u32>,
    tool_categories: HashSet<u32>,
    skills: HashMap<i32, SkillRank>,
    outcomes: HashMap<i32, VecDeque<CraftOutcome>>,
}

impl ForeverCraftingState {
    pub(crate) fn owns_cast(&self, cast_id: u32) -> bool {
        self.active
            .as_ref()
            .is_some_and(|craft| craft.cast_id == cast_id)
    }
}

#[derive(Debug, Clone)]
struct ActiveCraft {
    cast_id: u32,
    plan: CraftPlan,
    casts_remaining: i32,
}

#[derive(Debug, Clone, Copy)]
struct SkillRank {
    rank: i32,
    max_rank: i32,
}

#[derive(Debug, Clone, Copy)]
struct CraftOutcome {
    skill_line_id: i32,
    skill_points: i32,
    cooldown_seconds: f64,
}

pub(super) fn begin(state: &mut LuaState, recipe_id: i32, count: i32) -> LuaResult<bool> {
    let Some(plan) = craft_plan(state, recipe_id, 1)? else {
        return Ok(false);
    };
    let from_bank = bank_reagents::allowed(state)?;
    {
        let sim = borrow_state(state)?;
        if !has_recipe(&sim, recipe_id)
            || !crafting_plan::has_resources_in(&sim, &plan.reagents, count, |slot| {
                reagent_slot_is_accessible(&sim, slot, from_bank)
            })
        {
            return Ok(false);
        }
    }
    start(state, plan, count, from_bank)
}

fn has_recipe(sim: &SimState, recipe_id: i32) -> bool {
    sim.crafting.known_recipe_ids.contains(&recipe_id)
        && profession_data::get_profession_for_recipe(recipe_id).is_some_and(|profession| {
            !sim.crafting
                .unlearned_profession_ids
                .contains(&profession.skill_line_id)
        })
}

fn is_available(sim: &SimState, recipe_id: i32, at: f64) -> bool {
    let (focus, tools) = profession_data::forever_recipe_requirements(recipe_id);
    let spell_id = recipe_id as u32;
    has_recipe(sim, recipe_id)
        && has_required_rank(sim, recipe_id)
        && focus.is_none_or(|focus_id| has_spell_focus(sim, focus_id))
        && tools.iter().all(|tool| has_tool_category(sim, *tool))
        && sim
            .spell_cooldowns
            .get(&spell_id)
            .is_none_or(|cooldown| cooldown.start + cooldown.duration <= at)
        && crate::c_api::charge_state::read_charge_input(sim, Some(spell_id))
            .is_none_or(|charge| charge.current_charges > 0)
}

fn has_required_rank(sim: &SimState, recipe_id: i32) -> bool {
    let Some(recipe) = profession_data::forever_recipe(recipe_id) else {
        return true;
    };
    let rank = skill_rank(sim, recipe.skill_up_line)
        .or_else(|| skill_rank(sim, recipe.base_skill_line))
        .map_or_else(
            || {
                profession_data::get_profession_for_recipe(recipe_id)
                    .map_or(0, |row| row.skill_level)
            },
            |(rank, _)| rank,
        );
    rank >= recipe.required_rank
}

pub(crate) fn is_recipe_available(sim: &SimState, recipe_id: i32) -> bool {
    is_available(sim, recipe_id, sim.clock_elapsed().as_secs_f64())
}

pub(crate) fn has_spell_focus(sim: &SimState, focus_id: u32) -> bool {
    sim.crafting.forever.focus_ids.contains(&focus_id)
}

pub(crate) fn has_tool_category(sim: &SimState, category_id: u32) -> bool {
    sim.crafting.forever.tool_categories.contains(&category_id)
}

fn start(
    state: &mut LuaState,
    plan: CraftPlan,
    casts_remaining: i32,
    from_bank: bool,
) -> LuaResult<bool> {
    let recipe_id = plan.recipe_id;
    let spell_id = recipe_id as u32;
    let cast_id = {
        let mut sim = borrow_state_mut(state)?;
        let now = sim.clock_elapsed().as_secs_f64();
        if sim.casting.is_some() || !is_available(&sim, recipe_id, now) {
            return Ok(false);
        }
        if InventorySettlement::prepare(&sim, &plan, from_bank).is_none() {
            return Ok(false);
        }
        let cast_id = sim.next_cast_id;
        sim.next_cast_id = cast_id.wrapping_add(1);
        sim.casting = Some(CastingState {
            spell_id,
            spell_name: plan.cast_name.clone(),
            icon_path: DEFAULT_CRAFTING_ICON.to_string(),
            start_time: now,
            duration: profession_data::forever_recipe_preview(spell_id)
                .map_or(CRAFTING_CAST_DURATION_SECONDS, |row| {
                    f64::from(row.cast_ms) / 1000.0
                }),
            cast_id,
            target: None,
            empower: None,
            delay_time: 0.0,
        });
        sim.crafting.forever.active = Some(ActiveCraft {
            cast_id,
            plan,
            casts_remaining,
        });
        cast_id
    };
    fire_named_event_state(
        state,
        "TRADE_SKILL_CRAFT_BEGIN",
        &[Val::Num(f64::from(recipe_id))],
    );
    fire_player_cast_start(state, cast_id, spell_id);
    Ok(true)
}

/// A cast notification may reenter Lua, so remove the canceled work first.
pub(crate) fn cancel(sim: &mut SimState, cast_id: u32) -> bool {
    if sim.crafting.forever.owns_cast(cast_id) {
        sim.crafting.forever.active = None;
        return true;
    }
    false
}

pub(crate) fn publish_stop(state: &mut LuaState) -> LuaResult<()> {
    if borrow_state(state)?.crafting.forever.active.is_none() {
        fire_named_event_state(state, "UPDATE_TRADESKILL_CAST_STOPPED", &[Val::Bool(false)]);
    }
    Ok(())
}

pub(crate) fn remaining_recasts(state: &mut LuaState) -> LuaResult<u32> {
    let recasts = {
        let sim = borrow_state(state)?;
        sim.crafting
            .forever
            .active
            .as_ref()
            .filter(|craft| {
                sim.casting
                    .as_ref()
                    .is_some_and(|cast| cast.cast_id == craft.cast_id)
            })
            .map_or(0, |craft| craft.casts_remaining - 1)
    };
    state.push(Val::Num(f64::from(recasts)));
    Ok(1)
}

/// Complete crafting from the same clock used by visible casts and manual scenario ticks.
pub(crate) fn tick(state: &mut LuaState) -> LuaResult<()> {
    let Some((craft, still_casting)) = take_finished(state)? else {
        return Ok(());
    };
    if !still_casting {
        return publish_stop(state);
    }
    let spell_id = craft.plan.recipe_id as u32;
    let completion = settle(state, &craft.plan)?;
    match completion {
        Completion::Failed => {
            fire_player_cast_event(state, "UNIT_SPELLCAST_FAILED", craft.cast_id, spell_id);
            fire_player_cast_event(state, "UNIT_SPELLCAST_STOP", craft.cast_id, spell_id);
        }
        Completion::Committed {
            affected_bags,
            output_guid,
            skill_changed,
        } => {
            fire_player_cast_event(state, "UNIT_SPELLCAST_STOP", craft.cast_id, spell_id);
            fire_player_cast_event(state, "UNIT_SPELLCAST_SUCCEEDED", craft.cast_id, spell_id);
            publish_bag_changes(state, &affected_bags)?;
            publish_crafting_result(state, &craft.plan, &output_guid);
            if skill_changed {
                fire_named_event_state(state, "SKILL_LINES_CHANGED", &[]);
            }
            if craft.casts_remaining > 1 {
                let from_bank = bank_reagents::allowed(state)?;
                if start(state, craft.plan, craft.casts_remaining - 1, from_bank)? {
                    return Ok(());
                }
            }
        }
    }
    publish_stop(state)
}

enum Completion {
    Failed,
    Committed {
        affected_bags: BTreeSet<i32>,
        output_guid: String,
        skill_changed: bool,
    },
}

fn take_finished(state: &LuaState) -> LuaResult<Option<(ActiveCraft, bool)>> {
    let mut sim = borrow_state_mut(state)?;
    let Some(craft) = sim.crafting.forever.active.as_ref() else {
        return Ok(None);
    };
    let current_cast = sim
        .casting
        .as_ref()
        .filter(|cast| cast.cast_id == craft.cast_id);
    if current_cast.is_some_and(|cast| sim.clock_elapsed().as_secs_f64() < cast.end_time()) {
        return Ok(None);
    }
    let still_casting = current_cast.is_some();
    let craft = sim
        .crafting
        .forever
        .active
        .take()
        .expect("active craft was inspected above");
    if still_casting {
        sim.casting = None;
    }
    Ok(Some((craft, still_casting)))
}

fn settle(state: &mut LuaState, plan: &CraftPlan) -> LuaResult<Completion> {
    let from_bank = bank_reagents::allowed(state)?;
    let mut sim = borrow_state_mut(state)?;
    let now = sim.clock_elapsed().as_secs_f64();
    if !is_available(&sim, plan.recipe_id, now) {
        return Ok(Completion::Failed);
    }
    Ok(InventorySettlement::prepare(&sim, plan, from_bank)
        .map_or(Completion::Failed, |inventory| {
            inventory.commit(&mut sim, plan, now)
        }))
}

type BagSlot = (i32, i32);

pub(crate) fn reagent_slot_is_accessible(
    sim: &SimState,
    (bag, slot): BagSlot,
    from_bank: bool,
) -> bool {
    let carried = (0..=5).contains(&bag);
    let character_bank = matches!(bag, -4 | -1 | 6..=14);
    (carried || from_bank && character_bank) && (1..=sim.bag_num_slots(bag)).contains(&slot)
}

struct InventorySettlement {
    after_reagents: HashMap<BagSlot, BagItem>,
    outputs: BTreeMap<BagSlot, BagItem>,
    affected_bags: BTreeSet<i32>,
}

impl InventorySettlement {
    fn prepare(sim: &SimState, plan: &CraftPlan, from_bank: bool) -> Option<Self> {
        let includes_slot = |slot| reagent_slot_is_accessible(sim, slot, from_bank);
        if !crafting_plan::has_resources_in(sim, &plan.reagents, 1, includes_slot) {
            return None;
        }
        let mut after_reagents = sim.bag_items.clone();
        let mut affected_bags = BTreeSet::new();
        consume_reagents(
            &mut after_reagents,
            &plan.reagents.items,
            &mut affected_bags,
            includes_slot,
        );
        let output = BagItem {
            item_id: plan.output_item_id,
            stack_count: plan.output_count,
            hyperlink: None,
            durability: None,
            applied_transmog: None,
            owned_identity: None,
        };
        let outputs = plan_bag_placement(sim, &after_reagents, [output])?;
        Some(Self {
            after_reagents,
            outputs,
            affected_bags,
        })
    }

    fn commit(mut self, sim: &mut SimState, plan: &CraftPlan, now: f64) -> Completion {
        let Some((&(first_bag, first_slot), _)) = self.outputs.first_key_value() else {
            return Completion::Failed;
        };
        let emptied: Vec<_> = sim
            .bag_items
            .keys()
            .copied()
            .filter(|slot| !self.after_reagents.contains_key(slot))
            .collect();
        for (bag, slot) in emptied {
            discard_location(sim, ItemSlot::Bag(bag, slot));
            sim.new_bag_items.remove(&(bag, slot));
        }
        sim.bag_items = self.after_reagents;
        for (slot, item) in self.outputs {
            self.affected_bags.insert(slot.0);
            sim.bag_items.insert(slot, item);
            sim.new_bag_items.insert(slot);
        }
        for &(id, quantity) in &plan.reagents.currencies {
            sim.currency_info
                .get_mut(&(id as i32))
                .expect("craft currencies were checked before the inventory commit")
                .quantity -= quantity;
        }
        sim.crafting.completed_recipe_ids.insert(plan.recipe_id);
        Completion::Committed {
            affected_bags: self.affected_bags,
            output_guid: item_guid_for_bag_slot(first_bag, first_slot, plan.output_item_id),
            skill_changed: apply_outcome(sim, plan.recipe_id, now),
        }
    }
}

fn apply_outcome(sim: &mut SimState, recipe_id: i32, at: f64) -> bool {
    let craft = &mut sim.crafting.forever;
    let Some(outcome) = craft
        .outcomes
        .get_mut(&recipe_id)
        .and_then(VecDeque::pop_front)
    else {
        return false;
    };
    if outcome.cooldown_seconds > 0.0 {
        sim.spell_cooldowns.insert(
            recipe_id as u32,
            SpellCooldownState {
                start: at,
                duration: outcome.cooldown_seconds,
            },
        );
    }
    let Some(skill) = craft.skills.get_mut(&outcome.skill_line_id) else {
        return false;
    };
    let rank = skill
        .rank
        .saturating_add(outcome.skill_points)
        .min(skill.max_rank);
    let changed = skill.rank != rank;
    skill.rank = rank;
    changed
}

pub(crate) fn skill_rank(sim: &SimState, skill_line_id: i32) -> Option<(i32, i32)> {
    let skill = sim.crafting.forever.skills.get(&skill_line_id)?;
    Some((skill.rank, skill.max_rank))
}

pub(crate) fn register_admin(builder: TableBuilder) -> LuaResult<TableBuilder> {
    builder
        .set_function("SetCraftingFacility", set_facility)?
        .set_function("SetCraftingSkill", set_skill)?
        .set_function("QueueCraftingOutcome", queue_outcome)
}

fn read_id_set(state: &LuaState, argument: i32) -> LuaResult<HashSet<u32>> {
    let Val::Table(table) = stack_val(state, argument) else {
        return Err(runtime_error(
            "crafting facility expects lists of positive IDs",
        ));
    };
    state
        .gc
        .tables
        .get(table)
        .map(|table| table.array_slice())
        .unwrap_or_default()
        .iter()
        .map(|value| match value {
            Val::Num(value)
                if value.fract() == 0.0 && *value >= 1.0 && *value <= f64::from(u32::MAX) =>
            {
                Ok(*value as u32)
            }
            _ => Err(runtime_error("invalid crafting facility ID")),
        })
        .collect()
}

fn set_facility(state: &mut LuaState) -> LuaResult<u32> {
    let focus_ids = read_id_set(state, 1)?;
    let tool_categories = read_id_set(state, 2)?;
    let mut sim = borrow_state_mut(state)?;
    sim.crafting.forever.focus_ids = focus_ids;
    sim.crafting.forever.tool_categories = tool_categories;
    Ok(0)
}

fn set_skill(state: &mut LuaState) -> LuaResult<u32> {
    let skill_line_id = i32::from_stack(state, 1)?;
    let rank = i32::from_stack(state, 2)?;
    let max_rank = i32::from_stack(state, 3)?;
    if skill_line_id <= 0 || rank < 0 || max_rank < rank {
        return Err(runtime_error("invalid crafting skill rank or skill line"));
    }
    borrow_state_mut(state)?
        .crafting
        .forever
        .skills
        .insert(skill_line_id, SkillRank { rank, max_rank });
    Ok(0)
}

fn queue_outcome(state: &mut LuaState) -> LuaResult<u32> {
    let recipe_id = i32::from_stack(state, 1)?;
    let skill_line_id = i32::from_stack(state, 2)?;
    let skill_points = i32::from_stack(state, 3)?;
    let cooldown_seconds = f64::from_stack(state, 4)?;
    if profession_data::get_recipe(recipe_id).is_none()
        || skill_line_id <= 0
        || skill_points < 0
        || !cooldown_seconds.is_finite()
        || !(0.0..=f64::from(i32::MAX) / 1000.0).contains(&cooldown_seconds)
    {
        return Err(runtime_error("invalid crafting outcome"));
    }
    borrow_state_mut(state)?
        .crafting
        .forever
        .outcomes
        .entry(recipe_id)
        .or_default()
        .push_back(CraftOutcome {
            skill_line_id,
            skill_points,
            cooldown_seconds,
        });
    Ok(0)
}
