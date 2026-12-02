//! Forever class trainers supply prices, requirements and rank relationships.
use super::{TrainedClassSpell, TrainerService, TrainerServiceType, TrainerType};
use crate::lua_api::SimState;
use crate::lua_api::globals::{admin_interactions, spellbook_data};
use crate::lua_api::methods::{borrow_state, borrow_state_mut};
use crate::lua_api::script_helpers::fire_named_event_state;
use crate::lua_bridge::FromStack;
use rilua::{LuaResult, Val, runtime_error, vm::state::LuaState};
use serde::Deserialize;

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct Offer {
    #[serde(rename = "spellID")]
    spell_id: u32,
    #[serde(rename = "previousRankSpellID")]
    previous_rank: Option<u32>,
    name: String,
    rank_text: String,
    icon: u32,
    cost: u64,
    required_level: Option<u32>,
}

pub(crate) fn open(state: &mut LuaState) -> LuaResult<u32> {
    let json = String::from_stack(state, 1)?;
    let offers: Vec<Offer> =
        serde_json::from_str(&json).map_err(|e| runtime_error(e.to_string()))?;
    let mut ids = std::collections::HashSet::new();
    let mut services = Vec::with_capacity(offers.len());
    for row in offers {
        if row.spell_id == 0
            || !ids.insert(row.spell_id)
            || row.previous_rank == Some(row.spell_id)
            || row.previous_rank == Some(0)
            || row.cost > (1u64 << 53) - 1
        {
            return Err(runtime_error(
                "invalid class trainer service or duplicate spell ID",
            ));
        }
        services.push(TrainerService {
            spell_id: row.spell_id,
            name: row.name,
            sub_text: row.rank_text,
            service_type: TrainerServiceType::Available,
            icon: row.icon,
            cost: row.cost,
            required_level: row.required_level,
            required_skill: None,
            ability_requirements: Vec::new(),
            is_profession: false,
            previous_rank_spell_id: row.previous_rank,
        });
    }
    {
        let mut sim = borrow_state_mut(state)?;
        for service in &mut services {
            service.service_type = availability(&sim, service);
        }
        sim.trainer.class_trainer_for = Some(sim.player.class_index);
        sim.trainer.trainer_type = TrainerType::General;
        sim.trainer.selected_service_index = None;
        sim.trainer.services = services;
    }
    admin_interactions::show_player_interaction(state, "Trainer")?;
    fire_named_event_state(state, "TRAINER_UPDATE", &[]);
    Ok(0)
}

fn knows(sim: &SimState, id: u32) -> bool {
    sim.known_spells.contains(&id) || spellbook_data::player_knows_catalogue_spell(sim, id)
}

fn availability(sim: &SimState, service: &TrainerService) -> TrainerServiceType {
    if knows(sim, service.spell_id) {
        TrainerServiceType::Used
    } else if service
        .previous_rank_spell_id
        .is_some_and(|id| !knows(sim, id))
        || service
            .required_level
            .is_some_and(|level| i64::from(sim.player.level) < i64::from(level))
        || service
            .required_skill
            .as_ref()
            .is_some_and(|skill| !skill.met)
        || service
            .ability_requirements
            .iter()
            .any(|ability| !ability.met)
    {
        TrainerServiceType::Unavailable
    } else {
        TrainerServiceType::Available
    }
}

pub(crate) fn buy(state: &mut LuaState, index: i32) -> LuaResult<u32> {
    let paid = {
        let mut sim = borrow_state_mut(state)?;
        if sim.trainer.class_trainer_for != Some(sim.player.class_index) {
            return Ok(0);
        }
        let Some(row) = sim.trainer.service_at(index).cloned() else {
            return Ok(0);
        };
        let Ok(cost) = i64::try_from(row.cost) else {
            return Ok(0);
        };
        if row.service_type != TrainerServiceType::Available
            || availability(&sim, &row) != TrainerServiceType::Available
            || sim.player.money < cost
        {
            return Ok(0);
        }
        let class = sim.player.class_index;
        sim.trainer
            .trained_class_spells
            .entry(class)
            .or_default()
            .push(TrainedClassSpell {
                spell_id: row.spell_id,
                name: row.name,
                rank_text: row.sub_text,
                icon: row.icon,
                previous_rank_spell_id: row.previous_rank_spell_id,
            });
        sim.player.money -= cost;
        // Recompute only successors of this purchase. Other unavailable rows may have
        // host restrictions that are independent of spell and level prerequisites.
        let mut services = std::mem::take(&mut sim.trainer.services);
        for service in &mut services {
            if service.spell_id == row.spell_id
                || service.previous_rank_spell_id == Some(row.spell_id)
            {
                service.service_type = availability(&sim, service);
            }
        }
        sim.trainer.services = services;
        cost
    };
    if paid != 0 {
        fire_named_event_state(state, "PLAYER_MONEY", &[]);
    }
    fire_named_event_state(state, "SPELLS_CHANGED", &[]);
    fire_named_event_state(state, "TRAINER_UPDATE", &[]);
    Ok(0)
}

pub(crate) fn highest_rank(state: &mut LuaState) -> LuaResult<u32> {
    let raw = rilua::table_security::unwrap_secret(state, crate::lua_bridge::stack_val(state, 1))?;
    let resolved = crate::c_api::c_spell::read_spell_identifier_value(state, raw)?;
    let sim = borrow_state(state)?;
    let id = resolved.or_else(|| {
        let name = crate::lua_api::methods::val_to_string(state, raw)?;
        spellbook_data::find_player_spell_by_name(&sim, &name)
    });
    let highest = id.is_some_and(|id| knows(&sim, id) && !spellbook_data::is_lower_rank(&sim, id));
    drop(sim);
    state.push(Val::Bool(highest));
    Ok(1)
}
