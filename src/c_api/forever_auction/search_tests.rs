use crate::lua_api::WowLuaEnv;

#[test]
fn commodity_search_ready_precedes_updated_and_visible_book_changes_before_purchase_reply() {
    let env = WowLuaEnv::new().expect("Forever Lua environment");
    env.exec(r#"
        A_Admin.SetManualClock(0)
        A_Admin.SetMoney(100)
        A_Admin.SetAuctionMarket(1, [[
            [
                {"auctionId":1,"itemId":2589,"name":"Linen Cloth","itemLink":"item:2589",
                 "quantity":1,"quality":1,"price":{"kind":"commodity","unitPrice":10}},
                {"auctionId":2,"itemId":2589,"name":"Linen Cloth","itemLink":"item:2589",
                 "quantity":3,"quality":1,"price":{"kind":"commodity","unitPrice":20}},
                {"auctionId":3,"itemId":2589,"name":"Linen Cloth","itemLink":"item:2589",
                 "quantity":2,"quality":1,"price":{"kind":"commodity","unitPrice":25}}
            ]
        ]], 1)
        A_Admin.OpenAuctionHouse(8670, 1)
        local api = C_AuctionHouse
        local key = api.MakeItemKey(2589)
        local trace = {}
        local frame = CreateFrame("Frame")
        for _, name in ipairs({"COMMODITY_SEARCH_RESULTS_RECEIVED", "COMMODITY_SEARCH_RESULTS_UPDATED",
                                "COMMODITY_PURCHASE_SUCCEEDED"}) do
            frame:RegisterEvent(name)
        end
        frame:SetScript("OnEvent", function(_, name, ...)
            local row = api.GetCommoditySearchResultInfo(2589, 1)
            trace[#trace + 1] = {
                name, select('#', ...), (...), row and row.unitPrice, row and row.quantity, api.HasSearchResults(key),
            }
        end)

        assert(not api.HasSearchResults(key))
        api.SendSearchQuery(key, {}, true)
        assert(#trace == 0)
        A_Admin.AdvanceTime(0)
        assert(#trace == 2 and trace[1][1] == "COMMODITY_SEARCH_RESULTS_RECEIVED")
        assert(trace[1][2] == 0 and trace[1][4] == 10 and trace[1][5] == 1 and trace[1][6])
        assert(trace[2][1] == "COMMODITY_SEARCH_RESULTS_UPDATED" and trace[2][3] == 2589)
        api.StartCommoditiesPurchase(2589, 2)
        A_Admin.AdvanceTime(0)
        api.ConfirmCommoditiesPurchase(2589, 2)
        A_Admin.AdvanceTime(0)
        assert(#trace == 4 and trace[3][1] == "COMMODITY_PURCHASE_SUCCEEDED")
        assert(trace[3][4] == 20 and trace[3][5] == 2 and trace[3][6])
        assert(trace[4][1] == "COMMODITY_SEARCH_RESULTS_UPDATED" and trace[4][5] == 2)
        assert(GetMoney() == 70 and api.GetNumCommoditySearchResults(2589) == 1)
        assert(not api.HasFullCommoditySearchResults(2589))
        api.RequestMoreCommoditySearchResults(2589)
        A_Admin.AdvanceTime(0)
        assert(api.HasFullCommoditySearchResults(2589) and api.GetNumCommoditySearchResults(2589) == 2)
        assert(api.GetCommoditySearchResultInfo(2589, 2).unitPrice == 25)
        A_Admin.SetMoney(200)
        api.StartCommoditiesPurchase(2589, 4)
        A_Admin.AdvanceTime(0)
        api.ConfirmCommoditiesPurchase(2589, 4)
        A_Admin.AdvanceTime(0)
        assert(api.HasSearchResults(key) and api.GetNumCommoditySearchResults(2589) == 0)
        assert(trace[5][1] == "COMMODITY_PURCHASE_SUCCEEDED" and not trace[5][4] and trace[5][6])
    "#).expect("ready event, synchronous book projection and preserved page limit");
}

#[test]
fn item_buyout_reapplies_the_original_variant_filter_and_page_limit() {
    let env = WowLuaEnv::new().expect("Forever Lua environment");
    env.exec(r#"
        A_Admin.SetManualClock(0)
        A_Admin.SetMoney(200)
        A_Admin.SetAuctionMarket(1, [[
            [
                {"auctionId":1,"itemId":954,"name":"Scroll of Strength","itemSuffix":-4,
                 "itemLink":"item:954:0:0:0:0:0:-4","quantity":1,"quality":1,
                 "price":{"kind":"item","minBid":1,"buyout":10}},
                {"auctionId":2,"itemId":954,"name":"Scroll of Strength","itemSuffix":-19,
                 "itemLink":"item:954:0:0:0:0:0:-19","quantity":1,"quality":1,
                 "price":{"kind":"item","minBid":1,"buyout":50}},
                {"auctionId":3,"itemId":954,"name":"Scroll of Strength","itemSuffix":-19,
                 "itemLink":"item:954:0:0:0:0:0:-19","quantity":1,"quality":1,
                 "price":{"kind":"item","minBid":1,"buyout":60}}
            ]
        ]], 1)
        A_Admin.OpenAuctionHouse(8670, 1)
        local api = C_AuctionHouse
        local generic, exact = {itemID=954}, {itemID=954, itemSuffix=-19}
        api.SendSearchQuery(generic, {}, true)
        api.SendSearchQuery(exact, {}, true)
        A_Admin.AdvanceTime(0)
        assert(api.GetItemSearchResultInfo(exact, 1).auctionID == 2)
        assert(not api.HasFullItemSearchResults(exact) and not api.HasFullItemSearchResults(generic))
        local refreshed
        local frame = CreateFrame("Frame")
        frame:RegisterEvent("AUCTION_HOUSE_PURCHASE_COMPLETED")
        frame:SetScript("OnEvent", function(_, _, id)
            refreshed = id == 2 and api.GetItemSearchResultInfo(exact, 1).auctionID == 3
                and api.GetItemSearchResultInfo(generic, 1).auctionID == 1
                and api.HasFullItemSearchResults(exact) and not api.HasFullItemSearchResults(generic)
        end)
        api.PlaceBid(2, 50)
        A_Admin.AdvanceTime(0)
        assert(refreshed and GetMoney() == 150)
        assert(api.GetNumItemSearchResults(exact) == 1 and api.GetNumItemSearchResults(generic) == 1)
    "#).expect("filtered and generic item pages project the same remaining market");
}

#[test]
fn commodity_ready_handler_cannot_publish_update_into_replacement_session() {
    let env = WowLuaEnv::new().expect("Forever Lua environment");
    env.exec(
        r#"
        A_Admin.SetManualClock(0)
        local row = '[{"auctionId":1,"itemId":2589,"quantity":1,"quality":1,' ..
                    '"price":{"kind":"commodity","unitPrice":10}}]'
        A_Admin.SetAuctionMarket(1, row)
        A_Admin.SetAuctionMarket(2, row)
        A_Admin.OpenAuctionHouse(8670, 1)
        local api, trace = C_AuctionHouse, {}
        local frame = CreateFrame("Frame")
        frame:RegisterEvent("COMMODITY_SEARCH_RESULTS_RECEIVED")
        frame:RegisterEvent("COMMODITY_SEARCH_RESULTS_UPDATED")
        frame:SetScript("OnEvent", function(_, event)
            trace[#trace + 1] = event
            if #trace == 1 then
                api.CloseAuctionHouse()
                A_Admin.OpenAuctionHouse(8661, 2)
            end
        end)
        api.SendSearchQuery({itemID=2589}, {}, true)
        A_Admin.AdvanceTime(0)
        assert(#trace == 1 and trace[1] == "COMMODITY_SEARCH_RESULTS_RECEIVED")
        assert(api.GetNumCommoditySearchResults(2589) == 0)
        api.SendSearchQuery({itemID=2589}, {}, true)
        A_Admin.AdvanceTime(0)
        assert(#trace == 3 and trace[2] == "COMMODITY_SEARCH_RESULTS_RECEIVED")
        assert(trace[3] == "COMMODITY_SEARCH_RESULTS_UPDATED")
    "#,
    )
    .expect("replace session between commodity ready and updated events");
}
