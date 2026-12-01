# Auction house

## WoW Forever market observations

`A_Admin.SetAuctionMarket(marketID, offersJSON)` replaces the supplied offers for a market. The scenario assigns positive integer market IDs and maps each auctioneer to its market with `A_Admin.OpenAuctionHouse(creatureID, marketID)`. Set an empty array for a market with no offers.

```lua
A_Admin.SetManualClock(0)
A_Admin.SetAuctionMarket(1, [[
  [
    {"auctionId":11,"itemId":2589,"name":"Linen Cloth","quantity":4,"quality":1,
     "price":{"kind":"commodity","unitPrice":25},"owner":"Vendor","hasAllInfo":true},
    {"auctionId":12,"itemId":954,"itemLevel":5,"itemSuffix":-2,"quantity":3,"quality":2,
     "price":{"kind":"item","minBid":30,"buyout":90},"itemLink":"item:954:0:0:0:0:0:-2"}
  ]
]])
A_Admin.OpenAuctionHouse(8670, 1)
C_AuctionHouse.ReplicateItems()
A_Admin.AdvanceTime(0)
```

IDs are unique within each market. Each item ID uses one pricing kind within that market. Prices are integer copper amounts. For an item with bids only, omit `buyout`. Optional offer fields include `itemLevel`, `itemSuffix`, `battlePetSpeciesId`, `itemLink`, `name`, `texture`, `usable`, `levelType`, `bidAmount`, `minIncrement`, `highBidder`, `bidderFullName`, `owner`, `ownerFullName`, `saleStatus`, `hasAllInfo`, and `timeLeft`.

`OpenAuctionHouse` activates the Auctioneer interaction and supplies `UnitGUID("npc")`. `C_AuctionHouse.ReplicateItems` publishes the snapshot before `REPLICATE_ITEM_LIST_UPDATE` at the next timer boundary. Snapshot readers use zero-based indices. In the snapshot the buyout is the total for the row. Closing the interaction discards the session and its pending request.

The 18-result tuple and the event name are declared in the pinned Forever API documentation. The snapshot timing, auctioneer lifetime, and supplied prices are simulator scenario policy.
