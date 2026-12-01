# Mail

| Function | Description |
|----------|-------------|
| `A_Admin.AddMail(sender, subject, body, money, items, daysLeft, invoice)` | Append one inbox message |
| `A_Admin.ClearInbox()` | Remove all mail from the inbox |
| `A_Admin.SetInboxCount(n)` | Replace the inbox with `n` unread fixture messages |

`money` is in copper. Each attachment supplies `item_id`, optional `count` and `quality`, and an optional full `hyperlink` for a specific item variant. An omitted `daysLeft` gives the message a 30-day fixture lifetime. An explicit lifetime must be finite and nonnegative.

An optional `invoice` supplies an auction receipt and disables replies. It requires `kind` (`buyer`, `seller`, or `seller_temp_invoice`), a nonempty `itemName`, and positive integer `count`. Supply `playerName` when the counterparty is known. The fields `bid`, `buyout`, `deposit`, and `consignment` are integer copper amounts across the transaction. Supply `moneyDelay`, `etaHour`, and `etaMin` when the receipt describes a pending payout, and `commerceAuction` as a boolean when applicable. Optional numbers default to zero and the flag defaults to false. The caller supplies the amount currently claimable in `money`.

In Forever, a claim holds the message identity until the next timer boundary. `C_Mail.IsCommandPending()` reports the outstanding claim. The callback credits money and places attachments in carried bags before sending success and inbox notifications. A failed transfer preserves the message and publishes `MAIL_FAILED`. The timer boundary and notification order are simulator policy. [Original Forever mail consumer](https://github.com/Gethe/wow-ui-source/blob/aff0d8cd53bf4d9ef1c1dd2786b94461a276fb16/Interface/AddOns/Blizzard_MailFrame/MailFrame.lua#L766)

`A_Admin.OpenMailbox()` opens the MailInfo interaction and publishes `MAIL_SHOW`. Closing the interaction through the original window or `A_Admin.CloseMailbox()` publishes `MAIL_CLOSED`. Each event has zero arguments. The mailbox closes on `ReloadUI` and an outstanding claim keeps its original message identity. [Pinned Forever mail events](https://github.com/Gethe/wow-ui-source/blob/aff0d8cd53bf4d9ef1c1dd2786b94461a276fb16/Interface/AddOns/Blizzard_APIDocumentationGenerated/MailInfoDocumentation.lua#L93)
