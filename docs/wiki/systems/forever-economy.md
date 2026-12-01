# Forever crafting, auction and mail

The Forever economy links the pinned recipe catalog, player inventory and wallet, an auctioneer's market, and typed inbox messages. A packaged addon can trace the cost of bought reagents into a finished craft, then recognize the realized proceeds when the player claims the seller invoice.

## Data needed for a replay

| Input | Data used by the simulator | Source |
| --- | --- | --- |
| Recipe | Recipe spell and skill-line IDs, learned state, ranks, reagent item IDs and counts, output item and yield, cast time, focus and tool category, and item stack limits | Pinned 70707 DB2 rows and supplied player state |
| Cast outcome | Available facilities, skill gain, cooldown, and interruption or failure observed for a particular cast | Scenario observations |
| Market | Auctioneer and market IDs, auction IDs, full item key or link, quantities, ownership, copper prices, and snapshot availability | Supplied offers |
| Sale | Duration, deposit quote, auction ID, unique execution ID, filled quantity, gross price, consignment, returned deposit, and delivery delay | Supplied market policy and settlement |
| Mail and accounting | Buyer identity and cost, seller amounts, attachment or payout, and successful inventory or wallet transfer | Typed messages and normal Lua event consumers |

Use the full item key for equipment variants and integer copper for money. The item catalog also supplies the vendor price. Trade journal records need the market or auctioneer context along with the character and the item key to match receipts to the right inventory basis.

For commodity purchases, record how many units filled at each price. For a sale, tie each invoice to the filled lot and keep the deposit paid distinct from the deposit returned. Realized profit is the claimed payout minus the cost basis of the sold quantity and the corresponding deposit paid.

## State and verification

The simulator revalidates the bag and facility state at cast completion. A completed sale transfers a settled amount to the inbox. Claiming a letter is a separate transaction that changes the wallet or bags exactly once. Market browsing, item search, commodity search and posting read the same active offers. The replicate scan captures a snapshot for the active auctioneer. UI reconstruction discards the old auction interface and restores pending payout, expiry and mail-claim responses from the modeled game state.

In the Deepcraft scenario, one Rough Stone costs 200 copper. Recipe 2660 converts it into one Rough Sharpening Stone with the same cost basis. The sale grosses 500 copper and the claim returns 495 copper after the 20-copper deposit return and a 25-copper cut. The wallet and realized profit therefore both rise by 275 copper relative to the pre-purchase baseline.

The recipe slice contains 14 verified fixed-yield recipes. The scenario supplies server-dependent values such as the auctioneer-to-market mapping, duration and deposit, fee rounding, the quantity filled, mail delivery delay, and skill-up outcomes. Broader native validation requires recording these values alongside build, region, realm, faction and auctioneer, including partial fills, expiration, cancellation, and repeated delivery callbacks. Expanding beyond fixed-yield crafts requires observations of alternate inputs, variable output and any modifiers that affect it. Exact native response timing and live server policy remain open.

## Sources

- [Pinned crafting catalog and source manifest](../../specs/forever-crafting-catalog.md)
- [Craft execution and scenario inputs](../../specs/forever-crafting-execution.md)
- [Auction scenario input contract](../../admin-api/auction-house.md)
- [Mail scenario input contract](../../admin-api/mail.md)
- [Pinned Blizzard auction API declarations](https://github.com/Gethe/wow-ui-source/blob/aff0d8cd53bf4d9ef1c1dd2786b94461a276fb16/Interface/AddOns/Blizzard_APIDocumentationGenerated/AuctionHouseDocumentation.lua)
- [Pinned Blizzard mail event declarations](https://github.com/Gethe/wow-ui-source/blob/aff0d8cd53bf4d9ef1c1dd2786b94461a276fb16/Interface/AddOns/Blizzard_APIDocumentationGenerated/MailInfoDocumentation.lua)
- [Blizzard's auction hotfix rollout note](https://us.forums.blizzard.com/en/wow/t/wow-forever-hotfixes-november-25-2026/2403040/7)

## See Also

- [[crafting-reagents]]
- [[client-profiles]]
