# Auction house

## WoW Forever market observations

`A_Admin.SetAuctionMarket(marketID, offersJSON[, pageSize])` replaces the supplied offers for a market and retains player-owned listings. The scenario assigns positive integer market IDs and maps each auctioneer to its market with `A_Admin.OpenAuctionHouse(creatureID, marketID)`. Set an empty array for a market with no supplied offers. The optional page size defaults to 50. Search publishes each page before the corresponding updated or added event.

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

Browse joins active offers by the full item key and reports the total quantity and lowest price for each key. The modeled filters cover item name, exact name, supplied usability, quality, known level and item class, and favorites. A commodity search sends `COMMODITY_SEARCH_RESULTS_RECEIVED` before the first `COMMODITY_SEARCH_RESULTS_UPDATED`. Purchases and sales refresh any open detail pages from the remaining offers.

## Selling and settlement

`A_Admin.SetAuctionMarketPolicy(marketID, policyJSON)` supplies the sender, the short/medium/long duration in seconds, whether the next post requires confirmation, and deposit observations in copper.

```lua
A_Admin.SetAuctionMarketPolicy(1, [[
  {"sender":"Stormwind Auction House","durationSeconds":[7200,28800,86400],
   "confirmationRequired":true,
   "deposits":[{"itemId":2862,"commodity":true,"duration":1,"quantity":1,"copper":20}]}
]])
```

Commodity deposits use the matching quantity. Item deposits use an exact batch quote or the observed single-item deposit per lot. An unavailable quote gives nil. Successful posting transfers inventory and deducts the deposit before `AUCTION_HOUSE_AUCTION_CREATED`, after the initiating Lua call and its hooks have returned. Confirmation is consumed once. Cancellation and expiry mail the remaining stock and retain the outstanding deposit as a cost.

`A_Admin.CompleteAuctionSale(marketID, auctionID, saleJSON)` settles a whole or partial sale. Supply a positive `executionId` unique to the market, `quantity`, `gross`, `cut`, `depositReturned`, `deliverySeconds` and an optional `buyer`. The payout equals gross plus the returned deposit minus the cut. Replay of the same execution leaves balances and mail intact. A delayed payment starts as a temporary seller invoice and becomes claimable at its deadline. These fee and delay values belong to the scenario's observations.

`ReloadUI` closes the active auction interface. Listings, sale execution IDs and pending seller payouts persist within the same simulation session.
