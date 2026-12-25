//! Crafting catalog rows from the pinned Forever 70707 client.

use super::{ProfessionInfo, ReagentSlot, RecipeCategory, RecipeEntry};
use crate::items::ItemInfo;
use crate::spells::SpellInfo;

/// DB2 identity, progression thresholds and crafting inputs for one recipe.
pub(crate) struct ForeverRecipe {
    pub(crate) recipe: RecipeEntry,
    pub(crate) base_skill_line: i32,
    pub(crate) skill_up_line: i32,
    pub(crate) ability_id: i32,
    pub(crate) required_rank: i32,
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

fn reagent(item_id: u32, quantity: i32) -> ReagentSlot {
    ReagentSlot {
        item_id,
        quantity,
        dependent_reagents: &[],
    }
}

include!("forever_data.rs");
include!("forever_previews.rs");

/// Explicit scenario fixtures from the original catalogue. They remain queryable by ID,
/// but never appear in the client's profession lists or as generated spell records.
pub(super) static FIXTURES: std::sync::LazyLock<Vec<RecipeEntry>> =
    std::sync::LazyLock::new(|| {
        let rows: &[(i32, &str, i32, i32, i32, u32, &[(u32, i32)])] = &[
            (
                100001,
                "Khaz Algar Helm",
                3,
                1,
                590,
                211993,
                &[(210934, 12), (210937, 2)],
            ),
            (
                100002,
                "Khaz Algar Breastplate",
                3,
                1,
                590,
                211996,
                &[(210934, 16), (210937, 3)],
            ),
            (
                100003,
                "Khaz Algar Gauntlets",
                2,
                1,
                580,
                211994,
                &[(210934, 8), (210937, 2)],
            ),
            (
                100004,
                "Khaz Algar Greaves",
                3,
                1,
                590,
                211992,
                &[(210934, 14), (210937, 2)],
            ),
            (
                100005,
                "Greatsword of Radiant Dawn",
                4,
                2,
                610,
                229181,
                &[(210934, 20), (210937, 4), (210935, 2)],
            ),
            (
                100006,
                "Khaz Algar Mace",
                2,
                2,
                580,
                0,
                &[(210934, 10), (210937, 2)],
            ),
            (100007, "Khaz Algar Ingot", 1, 3, 1, 210934, &[(210930, 3)]),
            (100008, "Aqirite Ingot", 2, 3, 1, 210935, &[(210931, 3)]),
            (
                100009,
                "Khaz Algar Shield Spike",
                2,
                4,
                1,
                0,
                &[(210934, 6), (210937, 1)],
            ),
            (
                100010,
                "Khaz Algar Weapon Chain",
                2,
                4,
                1,
                0,
                &[(210934, 8), (210937, 1)],
            ),
        ];
        rows.iter()
            .map(
                |&(recipe_id, name, grey_rank, category_id, item_level, output_item_id, inputs)| {
                    RecipeEntry {
                        recipe_id,
                        name,
                        learned: true,
                        craftable: true,
                        yellow_rank: 0,
                        grey_rank,
                        skill_ups: 0,
                        skill_line_id: 2938,
                        category_id,
                        item_level,
                        output_item_id,
                        output_quantity: 1,
                        reagents: inputs
                            .iter()
                            .map(|&(item, count)| reagent(item, count))
                            .collect(),
                    }
                },
            )
            .collect()
    });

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
        .find(|row| {
            row.profession == profession && forever_parent_line(row.skill_line_id).is_none()
        })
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
