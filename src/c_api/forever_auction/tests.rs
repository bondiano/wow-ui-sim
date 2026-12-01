use crate::lua_api::WowLuaEnv;

#[test]
fn snapshot_publishes_all_rows_after_the_request_hook() {
    let env = WowLuaEnv::new().expect("Forever Lua environment");
    env.exec(r#"
        A_Admin.SetManualClock(0)
        A_Admin.SetAuctionMarket(1, [[
          [
            {"auctionId":11,"itemId":2589,"name":"Linen Cloth","quantity":4,"quality":1,
             "price":{"kind":"commodity","unitPrice":25},"owner":"Vendor","hasAllInfo":true},
            {"auctionId":12,"itemId":954,"itemLevel":5,"itemSuffix":-2,"quantity":3,"quality":2,
             "price":{"kind":"item","minBid":30,"buyout":90},"saleStatus":1,
             "itemLink":"item:954:0:0:0:0:0:-2","timeLeft":3}
          ]
        ]])
        local events, requested = 0, false
        local frame = CreateFrame("Frame")
        frame:RegisterEvent("REPLICATE_ITEM_LIST_UPDATE")
        frame:SetScript("OnEvent", function(_, _, ...)
            assert(select('#', ...) == 0)
            assert(requested and C_AuctionHouse.GetNumReplicateItems() == 2)
            events = events + 1
        end)
        assert(Enum.PlayerInteractionType.Auctioneer == 21)
        A_Admin.OpenAuctionHouse(8670, 1)
        assert(UnitExists("npc") and UnitGUID("npc"):match("%-8670%-"))
        assert(C_PlayerInteractionManager.IsInteractingWithNpcOfType(Enum.PlayerInteractionType.Auctioneer))
        assert(C_AuctionHouse.GetNumReplicateItems() == 0)
        assert(C_AuctionHouse.GetItemKeyInfo({itemID=2589}).isCommodity)
        assert(not C_AuctionHouse.GetItemKeyInfo({itemID=954, itemLevel=5, itemSuffix=-2}).isCommodity)
        hooksecurefunc(C_AuctionHouse, "ReplicateItems", function() requested = true end)
        assert(select('#', C_AuctionHouse.ReplicateItems()) == 0)
        assert(requested and events == 0 and C_AuctionHouse.GetNumReplicateItems() == 0)
        A_Admin.AdvanceTime(0)
        assert(events == 1)
        local function pack(...) return { n = select('#', ...), ... } end
        local cloth = pack(C_AuctionHouse.GetReplicateItemInfo(0))
        assert(cloth.n == 18 and cloth[1] == "Linen Cloth" and cloth[2] == nil and cloth[3] == 4)
        assert(cloth[10] == 100 and cloth[14] == "Vendor" and cloth[16] == 0 and cloth[17] == 2589 and cloth[18])
        local lot = pack(C_AuctionHouse.GetReplicateItemInfo(1))
        assert(lot.n == 18 and lot[8] == 30 and lot[10] == 90 and lot[16] == 1 and lot[17] == 954)
        assert(C_AuctionHouse.GetReplicateItemLink(1) == "item:954:0:0:0:0:0:-2")
        assert(C_AuctionHouse.GetReplicateItemTimeLeft(1) == 3)
        assert(select('#', C_AuctionHouse.GetReplicateItemInfo(2)) == 0)
    "#).expect("auction snapshot observed through public APIs");
}

#[test]
fn snapshot_does_not_cross_auctioneer_sessions() {
    let env = WowLuaEnv::new().expect("Forever Lua environment");
    env.exec(r#"
        A_Admin.SetManualClock(0)
        local frame = CreateFrame("Frame")
        local trace = {}
        frame:RegisterEvent("AUCTION_HOUSE_SHOW")
        frame:RegisterEvent("AUCTION_HOUSE_CLOSED")
        frame:RegisterEvent("REPLICATE_ITEM_LIST_UPDATE")
        frame:SetScript("OnEvent", function(_, event)
            trace[#trace + 1] = event
        end)
        A_Admin.SetAuctionMarket(1, '[]')
        A_Admin.SetAuctionMarket(2, '[]')
        local invalid = '[{"auctionId":1,"itemId":2589,"quantity":5,"quality":1,' ..
                        '"price":{"kind":"commodity","unitPrice":9007199254740991}}]'
        assert(not pcall(A_Admin.SetAuctionMarket, 1, invalid))
        A_Admin.OpenAuctionHouse(8670, 1)
        C_AuctionHouse.ReplicateItems()
        C_AuctionHouse.CloseAuctionHouse()
        A_Admin.OpenAuctionHouse(8661, 2)
        assert(UnitGUID("npc"):match("%-8661%-"))
        A_Admin.AdvanceTime(0)
        assert(table.concat(trace, ',') == 'AUCTION_HOUSE_SHOW,AUCTION_HOUSE_CLOSED,AUCTION_HOUSE_SHOW')
        C_AuctionHouse.ReplicateItems()
        A_Admin.AdvanceTime(0)
        assert(trace[4] == 'REPLICATE_ITEM_LIST_UPDATE' and C_AuctionHouse.GetNumReplicateItems() == 0)
        C_PlayerInteractionManager.ClearInteraction(Enum.PlayerInteractionType.Auctioneer)
        C_AuctionHouse.CloseAuctionHouse()
        assert(#trace == 5 and trace[5] == 'AUCTION_HOUSE_CLOSED' and not UnitExists("npc"))
    "#).expect("stale snapshot canceled and empty snapshot completed");
}

#[test]
fn browse_projects_live_lots_by_complete_key_and_ignores_stale_replies() {
    let env = WowLuaEnv::new().expect("Forever Lua environment");
    env.exec(r#"
        A_Admin.SetManualClock(0)
        A_Admin.SetPlayerName("FixturePlayer")
        A_Admin.SetAuctionMarket(1, [[
          [
            {"auctionId":1,"itemId":2589,"name":"Linen Cloth","quantity":4,"quality":1,
             "price":{"kind":"commodity","unitPrice":25}},
            {"auctionId":2,"itemId":2589,"name":"Linen Cloth","quantity":3,"quality":1,
             "price":{"kind":"commodity","unitPrice":30},"owner":"FixturePlayer"},
            {"auctionId":3,"itemId":2589,"name":"Linen Cloth","quantity":99,"quality":1,
             "price":{"kind":"commodity","unitPrice":1},"saleStatus":1},
            {"auctionId":4,"itemId":954,"name":"Scroll of Strength","itemSuffix":-2,"quantity":1,"quality":2,
             "price":{"kind":"item","minBid":20}},
            {"auctionId":5,"itemId":954,"name":"Scroll of Strength","itemSuffix":-3,"quantity":1,"quality":2,
             "price":{"kind":"item","minBid":30,"buyout":90}}
          ]
        ]])
        A_Admin.SetAuctionMarket(2, '[]')
        A_Admin.OpenAuctionHouse(8670, 1)
        local api = C_AuctionHouse
        local delivered = 0
        local listener = CreateFrame("Frame")
        listener:RegisterEvent("AUCTION_HOUSE_BROWSE_RESULTS_UPDATED")
        listener:SetScript("OnEvent", function(_, _, ...) assert(select('#', ...) == 0) delivered = delivered + 1 end)
        A_Admin.SetAuctionThrottleReady(false)
        api.SendBrowseQuery({ searchString = "linen" })
        A_Admin.AdvanceTime(0)
        assert(delivered == 0 and #api.GetBrowseResults() == 0)
        A_Admin.SetAuctionThrottleReady(true)
        A_Admin.AdvanceTime(0)
        local rows = api.GetBrowseResults()
        assert(delivered == 1 and #rows == 1 and rows[1].itemKey.itemID == 2589)
        assert(rows[1].minPrice == 25 and rows[1].totalQuantity == 7 and rows[1].containsOwnerItem)
        api.SendBrowseQuery({ searchString = "SCROLL OF STRENGTH", filters = {5, 8}, sorts = {{sortOrder=0, reverseSort=false}} })
        assert(#api.GetBrowseResults() == 1)
        A_Admin.AdvanceTime(0)
        rows = api.GetBrowseResults()
        assert(delivered == 2 and #rows == 2 and rows[1].minPrice == 20)
        assert(rows[1].itemKey.itemSuffix == -2 and rows[2].itemKey.itemSuffix == -3)
        api.SetFavoriteItem(rows[2].itemKey, true)
        api.SearchForFavorites({})
        A_Admin.AdvanceTime(0)
        rows = api.GetBrowseResults()
        assert(delivered == 3 and #rows == 1 and rows[1].itemKey.itemSuffix == -3)
        api.SendBrowseQuery({ searchString = "cloth" })
        api.CloseAuctionHouse()
        A_Admin.OpenAuctionHouse(8661, 2)
        A_Admin.AdvanceTime(0)
        assert(delivered == 3 and #api.GetBrowseResults() == 0)
    "#).expect("browse reads only current active-market offers");
}

#[test]
fn search_pages_publish_after_hooks_with_exact_lot_keys() {
    let env = WowLuaEnv::new().expect("Forever Lua environment");
    env.exec(r#"
        A_Admin.SetManualClock(0)
        A_Admin.SetAuctionMarket(1, [[
          [
            {"auctionId":11,"itemId":2589,"quantity":4,"quality":1,
             "price":{"kind":"commodity","unitPrice":25},"owner":"Vendor"},
            {"auctionId":12,"itemId":2589,"quantity":3,"quality":1,
             "price":{"kind":"commodity","unitPrice":30}},
            {"auctionId":13,"itemId":954,"itemLevel":5,"itemSuffix":-2,"quantity":3,"quality":2,
             "price":{"kind":"item","minBid":30,"buyout":90},"itemLink":"item:954:0:0:0:0:0:-2"},
            {"auctionId":14,"itemId":954,"itemLevel":5,"itemSuffix":-3,"quantity":4,"quality":2,
             "price":{"kind":"item","minBid":20,"buyout":100},"itemLink":"item:954:0:0:0:0:0:-3"}
          ]
        ]], 1)
        A_Admin.OpenAuctionHouse(8670, 1)
        local api = C_AuctionHouse
        local trace, submitted = {}, nil
        local frame = CreateFrame("Frame")
        for _, name in ipairs({"ITEM_SEARCH_RESULTS_UPDATED", "ITEM_SEARCH_RESULTS_ADDED",
                                "COMMODITY_SEARCH_RESULTS_UPDATED", "COMMODITY_SEARCH_RESULTS_ADDED"}) do
            frame:RegisterEvent(name)
        end
        frame:SetScript("OnEvent", function(_, event, key)
            trace[#trace + 1] = { event, type(key) == "table" and key.itemID or key }
        end)
        hooksecurefunc(api, "SendSearchQuery", function(key) submitted = key.itemID end)
        local cloth = {itemID=2589}
        A_Admin.SetAuctionThrottleReady(false)
        api.SendSearchQuery(cloth, {}, true)
        A_Admin.AdvanceTime(0)
        assert(submitted == 2589 and #trace == 0)
        A_Admin.SetAuctionThrottleReady(true)
        A_Admin.AdvanceTime(0)
        assert(trace[1][1] == "COMMODITY_SEARCH_RESULTS_UPDATED" and trace[1][2] == 2589)
        local first = api.GetCommoditySearchResultInfo(2589, 1)
        assert(first.unitPrice == 25 and first.quantity == 4 and first.totalNumberOfOwners == 1)
        assert(not api.HasFullCommoditySearchResults(2589) and api.RequestMoreCommoditySearchResults(2589) == false)
        assert(api.GetNumCommoditySearchResults(2589) == 1)
        A_Admin.AdvanceTime(0)
        assert(trace[2][1] == "COMMODITY_SEARCH_RESULTS_ADDED" and api.HasFullCommoditySearchResults(2589))
        assert(api.GetCommoditySearchResultInfo(2589, 2).unitPrice == 30)
        local item = { itemID=954 }
        api.SendSearchQuery(item, {}, true)
        A_Admin.AdvanceTime(0)
        assert(trace[3][1] == "ITEM_SEARCH_RESULTS_UPDATED" and not api.HasFullItemSearchResults(item))
        local lot = api.GetItemSearchResultInfo(item, 1)
        assert(lot.quantity == 3 and lot.buyoutAmount == 90 and lot.itemKey.itemSuffix == -2)
        assert(api.RequestMoreItemSearchResults(item) == false)
        A_Admin.AdvanceTime(0)
        assert(trace[4][1] == "ITEM_SEARCH_RESULTS_ADDED" and api.HasFullItemSearchResults(item))
        assert(api.GetItemSearchResultInfo(item, 2).itemKey.itemSuffix == -3)
        api.SendSearchQuery({itemID=999999}, {}, true)
        A_Admin.AdvanceTime(0)
        assert(trace[5][1] == "ITEM_SEARCH_RESULTS_UPDATED" and trace[5][2] == 999999)
        assert(api.HasFullItemSearchResults({itemID=999999}) and api.GetNumItemSearchResults({itemID=999999}) == 0)
        api.SendSearchQuery(item, {}, true)
        api.CloseAuctionHouse()
        A_Admin.AdvanceTime(0)
        assert(#trace == 5 and api.GetNumItemSearchResults(item) == 0)
    "#).expect("paginated active market search");
}

#[test]
fn seller_confirmation_settles_one_lot_and_delivers_partial_payout() {
    let env = WowLuaEnv::new().expect("Forever Lua environment");
    env.exec(r#"
        A_Admin.SetManualClock(0)
        A_Admin.ClearInbox()
        A_Admin.SetMoney(100)
        A_Admin.SetAuctionMarket(1, '[]')
        A_Admin.SetAuctionMarketPolicy(1, [[
            {"sender":"Stormwind Auction House","durationSeconds":[60,120,240],"confirmationRequired":true,
             "deposits":[{"itemId":2862,"commodity":true,"duration":1,"quantity":2,"copper":20}]}
        ]])
        A_Admin.AddBagItem(0, 1, 2862, 2)
        A_Admin.OpenAuctionHouse(8670, 1)
        local api = C_AuctionHouse
        local item = {bagID=0, slotIndex=1}
        local created, expired, seenPost = {}, nil, false
        local events = CreateFrame("Frame")
        events:RegisterEvent("AUCTION_HOUSE_AUCTION_CREATED")
        events:RegisterEvent("AUCTION_HOUSE_AUCTIONS_EXPIRED")
        events:SetScript("OnEvent", function(_, event, id)
            if event == "AUCTION_HOUSE_AUCTION_CREATED" then
                assert(seenPost and C_Container.GetContainerItemID(0, 1) == nil)
                created[#created + 1] = id
            else expired = id end
        end)
        hooksecurefunc(api, "PostCommodity", function()
            assert(C_Container.GetContainerItemID(0, 1) == 2862 and GetMoney() == 100)
            seenPost = true
        end)
        assert(api.CalculateCommodityDeposit(2862, 1, 2) == 20)
        assert(api.PostCommodity(item, 1, 2, 500) == true)
        A_Admin.AdvanceTime(0)
        assert(#created == 0 and GetMoney() == 100 and api.GetNumOwnedAuctions() == 0)
        assert(select('#', api.ConfirmPostCommodity(item, 1, 2, 500)) == 0)
        api.ConfirmPostCommodity(item, 1, 2, 500)
        A_Admin.AdvanceTime(0)
        assert(#created == 1 and GetMoney() == 80 and api.GetNumOwnedAuctions() == 1)
        local id = created[1]
        local indexed, bulk = api.GetOwnedAuctionInfo(1), api.GetOwnedAuctions()[1]
        assert(indexed.itemKey.itemID == 2862 and indexed.itemLink:match("item:2862"))
        assert(bulk.auctionID == indexed.auctionID and bulk.itemLink == indexed.itemLink)
        api.SendSearchQuery({itemID=2862}, {}, true)
        A_Admin.AdvanceTime(0)
        assert(api.GetCommoditySearchResultInfo(2862, 1).quantity == 2)
        local sale = '{"executionId":17,"quantity":1,"gross":500,"cut":25,"depositReturned":10,"deliverySeconds":3}'
        A_Admin.CompleteAuctionSale(1, id, sale)
        A_Admin.CompleteAuctionSale(1, id, sale)
        assert(GetInboxNumItems() == 1 and GetInboxInvoiceInfo(1) == "seller_temp_invoice")
        assert(GetMoney() == 80 and api.GetOwnedAuctionInfo(1).quantity == 1)
        assert(api.GetCommoditySearchResultInfo(2862, 1).quantity == 1)
        A_Admin.AdvanceTime(2)
        assert(GetInboxInvoiceInfo(1) == "seller_temp_invoice")
        A_Admin.AdvanceTime(1)
        local kind, _, _, gross, _, deposit, cut, _, _, _, count = GetInboxInvoiceInfo(1)
        assert(kind == "seller" and gross == 500 and deposit == 10 and cut == 25 and count == 1)
        assert(select(5, GetInboxHeaderInfo(1)) == 485)
        TakeInboxMoney(1)
        A_Admin.AdvanceTime(0)
        assert(GetMoney() == 565)
        TakeInboxMoney(1)
        A_Admin.AdvanceTime(0)
        assert(GetMoney() == 565)
        A_Admin.AdvanceTime(57)
        assert(expired == id and api.GetNumOwnedAuctions() == 0)
        assert(api.GetNumCommoditySearchResults(2862) == 0)
        assert(GetInboxNumItems() == 2 and select(2, GetInboxItem(2, 1)) == 2862)
        TakeInboxItem(2, 1)
        A_Admin.AdvanceTime(0)
        assert(C_Item.GetItemCount(2862) == 1 and GetMoney() == 565)
    "#).expect("seller payout and expiry are applied exactly once");
}

#[test]
fn reload_preserves_committed_auction_and_pending_mail_settlement() {
    let mut env = WowLuaEnv::new().expect("Forever Lua environment");
    env.exec(r#"
        A_Admin.SetManualClock(0)
        A_Admin.ClearInbox()
        A_Admin.SetMoney(100)
        A_Admin.SetAuctionMarket(1, '[]')
        A_Admin.SetAuctionMarketPolicy(1, [[
            {"sender":"Stormwind Auction House","durationSeconds":[60,120,240],"confirmationRequired":false,
             "deposits":[{"itemId":2862,"commodity":true,"duration":1,"quantity":2,"copper":20}]}
        ]])
        A_Admin.AddBagItem(0, 1, 2862, 2)
        A_Admin.OpenAuctionHouse(8670, 1)
        C_AuctionHouse.PostCommodity({bagID=0, slotIndex=1}, 1, 2, 500)
        A_Admin.AdvanceTime(0)
        local id = C_AuctionHouse.GetOwnedAuctionInfo(1).auctionID
        A_Admin.CompleteAuctionSale(1, id, '{"executionId":17,"quantity":1,"gross":500,"cut":25,"depositReturned":10,"deliverySeconds":3}')
        assert(GetInboxInvoiceInfo(1) == "seller_temp_invoice")
        A_Admin.AddMail("Vendor", "Refund", "", 15)
        TakeInboxMoney(2)
        assert(C_Mail.IsCommandPending() and GetMoney() == 80)
        ReloadUI()
    "#).unwrap();
    assert!(env.service_reload(&mut None).expect("rebuild Forever UI"));
    env.exec(
        r#"
        assert(not UnitExists("npc") and C_AuctionHouse.GetNumOwnedAuctions() == 0)
        A_Admin.AdvanceTime(0)
        assert(GetMoney() == 95 and not C_Mail.IsCommandPending())
        TakeInboxMoney(2)
        A_Admin.AdvanceTime(3)
        assert(GetMoney() == 95 and GetInboxInvoiceInfo(1) == "seller")
        assert(select(5, GetInboxHeaderInfo(1)) == 485)
        A_Admin.AdvanceTime(57)
        assert(GetInboxNumItems() == 3 and select(2, GetInboxItem(3, 1)) == 2862)
        A_Admin.OpenAuctionHouse(8670, 1)
        assert(C_AuctionHouse.GetNumOwnedAuctions() == 0)
    "#,
    )
    .expect("pending mailbox transfer, seller payout and return survive UI reconstruction");
}
