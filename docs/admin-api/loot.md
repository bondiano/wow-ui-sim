# Forever gathering loot

`A_Admin.HarvestNode(sourceGUID, spellID, durationSeconds, itemID, quantity)` starts a player gathering cast for a scenario-supplied game object. The arguments identify the object, the gathering spell, a finite nonnegative cast duration and one known item stack. A player already casting or viewing loot cannot start another harvest. An accepted action returns true.

```lua
A_Admin.SetManualClock(0)
A_Admin.HarvestNode("GameObject-0-1-0-0-1731-A01", 2575, 1, 2770, 2)
A_Admin.AdvanceTime(1)
local source, quantity = GetLootSourceInfo(1)
LootSlot(1)
```

The example supplies one Copper Vein tap yielding two Copper Ore. A cast interrupted before its deadline yields nothing. Completion makes the unclaimed stack and its source visible through the original loot window. Taking it transfers the entire stack into carried bags, publishes the localized self-loot chat message and closes the exhausted window. Repeated claims have no effect. If carried bags cannot receive the stack, it remains available for a later claim.

Cast duration, yield, and source identity come from the scenario. The notification order is simulator policy. The Forever declarations specify the payloads of `LOOT_READY`, `LOOT_OPENED`, `LOOT_SLOT_CLEARED`, `LOOT_CLOSED` and `CHAT_MSG_LOOT`. [Loot events](https://github.com/Gethe/wow-ui-source/blob/aff0d8cd53bf4d9ef1c1dd2786b94461a276fb16/Interface/AddOns/Blizzard_APIDocumentationGenerated/LootDocumentation.lua) · [Chat events](https://github.com/Gethe/wow-ui-source/blob/aff0d8cd53bf4d9ef1c1dd2786b94461a276fb16/Interface/AddOns/Blizzard_APIDocumentationGenerated/ChatInfoDocumentation.lua)
