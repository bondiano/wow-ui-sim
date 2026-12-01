# Forever auction purchases

A configured auction market authorizes purchases only during its active auctioneer session. Commodity and item purchases debit the wallet, consume the eligible offer quantities, and create buyer mail. Claiming the mail transfers the items to carried bags.

## Commodity quote

`StartCommoditiesPurchase(itemID, quantity)` takes positive integer arguments. At the next response tick it quotes the requested quantity from active offers in ascending unit price and auction ID order. It excludes the player's and account's offers. A full quote carries `COMMODITY_PRICE_UPDATED(unitPrice, totalPrice)`. The unit price rounds the mean up to a whole copper and the total is exact across the matched lots. A missing full quote produces `COMMODITY_PRICE_UNAVAILABLE`.

The simulator gives the quote a 15-second lifetime on the scenario clock. Confirmation uses it once. A different item or quantity, a changed match or price, expiry, an unavailable quote, and insufficient funds produce `COMMODITY_PURCHASE_FAILED` and preserve money and stock. Cancel and auctioneer close invalidate the session's quote and outstanding commodity requests.

Success publishes `COMMODITY_PURCHASE_SUCCEEDED` followed by `COMMODITY_PURCHASED(itemID, quantity)`. Both follow the request's Lua hooks. The buyer's mail is already committed when the purchase event fires. The inbox update follows that event so the addon's pending purchase count can reconcile with the incoming attachment.

## Item buyout

`PlaceBid(auctionID, bidAmount)` drives modeled buyout at the available item's exact buyout amount. It rechecks the selected lot before settlement. It reports unavailable or changed lots, own lots, and insufficient money through `AUCTION_HOUSE_SHOW_ERROR` and preserves the market on failure. A successful buyout fires `AUCTION_HOUSE_PURCHASE_COMPLETED(auctionID)` after Lua hooks and sends the complete lot with its variant link.

Each buyer receipt carries the paid amount and one attachment for its item variant. Commodity fills for that same variant combine into one receipt. A purchase leaves bag contents untouched until the player collects that attachment. Stock and money always use integer quantities and copper.

The payloads follow the Forever 70707 declarations. Deferred response timing, the quote lease, and exact match revalidation are simulator policy. [Auction API declarations](https://github.com/Gethe/wow-ui-source/blob/aff0d8cd53bf4d9ef1c1dd2786b94461a276fb16/Interface/AddOns/Blizzard_APIDocumentationGenerated/AuctionHouseDocumentation.lua) · [Mail inputs and claims](../admin-api/mail.md)
