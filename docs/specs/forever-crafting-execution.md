# Forever craft execution

Forever uses the player cast scheduler for `C_TradeSkillUI.CraftRecipe`. An accepted cast publishes `TRADE_SKILL_CRAFT_BEGIN(recipeSpellID)` while the original reagents are still available. A finished cast updates inventory and currencies before publishing its spell and craft result events. Each repeat settles separately and begins after the previous result. Stopping a cast discards the queued repeats. The simulator rechecks the recipe, facilities, reagents and output capacity at settlement. With `ReagentsFromBankAllowed()`, the ingredient check and spend also include available character bank slots. Output goes into carried bags.

The recipe ID in `TRADE_SKILL_CRAFT_BEGIN` and the `CraftingItemResultData` payload are declared by Forever 70707. The order of start, completion and inventory events is inferred. `CraftRecipe` retains its existing simulator Boolean for callers that inspect acceptance. Accepted casts can still fail before settlement. Client profiles other than Forever use the existing immediate path.

## Scenario inputs

- `A_Admin.SetCraftingFacility(focusIDs, toolCategoryIDs)` replaces the available focus and tool category IDs. The lists are observations supplied by the scenario. An empty list means no corresponding facilities are available.
- `A_Admin.SetCraftingSkill(skillLineID, rank, maxRank)` supplies an observed skill rank. The skill line ID comes from the profession read relevant to the scenario.
- `A_Admin.QueueCraftingOutcome(recipeID, skillLineID, points, cooldownSeconds)` supplies the next successful cast's optional skill gain and ordinary cooldown. Pass zero for an absent gain or cooldown. The outcome is consumed on success. A supplied skill gain is capped at the supplied rank maximum. Use `A_Admin.SetSpellCooldown` for a cooldown already in progress.

The catalogue supplies the item yield, demonstrated by Forever recipe 2659 producing two bars. Skills, facilities, cooldown outcomes and spell charge availability come from scenario observations. Native skill-up probability, shared cooldown policy and exact event timing need separate capture.

The newer Forever 71037 UI calls `HasNoReagentCost(recipeID)` to decide whether to offer tracking or multiple casts. Its declaration comes from the 71037 cache. The simulator derives the answer from modeled required reagent slots. An absent recipe has no known free cost. The API supports launches with the newer UI cache and is absent from the pinned 70707 consumer.

## Verification

`tests/forever_crafting_execution.rs` drives the public recipe and interrupt functions through the real Lua runtime. `A_Admin.AdvanceTime` uses the same cast producer as a simulator update. Assertions check the actual inventory, result identity, skill and cooldown reads, interrupted repeats, and the slot freed by consuming a reagent.
