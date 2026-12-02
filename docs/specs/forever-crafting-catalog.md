# Forever crafting catalog

The modeled catalog contains 15 item-producing recipes from Forever `1.60.1.70707` across eight professions. The generated rows supply recipe, item and spell queries. The active professions session supplies the base skill line for recipe and category lists. The player's learned recipes, ranks and facilities supply availability in that session.

## Data contract

- `SkillLineAbility` supplies the recipe spell, ability ID, base skill line, skill-up line, category and rank thresholds. `TradeSkillCategory` supplies the category hierarchy and order.
- `SpellEffect` supplies the output item and quantity. `SpellReagents` supplies ordered item and count pairs. The retained effects all create one kind of item with a fixed quantity. The cast bar and spell preview read their base duration from the [71139 recipe cast times](../wiki/systems/forever-economy.md#recipe-cast-times).
- `Item` and `ItemSparse` supply item metadata, including icons, stack limits and the vendor resale value. `SpellName`, `Spell` and `SpellMisc` supply recipe spell metadata.
- `SpellCastingRequirements` and `SpellTotems` supply focus and tool category IDs. `SpellFocusObject` and `TotemCategory` supply the displayed names. `GetRecipeRequirements` reads the current scenario facilities.

Regenerate with `python3 tools/gen_forever_crafting_catalog.py`. The `--check` option verifies that the checked-in Rust rows reproduce from the SHA-256-checked CSV subsets. [Pinned source manifest](../../data/db2/wowforever-1.60.1.70707/crafting-catalog/provenance.json)

## Simulator policy

An explicit profession session uses the corresponding modeled rows. The seed roster and out-of-session fixture lists retain their previous defaults. Explicit recipe lookup preserves old fixture IDs. A recipe's learned state comes from the same model that handles `A_Admin.LearnRecipe` and `A_Admin.UnlearnRecipe`.

Base cast times and yellow/gray thresholds come from the client data. The simulator derives the green cutoff from their midpoint. The display bands do not predict server skill-up outcomes. Ranks and facilities can be supplied by scenarios independently of the catalog.

The original Forever professions entry path is exercised by `tests/forever_crafting_catalog.rs` with tailoring and mining. It covers recipe identity, session isolation, `2 × 2589 → 1 × 2996`, Brown Linen Vest (2385) using the bolt and Coarse Thread, bronze's two-item yield and the forge requirement.
