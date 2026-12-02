-- Host supplies the ready week-four quest and prior account progress.
assert(C_AddOns.LoadAddOn("Blizzard_LegacySystem"))
local quest, challenge = 96915, 64031
local faction = Constants.LegacyConsts.LEGACY_REWARD_TRACK_FACTION_ID
for earned = 63969, 63982 do
    A_Admin.SetAchievementEarned(earned, true)
end
A_Admin.SetMajorFactionRenown(faction, 14, 90)
A_Admin.SetQuestCompletionToast(quest + 1, true)
assert(C_QuestInfoSystem.GetQuestShouldToastCompletion(quest + 1)
    and not C_QuestInfoSystem.GetQuestShouldToastCompletion(quest), "per-quest completion alerts")
A_Admin.SetQuestLogEntry(quest, "Field of Honor", true)
A_Admin.SetQuestRewardChoices(quest, {
    {name = "Field reward", texture = "Interface\\Icons\\INV_Sword_04", count = 1, quality = 1, isUsable = true, itemID = 7073},
})
local function traitPoints()
    local tree = 1187
    return C_Traits.GetTreeCurrencyInfo(C_Traits.GetConfigIDByTreeID(tree), tree, false)[1].quantity
end
local function rewardCard(points, unlocked)
    LegacySystemFrame:SelectPage(1)
    ShowUIPanel(LegacySystemFrame)
    local page = LegacySystemFrame.RewardTrackPage
    assert(page:IsVisible() and page.Points:GetText() == tostring(points), "visible track points")
    local cards = page.LegacyRewardProgressFrame:GetElements()
    assert(cards[1].Level:GetText() == "15" and cards[1].EarnedCheckmark:IsShown() == unlocked,
        "first reward unlock at 15")
    assert(not cards[2].EarnedCheckmark:IsShown(), "next reward stays locked")
    HideUIPanel(LegacySystemFrame)
end
local before = traitPoints()
assert(before == 14, "prior fourteen Legacy points")
rewardCard(14, false)
assert(not select(4, GetAchievementInfo(challenge)), "week four starts incomplete")
GetQuestReward()
assert(not select(4, GetAchievementInfo(challenge)), "claim without a reward dialog")
A_Admin.OpenQuestNpc(quest, "Field of Honor", true)
C_GossipInfo.SelectActiveQuest(quest)
assert(IsQuestCompletable() and GetNumQuestChoices() == 1, "selected reward panel and choice")
assert(GetQuestItemInfo("choice", 1) == "Field reward", "selected reward row")
GetQuestReward(2)
assert(not C_QuestLog.IsQuestFlaggedCompleted(quest) and not select(4, GetAchievementInfo(challenge)),
    "invalid reward choice preserves quest and challenge")
GetQuestReward(1)
assert(C_QuestLog.IsQuestFlaggedCompleted(quest), "actual quest turn-in")
assert(select(4, GetAchievementInfo(challenge)), "week four completion")
assert(traitPoints() == before + 1, "one spendable point")
rewardCard(15, true)
LegacySystemFrame:ShowChallenges()
local page = LegacySystemFrame.ChallengesPage
local title = "Field of Honor: Week 4"
page.CategoryList.SearchBox:SetText(title)
assert(page.CategoryList:OpenToCategory(15620, true), "week four category")
local found = false
for _, card in ipairs(page.DetailPane.ScrollBox:GetFrames()) do
    if card:IsVisible() and card.Label:GetText() == title then
        assert(card.saturatedStyle and card.Shield.Points:GetText() == "1", "completed challenge card")
        found = true
    end
end
assert(found, "visible week-four challenge")
HideUIPanel(LegacySystemFrame)
GetQuestReward()
assert(traitPoints() == before + 1 and C_MajorFactions.GetCurrentRenownLevel(faction) == 15,
    "repeated claim grants nothing")
print("FOREVER_LEGACY_CHALLENGE_PASSED")
