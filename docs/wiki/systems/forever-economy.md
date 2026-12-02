# Forever gathering, crafting, auction and mail

The Forever economy links the pinned recipe catalog, player inventory and wallet, an auctioneer's market, and typed inbox messages. A packaged addon can trace the cost of bought reagents into a finished craft, then recognize the realized proceeds when the player claims the seller invoice.

## Data needed for a replay

| Input | Data used by the simulator | Source |
| --- | --- | --- |
| Recipe | Recipe spell and skill-line IDs, learned state, ranks, reagent item IDs and counts, output item and yield, cast time, focus and tool category, and item stack limits | Pinned 70707 crafting rows, 71139 recipe cast times and supplied player state |
| Cast outcome | Available facilities, skill gain, cooldown, and interruption or failure observed for a particular cast | Scenario observations |
| Market | Auctioneer and market IDs, auction IDs, full item key or link, quantities, ownership, copper prices, and snapshot availability | Supplied offers |
| Sale | Duration, deposit quote, auction ID, unique execution ID, filled quantity, gross price, consignment, returned deposit, and delivery delay | Supplied market policy and settlement |
| Mail and accounting | Buyer identity and cost, seller amounts, attachment or payout, and successful inventory or wallet transfer | Typed messages and normal Lua event consumers |

Use the full item key for equipment variants and integer copper for money. The item catalog also supplies the vendor price. Trade journal records need the market or auctioneer context along with the character and the item key to match receipts to the right inventory basis.

For commodity purchases, record how many units filled at each price. For a sale, tie each invoice to the filled lot and keep the deposit paid distinct from the deposit returned. Realized profit is the claimed payout minus the cost basis of the sold quantity and the corresponding deposit paid.

## Recipe cast times

On Forever 71139, `C_Spell.GetSpellInfo(recipeID).castTime` and the fourth result of `GetSpellInfo` report the base duration in milliseconds, including before the player learns the recipe. A bolt of linen takes 3,000 ms and a brown linen vest takes 5,125 ms. The cast bar and the inventory settlement use the same duration.

The preview table covers 2,493 profession spells with create-item or enchant-item effects in this build, including 196 Alchemy recipes. The executable catalog supplies reagents, yields, and requirements for 15 of those recipes. To regenerate the previews, run `python3 tools/gen_forever_recipe_previews.py`. The generator verifies the five Wago export hashes and joins the default-difficulty spell record to its base casting time. [Generator and source hashes](../../../tools/gen_forever_recipe_previews.py) · [SpellCastTimes for 71139](https://wago.tools/db2/SpellCastTimes/csv?build=1.60.1.71139)

## State and verification

The simulator revalidates the bag and facility state at cast completion. A completed sale transfers a settled amount to the inbox. Claiming a letter is a separate transaction that changes the wallet or bags exactly once. Market browsing, item search, commodity search and posting read the same active offers. The replicate scan captures a snapshot for the active auctioneer. UI reconstruction discards the old auction interface and restores pending payout, expiry and mail-claim responses from the modeled game state.

In the Deepcraft scenario, one Rough Stone costs 200 copper. Recipe 2660 converts it into one Rough Sharpening Stone with the same cost basis. The sale grosses 500 copper and the claim returns 495 copper after the 20-copper deposit return and a 25-copper cut. The wallet and realized profit therefore both rise by 275 copper relative to the pre-purchase baseline.

The [recipe catalog](../../specs/forever-crafting-catalog.md) contains fixed-yield recipes. The scenario supplies server-dependent values such as the auctioneer-to-market mapping, duration and deposit, fee rounding, the quantity filled, mail delivery delay, and skill-up outcomes. Broader native validation requires recording these values alongside build, region, realm, faction and auctioneer, including partial fills, expiration, cancellation, and repeated delivery callbacks. Expanding beyond fixed-yield crafts requires observations of alternate inputs, variable output and any modifiers that affect it. Exact native response timing and live server policy remain open.

## Deepcraft workflows

- **Mining.** One harvest from a copper vein yields two Copper Ore (2770). At a supplied price of 120 copper per ore, the farming window values the haul at 240 copper. Repeated loot notifications and a second attempt to take the slot leave the bag count and valuation at their original totals. [Gathering scenario inputs](../../admin-api/loot.md)
- **Fishing.** A fisher casts from the Deepcraft widget and interacts with the bobber after a supplied bite. Claiming its loot transfers the catch to bags and supplies the localized chat used by Deepcraft’s timed earnings forecast. [Fishing inputs](../../admin-api/loot.md#fishing-in-forever)
- **Tailoring.** Buying two Linen Cloth (2589) for 20 copper and one Coarse Thread (2320) for 3 supplies both casts. Recipe 2963 turns the cloth into a Bolt of Linen Cloth (2996). Recipe 2385 consumes the bolt and thread to make a Brown Linen Vest (2568). Deepcraft can attribute all 23 copper to the vest once both casts finish.
- **Mail between characters.** Successive logins use `--account-mail` and the same `--session-wtf-path` to share a local mail account. Named logins resolve their persistent player GUID before add-ons load. The open send form reads the supplied COD policy and attachment count. The sender splits two cloth from a stack of 20 into a draft. After the player sends the letter, the addressed character can claim the two cloth and the sender retains 18. [Mail scenario inputs](../../admin-api/mail.md)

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
