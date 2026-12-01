//! Forever recipe records through the original professions entry point.

#![cfg(feature = "client-wowforever")]

#[test]
fn tailoring_and_mining_publish_their_pinned_recipes() {
    let env = crate::common::forever_game_env();
    env.exec(r#"
        local api = C_TradeSkillUI
        assert(select(4, GetBuildInfo()) == 16001)
        local before1, before2 = GetProfessions()
        assert(GetProfessionInfo(before1) == 'Blacksmithing')
        assert(GetProfessionInfo(before2) == 'Mining')

        A_Admin.LearnRecipe(2963)
        OpenProfessionUIToSkillLine(197)
        assert(ProfessionsFrame.CraftingPage:IsVisible())
        assert(api.GetBaseProfessionInfo().professionID == 197)
        assert(api.GetProfessionSkillLineID(Enum.Profession.Tailoring) == 197)
        assert(api.GetProfessionInfoByRecipeID(2963).professionID == 197)
        assert(api.IsRecipeInSkillLine(2963, 2948) and not api.IsRecipeInSkillLine(2963, 186))
        assert(tContains(api.GetAllRecipeIDs(), 2963))
        assert(not tContains(api.GetAllRecipeIDs(), 2659))
        assert(not tContains(api.GetAllRecipeIDs(), 100001))
        assert(tContains(api.GetFilteredRecipeIDs(), 2963))
        assert(tContains({api.GetCategories()}, 2576))
        local information = api.GetRecipeInfo(2963)
        assert(information.learned and information.skillLineAbilityID == 2359)
        assert(information.categoryID == 2576 and information.maxTrivialLevel == 50)
        assert(api.GetCategoryInfo(2576).parentCategoryID == 2435)
        assert(C_Spell.GetSpellInfo(2963).name == 'Bolt of Linen Cloth')
        local linen = api.GetRecipeSchematic(2963, false)
        assert(linen.outputItemID == 2996 and linen.quantityMin == 1 and linen.quantityMax == 1)
        local ingredient = linen.reagentSlotSchematics[1]
        assert(ingredient.reagents[1].itemID == 2589 and ingredient.quantityRequired == 2)
        assert(C_Item.GetItemInfo(2589) == 'Linen Cloth')
        assert(api.GetRecipeOutputItemData(2963, {}).hyperlink:find('Bolt of Linen Cloth', 1, true))
        assert(api.GetRecipeSchematic(100001, false) ~= nil, 'existing explicit fixture')

        A_Admin.UnlearnRecipe(2963)
        api.SetShowUnlearned(false)
        assert(not api.GetRecipeInfo(2963).learned)
        assert(not tContains(api.GetFilteredRecipeIDs(), 2963))
        api.SetShowUnlearned(true)
        assert(tContains(api.GetFilteredRecipeIDs(), 2963))

        A_Admin.LearnRecipe(2659)
        OpenProfessionUIToSkillLine(186)
        assert(ProfessionsFrame.CraftingPage:IsVisible())
        assert(api.GetBaseProfessionInfo().professionID == 186)
        assert(tContains(api.GetAllRecipeIDs(), 2659) and not tContains(api.GetAllRecipeIDs(), 2963))
        local req = api.GetRecipeRequirements(2659)
        assert(#req == 1 and req[1].type == Enum.RecipeRequirementType.SpellFocus)
        assert(req[1].name == 'Forge' and not req[1].met)
        A_Admin.SetCraftingFacility({3}, {})
        assert(api.GetRecipeRequirements(2659)[1].met)
        local bronze = api.GetRecipeSchematic(2659, false)
        assert(bronze.outputItemID == 2841 and bronze.quantityMin == 2 and bronze.quantityMax == 2)
        assert(bronze.reagentSlotSchematics[1].reagents[1].itemID == 2840)
        assert(bronze.reagentSlotSchematics[2].reagents[1].itemID == 3576)
        assert(GetProfessions() == before1 and select(2, GetProfessions()) == before2)
    "#).expect("original Forever profession window consumes the catalog");
}
