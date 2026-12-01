#![cfg(feature = "client-wowforever")]

use wow_ui_sim::lua_api::WowLuaEnv;

#[test]
fn harvest_waits_for_cast_and_claims_only_when_all_ore_fits() {
    let env = WowLuaEnv::new().expect("Forever Lua environment");
    env.exec(
        r#"
        local admin, vein, ore = A_Admin, "GameObject-0-1-0-0-1731-A01", 2770
        admin.SetManualClock(0)
        admin.ClearBags()
        assert(admin.HarvestNode(vein, 2575, 1, ore, 2))
        assert(not admin.HarvestNode(vein, 2575, 1, ore, 2))
        assert(UnitCastingInfo("player") and GetNumLootItems() == 0)
        SpellStopCasting()
        admin.AdvanceTime(2)
        assert(GetNumLootItems() == 0 and not GetLootSourceInfo(1))
        assert(C_Item.GetItemCount(ore) == 0)

        assert(admin.HarvestNode(vein, 2575, 1, ore, 2))
        admin.AdvanceTime(1)
        assert(not UnitCastingInfo("player") and GetNumLootItems() == 1)
        local source, qty = GetLootSourceInfo(1)
        assert(source == vein and qty == 2)
        for bag = 0, 4 do
            for slot = 1, C_Container.GetContainerNumSlots(bag) do
                admin.AddBagItem(bag, slot, 6948, 1)
            end
        end
        LootSlot(1)
        assert(select(3, GetLootSlotInfo(1)) == 2 and GetLootSourceInfo(1) == vein)
        assert(C_Item.GetItemCount(ore) == 0)
        admin.RemoveBagItem(0, 1)
        LootSlot(1)
        LootSlot(1)
        assert(GetNumLootItems() == 0 and not GetLootSourceInfo(1))
        assert(C_Item.GetItemCount(ore) == 2)
    "#,
    )
    .expect("interruption, full bags, successful retry and duplicate pickup");
}

#[test]
fn taking_one_loot_slot_preserves_the_other_slot_numbers() {
    let env = WowLuaEnv::new().expect("Forever Lua environment");
    env.exec(
        r#"
        A_Admin.ClearBags()
        A_Admin.ClearLoot()
        A_Admin.AddLootItem(2770, 2)
        A_Admin.AddLootItem(2835, 1)
        LootSlot(1)
        LootSlot(1)
        assert(C_Item.GetItemCount(2770) == 2 and C_Item.GetItemCount(2835) == 0)
        assert(GetLootSlotType(1) == 0 and not GetLootSlotLink(1) and not LootSlotHasItem(1))
        assert(GetLootSlotLink(2) and GetLootSlotType(2) == 1)
        LootSlot(2)
        assert(C_Item.GetItemCount(2835) == 1 and GetNumLootItems() == 0)
    "#,
    )
    .expect("stable loot slot identities during ordinary Forever pickup");
}
