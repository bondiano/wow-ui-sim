#![cfg(feature = "client-wowforever")]

use wow_ui_sim::lua_api::WowLuaEnv;

fn blacksmith(rough_stone: i32) -> WowLuaEnv {
    let env = WowLuaEnv::new().expect("Forever Lua runtime");
    env.exec(&format!(
        r#"
        A_Admin.SetManualClock(0)
        A_Admin.ClearBags()
        A_Admin.AddBagItem(0, 1, 2835, {rough_stone})
        A_Admin.LearnRecipe(2660)
        C_TradeSkillUI.OpenTradeSkill(164)
        local frame = CreateFrame('Frame')
        for _, name in ipairs({{'TRADE_SKILL_CRAFT_BEGIN', 'TRADE_SKILL_ITEM_CRAFTED_RESULT',
                                'UNIT_SPELLCAST_SUCCEEDED', 'UNIT_SPELLCAST_INTERRUPTED',
                                'UNIT_SPELLCAST_FAILED', 'UPDATE_TRADESKILL_CAST_STOPPED'}}) do
            frame:RegisterEvent(name)
        end
        craftObservations = {{ began = {{}}, finished = {{}}, success = 0, interrupted = 0,
                               failed = 0, stopped = 0 }}
        frame:SetScript('OnEvent', function(_, event, first, _, spellID)
            local trace = craftObservations
            if event == 'TRADE_SKILL_CRAFT_BEGIN' then
                trace.began[#trace.began + 1] = {{ id = first, ore = C_Item.GetItemCount(2835) }}
            elseif event == 'TRADE_SKILL_ITEM_CRAFTED_RESULT' then
                trace.finished[#trace.finished + 1] = first
            elseif event == 'UPDATE_TRADESKILL_CAST_STOPPED' then
                trace.stopped = trace.stopped + 1
            elseif first == 'player' and spellID == 2660 then
                if event == 'UNIT_SPELLCAST_SUCCEEDED' then
                    trace.success = trace.success + 1
                elseif event == 'UNIT_SPELLCAST_FAILED' then
                    trace.failed = trace.failed + 1
                else
                    trace.interrupted = trace.interrupted + 1
                end
            end
        end)
        function FinishActiveCraft()
            local _, _, _, _, endMS = UnitCastingInfo('player')
            assert(endMS)
            A_Admin.AdvanceTime(math.max(0, endMS / 1000 - GetTime()) + 0.001)
        end
        "#,
    ))
    .expect("crafting scenario fixture and event recorder");
    env
}

#[test]
fn recipe_spell_info_predicts_each_tailoring_cast_before_learning_it() {
    let env = WowLuaEnv::new().expect("Forever Lua runtime");
    env.exec(
        r#"
        A_Admin.SetManualClock(0)
        A_Admin.ClearBags()
        A_Admin.AddBagItem(0, 1, 2589, 2)
        A_Admin.AddBagItem(0, 2, 2320, 1)
        C_TradeSkillUI.OpenTradeSkill(197)
        for _, row in ipairs({{2963, 3000, 2996}, {2385, 5125, 2568}}) do
            local recipe, expectedMS, product = unpack(row)
            A_Admin.UnlearnRecipe(recipe)
            local info = C_Spell.GetSpellInfo(recipe)
            assert(info.spellID == recipe and info.castTime == expectedMS, 'catalog preview')
            assert(select(4, GetSpellInfo(recipe)) == expectedMS, 'legacy preview')
            A_Admin.LearnRecipe(recipe)
            assert(C_TradeSkillUI.CraftRecipe(recipe))
            local _, _, _, startMS, endMS = UnitCastingInfo('player')
            assert(endMS - startMS == info.castTime, 'cast bar duration differs from preview')
            A_Admin.AdvanceTime(info.castTime / 1000 - 0.125)
            assert(C_Item.GetItemCount(product) == 0, 'craft finished early')
            A_Admin.AdvanceTime(0.125)
            assert(C_Item.GetItemCount(product) == 1, 'craft missing at predicted completion')
        end
        local potion = C_Spell.GetSpellInfo(2331)
        assert(potion.name == 'Minor Mana Potion' and potion.iconID == 136235 and potion.castTime == 3000)
        assert(select(4, GetSpellInfo(11479)) == 25000, 'Transmute: Iron to Gold')
        assert(C_Spell.GetSpellInfo(1752).castTime == 0, 'Sinister Strike is instant')
        assert(C_Spell.GetSpellInfo(4294967295) == nil, 'unknown spell')
        "#,
    )
    .expect("modern and legacy recipe previews match the observed craft and inventory deadlines");
}

#[test]
fn forever_crafts_settle_individually_and_stop_the_batch_on_interrupt() {
    let env = blacksmith(3);
    env.exec(
        r#"
        local trace = craftObservations
        assert(C_TradeSkillUI.CraftRecipe(2660, 3))
        assert(C_TradeSkillUI.GetRemainingRecasts() == 2)
        assert(#trace.began == 1 and trace.began[1].id == 2660 and trace.began[1].ore == 3)
        A_Admin.AdvanceTime(1)
        assert(C_Item.GetItemCount(2835) == 3 and C_Item.GetItemCount(2862) == 0)
        assert(#trace.finished == 0 and trace.success == 0)

        FinishActiveCraft()
        assert(C_Item.GetItemCount(2835) == 2 and C_Item.GetItemCount(2862) == 1)
        assert(trace.success == 1 and #trace.finished == 1)
        assert(C_TradeSkillUI.GetRemainingRecasts() == 1)
        assert(#trace.began == 2 and trace.began[2].ore == 2)
        local crafted = trace.finished[1]
        assert(crafted.itemID == 2862 and crafted.quantity == 1)
        local location = { bagID = 0, slotIndex = 2 }
        assert(crafted.itemGUID == C_Item.GetItemGUID(location) and crafted.itemGUID ~= '', 'craft result GUID')
        assert(crafted.hyperlink == C_Container.GetContainerItemLink(0, 2) and crafted.hyperlink:find('item:2862'),
            'craft result hyperlink')

        assert(SpellStopCasting())
        A_Admin.AdvanceTime(10)
        assert(trace.interrupted == 1 and trace.stopped == 1)
        assert(trace.success == 1 and #trace.finished == 1 and #trace.began == 2)
        assert(C_Item.GetItemCount(2835) == 2 and C_Item.GetItemCount(2862) == 1)
        assert(C_TradeSkillUI.GetRemainingRecasts() == 0 and not UnitCastingInfo('player'))
        "#,
    )
    .expect("only the completed cast spends ingredients and returns the output");
}

#[test]
fn forever_craft_revalidates_inputs_at_completion() {
    let env = blacksmith(1);
    env.exec(
        r#"
        local trace = craftObservations
        assert(C_TradeSkillUI.CraftRecipe(2660))
        A_Admin.SetReagentCount(2835, 0)
        FinishActiveCraft()
        assert(C_Item.GetItemCount(2862) == 0)
        assert(#trace.finished == 0 and trace.success == 0 and trace.failed == 1)
        assert(trace.stopped == 1 and not UnitCastingInfo('player'))

        A_Admin.SetReagentCount(2835, 1)
        A_Admin.UnlearnRecipe(2660)
        assert(not C_TradeSkillUI.CraftRecipe(2660))
        assert(#trace.began == 1 and C_Item.GetItemCount(2835) == 1)
        "#,
    )
    .expect("missing reagents at commit and unknown recipes at launch preserve inventory");
}

#[test]
fn forever_crafting_reuses_a_slot_freed_by_the_same_cast() {
    let env = blacksmith(2);
    {
        let mut sim = env.state().borrow_mut();
        sim.bag_info.retain(|bag, _| *bag == 0);
        sim.bag_info.get_mut(&0).expect("backpack").num_slots = 1;
    }
    env.exec(
        r#"
        assert(not C_TradeSkillUI.CraftRecipe(2660))
        assert(#craftObservations.began == 0 and C_Item.GetItemCount(2835) == 2)
        A_Admin.SetReagentCount(2835, 1)
        assert(C_TradeSkillUI.CraftRecipe(2660))
        FinishActiveCraft()
        assert(C_Container.GetContainerItemID(0, 1) == 2862)
        assert(C_Item.GetItemCount(2835) == 0 and C_Item.GetItemCount(2862) == 1)
        "#,
    )
    .expect("inventory capacity checks include slots freed by consuming reagents");
}

#[test]
fn forever_crafting_rechecks_bank_access_before_spending_bank_reagents() {
    let env = blacksmith(1);
    env.state().borrow_mut().bank_reagent_object = None;
    env.exec(
        r#"
        A_Admin.ClearBags()
        A_Admin.AddBagItem(-1, 1, 2835, 1)
        assert(not ReagentsFromBankAllowed())
        assert(C_TradeSkillUI.GetCraftableCount(2660) == 0)
        assert(not C_TradeSkillUI.CraftRecipe(2660))
        "#,
    )
    .expect("an unavailable bank cannot supply materials");
    env.state().borrow_mut().bank_reagent_object = Some(true);
    env.exec(
        r#"
        assert(ReagentsFromBankAllowed())
        assert(C_TradeSkillUI.GetCraftableCount(2660) == 1)
        assert(C_TradeSkillUI.CraftRecipe(2660))
        "#,
    )
    .expect("the allowed character bank can supply the craft");
    env.state().borrow_mut().bank_reagent_object = None;
    env.exec(
        r#"
        FinishActiveCraft()
        assert(C_Item.GetItemCount(2835) == 1 and C_Item.GetItemCount(2862) == 0)
        assert(craftObservations.failed == 1 and #craftObservations.finished == 0)
        "#,
    )
    .expect("losing bank access during a cast spends nothing");
}

#[test]
fn forever_reagent_cost_read_distinguishes_empty_schematic_from_unknown_recipe() {
    let env = blacksmith(1);
    env.exec("assert(not C_TradeSkillUI.HasNoReagentCost(2660))")
        .expect("a required reagent makes the recipe cost resources");
    env.state()
        .borrow_mut()
        .crafting
        .reagents
        .recipe_slots
        .insert(2660, Vec::new());
    env.exec(
        r#"
        assert(C_TradeSkillUI.HasNoReagentCost(2660))
        assert(not C_TradeSkillUI.HasNoReagentCost(0))
        "#,
    )
    .expect("an explicit empty cost applies only to the modeled recipe");
}

#[test]
fn forever_bronze_craft_needs_a_forge_and_settles_two_bars_with_a_scripted_outcome() {
    let env = WowLuaEnv::new().expect("Forever Lua runtime");
    env.exec(
        r#"
        A_Admin.SetManualClock(0)
        A_Admin.ClearBags()
        A_Admin.AddBagItem(0, 1, 2840, 2)
        A_Admin.AddBagItem(0, 2, 3576, 2)
        A_Admin.LearnRecipe(2659)
        A_Admin.SetCraftingSkill(186, 65, 66)
        A_Admin.QueueCraftingOutcome(2659, 186, 2, 8)
        C_TradeSkillUI.OpenTradeSkill(186)
        assert(C_TradeSkillUI.GetBaseProfessionInfo().skillLevel == 65, 'supplied starting rank')
        assert(not C_TradeSkillUI.CraftRecipe(2659), 'craft blocked without a forge')
        assert(C_Item.GetItemCount(2840) == 2 and C_Item.GetItemCount(3576) == 2, 'ingredients unchanged')

        local frame = CreateFrame('Frame')
        frame:RegisterEvent('TRADE_SKILL_ITEM_CRAFTED_RESULT')
        frame:RegisterEvent('SKILL_LINES_CHANGED')
        local result, skillChanges = nil, 0
        frame:SetScript('OnEvent', function(_, event, data)
            if event == 'TRADE_SKILL_ITEM_CRAFTED_RESULT' then result = data
            else skillChanges = skillChanges + 1 end
        end)
        A_Admin.SetCraftingFacility({3}, {})
        assert(C_TradeSkillUI.CraftRecipe(2659, 2), 'two casts admitted at forge')
        local _, _, _, startMS, endMS = UnitCastingInfo('player')
        assert(endMS - startMS == 3000, 'pinned cast interval')
        A_Admin.AdvanceTime(3)
        assert(C_Item.GetItemCount(2840) == 1 and C_Item.GetItemCount(3576) == 1, 'one cast worth of ingredients')
        assert(C_Item.GetItemCount(2841) == 2 and result.quantity == 2 and result.itemID == 2841, 'two bars issued')
        assert(C_TradeSkillUI.GetBaseProfessionInfo().skillLevel == 66 and skillChanges == 1, 'gain capped at 66')
        assert(not UnitCastingInfo('player') and not C_TradeSkillUI.CraftRecipe(2659), 'cooldown halts the batch')
        assert(C_TradeSkillUI.GetRecipeCooldown(2659) == 8, 'cooldown readback')
        A_Admin.AdvanceTime(8)
        assert(C_TradeSkillUI.CraftRecipe(2659), 'craft accepted after cooldown')
        A_Admin.AdvanceTime(3)
        assert(C_Item.GetItemCount(2841) == 4 and skillChanges == 1, 'queued outcome consumed exactly once')
        "#,
    )
    .expect("profile data, cast settlement, skill, and cooldown agree through public Lua queries");
}
