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
