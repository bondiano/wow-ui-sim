local alt = phase == "alt"
local name = alt and "Forger" or "Tanner"
assert(UnitName("player") == name and select(2, UnitClass("player")) == "WARRIOR", "named Warrior login")
local offer = [=[[
    {"spellID":284,"previousRankSpellID":78,"name":"Heroic Strike","rankText":"Rank 2","icon":132282,"cost":100,"requiredLevel":8}
]]=]
-- Keep the level kit at rank 1 so only a saved purchase can supply rank 2.
A_Admin.SetPlayerLevel(1)
local bank = Enum.SpellBookSpellBank.Player
local function firstRankSlot()
    return assert(C_SpellBook.FindSpellBookSlotForSpell(78), "starter Heroic Strike")
end
local function assertTrained()
    assert(C_SpellBook.IsSpellKnown(284), "purchased rank is known")
    local slot = assert(C_SpellBook.FindSpellBookSlotForSpell(284), "purchased rank in spellbook")
    local spell = C_SpellBook.GetSpellBookItemInfo(slot, bank)
    assert(spell.spellID == 284 and spell.subName == "Rank 2" and spell.iconID == 132282, "rank metadata")
    assert(C_SpellBook.IsSpellBookItemLowRank(firstRankSlot(), bank) and not C_SpellBook.IsSpellBookItemLowRank(slot, bank))
    assert(not C_ActionBar.IsHighestSpellRank(78) and C_ActionBar.IsHighestSpellRank(284), "highest Heroic Strike rank")
end
local paidBalance = 12763
if phase == "relogin" then
    assertTrained()
    assert(GetMoney() == paidBalance, "wallet survived the process restart")
    A_Admin.OpenClassTrainer(offer)
    SetTrainerServiceTypeFilter("used", true)
    assert(GetNumTrainerServices() == 1 and select(2, GetTrainerServiceInfo(1)) == "used", "trained service on return")
    local count = C_SpellBook.GetSpellBookSkillLineInfo(2).numSpellBookItems
    BuyTrainerService(1)
    assert(C_SpellBook.GetSpellBookSkillLineInfo(2).numSpellBookItems == count, "no duplicate book entry")
    assert(GetMoney() == paidBalance, "repeated purchase must not debit the character")
    assertTrained()
else
    assert(not C_SpellBook.IsSpellKnown(284) and not C_SpellBook.FindSpellBookSlotForSpell(284), "fresh warrior spellbook")
    assert(C_ActionBar.IsHighestSpellRank(78) and not C_SpellBook.IsSpellBookItemLowRank(firstRankSlot(), bank))
    if alt then
        assert(GetMoney() ~= paidBalance, "second Warrior has a separate wallet")
    else
        assert(phase == "buy")
        A_Admin.SetPlayerLevel(8)
        A_Admin.UnlearnSpell(284)
        A_Admin.SetMoney(paidBalance + 100)
        A_Admin.OpenClassTrainer(offer)
        assert(ClassTrainerFrame:IsVisible(), "original trainer panel is visible")
        local selected = false
        for _, row in ipairs(ClassTrainerFrame.ScrollBox:GetView().frames) do
            if row:IsVisible() and row.nameSubText and row.nameSubText:GetText() == PARENS_TEMPLATE:format("Rank 2") then
                row:Click("LeftButton")
                selected = true
                break
            end
        end
        assert(selected and ClassTrainerTrainButton:IsEnabled(), "purchasable Rank 2 row")
        assert(GetTrainerServiceCost(1) == 100, "quoted service price")
        ClassTrainerTrainButton:Click()
        assert(GetMoney() == paidBalance, "original trainer charged the displayed service")
        assertTrained()
    end
end
print("FOREVER_TRAINER_" .. string.upper(phase))
