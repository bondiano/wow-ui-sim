-- Scenario prices and requirements are supplied trainer observations. Forever's
-- SkillLineAbility rows 1402 and 1403 link Heroic Strike ranks 284 and 285 to 78 and 284.
local bank = Enum.SpellBookSpellBank.Player
local offers = [=[[
  {"spellID":284,"previousRankSpellID":78,"name":"Heroic Strike","rankText":"Rank 2","icon":132282,"cost":100,"requiredLevel":8},
  {"spellID":285,"previousRankSpellID":284,"name":"Heroic Strike","rankText":"Rank 3","icon":132282,"cost":250,"requiredLevel":16}
]]=]
A_Admin.SetPlayerClass(1)
A_Admin.SetPlayerLevel(20)
-- Battle Stance switches the main bar to its bonus page on the next frame.
A_Admin.SetManualClock(GetTime())
A_Admin.AdvanceTime(0.05)
-- The level kit grants both ranks. Start with a Warrior who still needs training.
A_Admin.UnlearnSpell(285)
A_Admin.UnlearnSpell(284)
A_Admin.SetMoney(90)
assert(C_SpellBook.IsSpellKnown(78) and not C_SpellBook.IsSpellKnown(284))
local nextLine = C_SpellBook.GetSpellBookSkillLineInfo(3)
local firstSlot = assert(C_SpellBook.FindSpellBookSlotForSpell(78))
PickupAction(1)
ClearCursor()

A_Admin.OpenClassTrainer(offers)
assert(ClassTrainerFrame:IsVisible(), "trainer interaction opened its original panel")
local function selectRank(text)
    for _, row in ipairs(ClassTrainerFrame.ScrollBox:GetView().frames) do
        if row:IsVisible() and row.nameSubText and row.nameSubText:GetText() == PARENS_TEMPLATE:format(text) then
            row:Click("LeftButton")
            return
        end
    end
    error("missing visible trainer rank " .. text)
end
BuyTrainerService(2)
BuyTrainerService(1)
assert(GetMoney() == 90 and not C_SpellBook.IsSpellKnown(284) and not C_SpellBook.IsSpellKnown(285),
    "rejected funds and prerequisite checks preserve wallet and spellbook")
A_Admin.SetMoney(400)
BuyTrainerService(2)
assert(GetMoney() == 400 and not C_SpellBook.IsSpellKnown(285), "required previous rank")
ClassTrainerFrame_Update(true)
selectRank("Rank 2")
assert(ClassTrainerTrainButton:IsEnabled())
ClassTrainerTrainButton:Click()
assert(GetMoney() == 300 and C_SpellBook.IsSpellKnown(284) and not C_SpellBook.IsSpellKnown(285))
SetTrainerServiceTypeFilter("used", true)
BuyTrainerService(1)
assert(GetMoney() == 300, "a repeat purchase cannot spend money twice")
HideUIPanel(ClassTrainerFrame)
BuyTrainerService(2)
assert(GetMoney() == 300 and not C_SpellBook.IsSpellKnown(285), "closed trainer has no services")

local trained = assert(C_SpellBook.FindSpellBookSlotForSpell(284))
assert(C_SpellBook.GetSpellBookItemSkillLineIndex(trained, bank) == 2)
assert(C_SpellBook.GetSpellBookSkillLineInfo(3).itemIndexOffset == nextLine.itemIndexOffset + 1)
local info = C_SpellBook.GetSpellBookItemInfo(trained, bank)
assert(info.name == "Heroic Strike" and info.subName == "Rank 2" and info.iconID == 132282)
assert(C_SpellBook.IsSpellBookItemLowRank(firstSlot, bank) and not C_SpellBook.IsSpellBookItemLowRank(trained, bank))
PlayerSpellsUtil.ToggleSpellBookFrame()
local book = PlayerSpellsFrame.SpellBookFrame
assert(book:IsVisible())
book.CategoryTabSystem:GetTabButton(book.categoryMixins[2]:GetTabID()):Click()
local found
for _, item in book.PagedSpellsFrame:EnumerateFrames() do
    if item:IsShown() and item.spellBookItemInfo and item.spellBookItemInfo.spellID == 284 then found = item end
end
assert(found and found.Button:IsShown(), "new rank is visible in the original class spellbook")

local status = ActionButtonUtil.ActionBarActionStatus
local function barStatus(id) return ActionButtonUtil.GetActionBarStatusForSpell(id, true, true) end
assert(not C_ActionBar.IsHighestSpellRank(78) and C_ActionBar.IsHighestSpellRank(284))
assert(barStatus(78) == status.NotMissing and barStatus(284) == status.MissingFromAllBars,
    "only the highest unplaced rank highlights")
C_SpellBook.PickupSpellBookItem(trained, bank)
local slot = assert(ActionButton5.action)
assert(ActionButtonUtil.GetPageForSlot(slot) == C_ActionBar.GetBonusBarIndex(), "active Battle Stance page")
PlaceAction(slot)
assert(select(2, GetActionInfo(slot)) == 284 and C_ActionBar.FindSpellActionButtons(284, Enum.ActionBarSet.Mkb)[1] == slot)
assert(barStatus(78) == status.NotMissing and barStatus(284) == status.NotMissing,
    "placing the trained rank removes its missing-action highlight")
assert(ActionButton5.icon:IsVisible() and ActionButton5.icon:GetTexture() == 132282,
    "the placed rank supplies the original action button texture")
HideUIPanel(PlayerSpellsFrame)
A_Admin.OpenClassTrainer(offers)
selectRank("Rank 3")
ClassTrainerTrainButton:Click()
assert(GetMoney() == 50 and C_SpellBook.IsSpellKnown(285))
assert(not C_ActionBar.IsHighestSpellRank(284) and C_ActionBar.IsHighestSpellRank(285))
assert(C_SpellBook.IsSpellBookItemLowRank(trained, bank))
HideUIPanel(ClassTrainerFrame)
A_Admin.SetPlayerClass(8)
assert(not C_SpellBook.FindSpellBookSlotForSpell(284) and not C_SpellBook.IsSpellKnown(285))
A_Admin.SetPlayerClass(1)
assert(C_SpellBook.IsSpellKnown(285) and C_ActionBar.IsHighestSpellRank(285))
print("FOREVER_TRAINER_RANKS_PASSED")
