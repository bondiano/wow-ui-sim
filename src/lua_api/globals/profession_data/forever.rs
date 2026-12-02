//! Crafting catalog rows from the pinned Forever 70707 client.

use super::{ProfessionInfo, RecipeCategory, RecipeEntry, reagent};
use crate::items::ItemInfo;
use crate::spells::SpellInfo;

/// DB2 identity, progression thresholds and crafting inputs for one recipe.
pub(crate) struct ForeverRecipe {
    pub(crate) recipe: RecipeEntry,
    pub(crate) base_skill_line: i32,
    pub(crate) skill_up_line: i32,
    pub(crate) ability_id: i32,
    pub(crate) required_rank: i32,
    pub(crate) yellow: i32,
    pub(crate) gray: i32,
    pub(crate) skill_ups: i32,
    focus: Option<u32>,
    tools: &'static [u32],
    spell: SpellInfo,
    description: &'static str,
}

struct ForeverCategory {
    category: RecipeCategory,
    skill_line_id: i32,
}

pub(crate) struct RecipePreview {
    pub(crate) name: &'static str,
    pub(crate) icon: u32,
    pub(crate) cast_ms: u32,
}

include!("forever_data.rs");
include!("forever_previews.rs");

pub(crate) fn forever_recipe_preview(spell_id: u32) -> Option<&'static RecipePreview> {
    RECIPE_PREVIEWS.get(&spell_id)
}

pub(crate) fn forever_recipe(id: i32) -> Option<&'static ForeverRecipe> {
    RECIPES.iter().find(|row| row.recipe.recipe_id == id)
}

pub(crate) fn forever_recipe_requirements(recipe_id: i32) -> (Option<u32>, &'static [u32]) {
    forever_recipe(recipe_id).map_or((None, &[]), |row| (row.focus, row.tools))
}

pub(crate) fn forever_recipe_spell(id: u32) -> Option<&'static SpellInfo> {
    forever_recipe(i32::try_from(id).ok()?).map(|row| &row.spell)
}

pub(crate) fn forever_recipe_description(id: u32) -> Option<&'static str> {
    forever_recipe(i32::try_from(id).ok()?).map(|row| row.description)
}

pub(crate) fn forever_recipe_item(id: u32) -> Option<&'static ItemInfo> {
    ITEMS.get(&id)
}

pub(super) fn profession(id: i32) -> Option<&'static ProfessionInfo> {
    PROFESSIONS.iter().find(|row| row.skill_line_id == id)
}

pub(crate) fn base_line_for_profession(profession: i32) -> Option<i32> {
    PROFESSIONS
        .iter()
        .find(|row| row.profession == profession && row.parent_profession_name.is_empty())
        .map(|row| row.skill_line_id)
}

pub(super) fn category(id: i32) -> Option<&'static RecipeCategory> {
    CATEGORIES
        .iter()
        .find(|row| row.category.category_id == id)
        .map(|row| &row.category)
}

pub(crate) fn forever_session_recipe_ids(base_id: i32) -> Vec<i32> {
    RECIPES
        .iter()
        .filter(|row| row.base_skill_line == base_id || row.skill_up_line == base_id)
        .map(|row| row.recipe.recipe_id)
        .collect()
}

pub(crate) fn forever_session_category_ids(base_id: i32) -> Vec<i32> {
    let roots: Vec<_> = CATEGORIES
        .iter()
        .filter(|row| row.skill_line_id == base_id)
        .map(|row| row.category.category_id)
        .collect();
    CATEGORIES
        .iter()
        .filter(|row| {
            roots.contains(&row.category.category_id)
                || roots.contains(&row.category.parent_category_id)
        })
        .map(|row| row.category.category_id)
        .collect()
}

pub(crate) fn forever_parent_line(child_id: i32) -> Option<i32> {
    RECIPES
        .iter()
        .find(|row| row.skill_up_line == child_id)
        .map(|row| row.base_skill_line)
}

pub(crate) fn forever_child_lines(base_id: i32) -> impl Iterator<Item = &'static ProfessionInfo> {
    PROFESSIONS
        .iter()
        .filter(move |row| forever_parent_line(row.skill_line_id) == Some(base_id))
}

pub(crate) fn forever_recipe_focus_name(focus_id: u32) -> Option<&'static str> {
    FOCUS_NAMES
        .iter()
        .find_map(|&(id, name)| (id == focus_id).then_some(name))
}

pub(crate) fn forever_recipe_tool_name(tool_id: u32) -> Option<&'static str> {
    TOOL_NAMES
        .iter()
        .find_map(|&(id, name)| (id == tool_id).then_some(name))
}
