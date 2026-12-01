use crate::lua_api::WowLuaEnv;

#[test]
fn commodity_confirmation_consumes_cheapest_eligible_units_and_delivers_one_receipt() {
    let env = WowLuaEnv::new().expect("Forever Lua environment");
    env.exec(r#"
        A_Admin.SetManualClock(0)
        A_Admin.ClearInbox()
        A_Admin.ClearBags()
        A_Admin.SetMoney(1000)
        A_Admin.SetPlayerName("Buyer")
        A_Admin.SetAuctionMarket(7, [[
            [
                {"auctionId":1,"itemId":2589,"quantity":20,"quality":1,
                 "price":{"kind":"commodity","unitPrice":1},"owner":"Buyer"},
                {"auctionId":2,"itemId":2589,"quantity":20,"quality":1,
                 "price":{"kind":"commodity","unitPrice":2},"accountOwned":true},
                {"auctionId":3,"itemId":2589,"name":"Linen Cloth","itemLink":"item:2589","quantity":2,"quality":1,
                 "price":{"kind":"commodity","unitPrice":10},"owner":"Seller"},
                {"auctionId":4,"itemId":2589,"name":"Linen Cloth","itemLink":"item:2589","quantity":5,"quality":1,
                 "price":{"kind":"commodity","unitPrice":19},"owner":"Other"},
                {"auctionId":5,"itemId":2589,"quantity":10,"quality":1,
                 "price":{"kind":"commodity","unitPrice":3},"saleStatus":1}
            ]
        ]])
        A_Admin.OpenAuctionHouse(8670, 7)
        local api, events = C_AuctionHouse, {}
        local frame = CreateFrame("Frame")
        for _, name in ipairs({"COMMODITY_PRICE_UPDATED", "COMMODITY_PURCHASE_SUCCEEDED",
            "COMMODITY_PURCHASED", "COMMODITY_PURCHASE_FAILED", "MAIL_INBOX_UPDATE"}) do
            frame:RegisterEvent(name)
        end
        frame:SetScript("OnEvent", function(_, name, ...)
            events[#events + 1] = { name, select('#', ...), ... }
        end)

        assert(select('#', api.StartCommoditiesPurchase(2589, 4)) == 0)
        assert(#events == 0 and api.GetQuoteDurationRemaining() == 0)
        A_Admin.AdvanceTime(0)
        assert(events[1][1] == "COMMODITY_PRICE_UPDATED" and events[1][2] == 2)
        assert(events[1][3] == 15 and events[1][4] == 58)
        assert(api.GetQuoteDurationRemaining() == 15)
        api.ConfirmCommoditiesPurchase(2589, 4)
        api.ConfirmCommoditiesPurchase(2589, 4)
        assert(GetMoney() == 1000 and GetInboxNumItems() == 0)
        A_Admin.AdvanceTime(0)

        assert(events[2][1] == "COMMODITY_PURCHASE_SUCCEEDED" and events[2][2] == 0)
        assert(events[3][1] == "COMMODITY_PURCHASED" and events[3][2] == 2)
        assert(events[3][3] == 2589 and events[3][4] == 4)
        assert(events[4][1] == "MAIL_INBOX_UPDATE")
        assert(events[5][1] == "COMMODITY_PURCHASE_FAILED" and events[5][2] == 0)
        assert(#events == 5 and api.GetQuoteDurationRemaining() == 0)
        assert(GetMoney() == 942 and GetInboxNumItems() == 1 and C_Item.GetItemCount(2589) == 0)
        local kind, name, seller, paid = GetInboxInvoiceInfo(1)
        assert(kind == "buyer" and name == "Linen Cloth" and seller == nil and paid == 58)
        assert(select(11, GetInboxInvoiceInfo(1)) == 4)
        assert(select(4, GetInboxItem(1, 1)) == 4 and GetInboxItemLink(1, 1):find("item:2589", 1, true))
        api.ReplicateItems()
        A_Admin.AdvanceTime(0)
        local lots = {}
        for index = 0, api.GetNumReplicateItems() - 1 do
            local _, _, quantity, _, _, _, _, _, _, _, _, _, _, owner = api.GetReplicateItemInfo(index)
            if owner then lots[owner] = quantity end
        end
        assert(lots.Buyer == 20 and lots.Seller == nil and lots.Other == 3)

        TakeInboxItem(1, 1)
        assert(C_Item.GetItemCount(2589) == 0)
        A_Admin.AdvanceTime(0)
        assert(C_Item.GetItemCount(2589) == 4 and GetMoney() == 942 and not HasInboxItem(1, 1))
    "#).expect("price, debit, market and mailbox settle together");
}

#[test]
fn commodity_quote_failures_preserve_live_book_and_wallet() {
    let env = WowLuaEnv::new().expect("Forever Lua environment");
    env.exec(
        r#"
        A_Admin.SetManualClock(0)
        A_Admin.ClearInbox()
        A_Admin.ClearBags()
        A_Admin.SetMoney(50)
        local function setPrice(price)
            local input = [[
                [{"auctionId":1,"itemId":2589,"name":"Linen Cloth","itemLink":"item:2589","quantity":3,"quality":1,
                  "price":{"kind":"commodity","unitPrice":%d}}]
            ]]
            A_Admin.SetAuctionMarket(1, input:format(price))
        end
        setPrice(20)
        A_Admin.OpenAuctionHouse(8670, 1)
        local api, trace = C_AuctionHouse, {}
        local frame = CreateFrame("Frame")
        for _, name in ipairs({"COMMODITY_PRICE_UNAVAILABLE", "COMMODITY_PURCHASE_FAILED"}) do
            frame:RegisterEvent(name)
        end
        frame:SetScript("OnEvent", function(_, event) trace[#trace + 1] = event end)
        assert(not pcall(api.StartCommoditiesPurchase, 2589, 1.5))
        api.StartCommoditiesPurchase(2589, 4)
        A_Admin.AdvanceTime(0)
        assert(trace[1] == "COMMODITY_PRICE_UNAVAILABLE" and api.GetQuoteDurationRemaining() == 0)
        api.StartCommoditiesPurchase(2589, 3)
        A_Admin.AdvanceTime(0)
        api.ConfirmCommoditiesPurchase(2589, 3)
        A_Admin.AdvanceTime(0)
        assert(trace[2] == "COMMODITY_PURCHASE_FAILED")
        A_Admin.SetMoney(100)

        api.StartCommoditiesPurchase(2589, 3)
        A_Admin.AdvanceTime(0)
        A_Admin.AdvanceTime(15)
        assert(api.GetQuoteDurationRemaining() == 0)
        api.ConfirmCommoditiesPurchase(2589, 3)
        A_Admin.AdvanceTime(0)
        assert(trace[3] == "COMMODITY_PURCHASE_FAILED")

        api.StartCommoditiesPurchase(2589, 3)
        A_Admin.AdvanceTime(0)
        setPrice(21)
        api.ConfirmCommoditiesPurchase(2589, 3)
        A_Admin.AdvanceTime(0)
        assert(trace[4] == "COMMODITY_PURCHASE_FAILED")

        api.StartCommoditiesPurchase(2589, 3)
        A_Admin.AdvanceTime(0)
        api.ConfirmCommoditiesPurchase(2589, 3)
        api.CloseAuctionHouse()
        api.ConfirmCommoditiesPurchase(2589, 3)
        A_Admin.AdvanceTime(0)
        assert(#trace == 4 and GetMoney() == 100 and GetInboxNumItems() == 0)
        assert(C_Item.GetItemCount(2589) == 0)
        A_Admin.OpenAuctionHouse(8670, 1)
        api.ReplicateItems()
        A_Admin.AdvanceTime(0)
        assert(api.GetNumReplicateItems() == 1)
        assert(select(3, api.GetReplicateItemInfo(0)) == 3)
    "#,
    )
    .expect("failure paths conserve stock and copper");
}

#[test]
fn item_buyout_completes_after_place_bid_hook_and_preserves_variant() {
    let env = WowLuaEnv::new().expect("Forever Lua environment");
    env.exec(r#"
        A_Admin.SetManualClock(0)
        A_Admin.ClearInbox()
        A_Admin.ClearBags()
        A_Admin.SetMoney(89)
        local link = "|cffffffff|Hitem:954:0:0:0:0:0:-19|h[Scroll of Strength]|h|r"
        local lots = [[
            [
                {"auctionId":80,"itemId":954,"name":"Scroll of Strength","itemLevel":5,"itemSuffix":-19,"itemLink":%s,
                 "quantity":3,"quality":1,"price":{"kind":"item","minBid":30,"buyout":90},"owner":"Seller"},
                {"auctionId":81,"itemId":954,"quantity":1,"quality":1,"accountOwned":true,
                 "price":{"kind":"item","minBid":10,"buyout":20}}
            ]
        ]]
        A_Admin.SetAuctionMarket(1, lots:format(("%q"):format(link)))
        A_Admin.OpenAuctionHouse(8670, 1)
        local api, errors, requests, completions = C_AuctionHouse, {}, 0, 0
        hooksecurefunc(api, "PlaceBid", function(id, price)
            if id == 80 and price == 90 then requests = requests + 1 end
        end)
        local frame = CreateFrame("Frame")
        frame:RegisterEvent("AUCTION_HOUSE_SHOW_ERROR")
        frame:RegisterEvent("AUCTION_HOUSE_PURCHASE_COMPLETED")
        frame:SetScript("OnEvent", function(_, event, ...)
            if event == "AUCTION_HOUSE_SHOW_ERROR" then
                errors[#errors + 1] = (...)
            else
                assert(select('#', ...) == 1 and (...) == 80 and requests > 0)
                completions = completions + 1
            end
        end)
        assert(not pcall(api.PlaceBid, 80, 90.5))
        api.PlaceBid(80, 90)
        api.PlaceBid(81, 20)
        A_Admin.AdvanceTime(0)
        assert(errors[1] == Enum.AuctionHouseError.NotEnoughMoney and errors[2] == Enum.AuctionHouseError.BidOwn)
        assert(GetMoney() == 89 and GetInboxNumItems() == 0)
        A_Admin.SetMoney(100)
        assert(select('#', api.PlaceBid(80, 90)) == 0)
        assert(completions == 0 and GetMoney() == 100 and GetInboxNumItems() == 0 and requests == 2)
        A_Admin.AdvanceTime(0)
        assert(completions == 1 and GetMoney() == 10 and GetInboxNumItems() == 1)
        assert(GetInboxItemLink(1, 1) == link and select(4, GetInboxInvoiceInfo(1)) == 90)
        assert(select(4, GetInboxItem(1, 1)) == 3 and C_Item.GetItemCount(954) == 0)
        api.PlaceBid(80, 90)
        A_Admin.AdvanceTime(0)
        assert(completions == 1 and #errors == 3 and errors[3] == Enum.AuctionHouseError.ItemNotAvailable)
        assert(GetMoney() == 10 and GetInboxNumItems() == 1)
    "#).expect("buyout follows hook and keeps exact paid amount and item link");
}
