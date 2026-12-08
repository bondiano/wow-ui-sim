# Mail

| Function | Description |
|----------|-------------|
| `A_Admin.AddMail(sender, subject, body, money, items, daysLeft, textCopyEligibleOrInvoice)` | Append one inbox message |
| `A_Admin.ClearInbox()` | Remove all mail from the inbox |
| `A_Admin.SetInboxCount(n)` | Replace the inbox with `n` unread fixture messages |

`money` is in copper. Each attachment supplies `item_id`, optional `count` and `quality`, and an optional full `hyperlink` for a specific item variant. An omitted `daysLeft` gives the message a 30-day fixture lifetime. An explicit lifetime must be finite and nonnegative.

In Forever, a fixture with a nonempty body is eligible for Copy Letter by default. Pass `false` as the seventh argument to suppress copying. Empty bodies and auction receipts are ineligible.

An invoice table in the seventh argument supplies an auction receipt and disables replies. It requires `kind` (`buyer`, `seller`, or `seller_temp_invoice`), a nonempty `itemName`, and positive integer `count`. Supply `playerName` when the counterparty is known. The fields `bid`, `buyout`, `deposit`, and `consignment` are integer copper amounts across the transaction. Supply `moneyDelay`, `etaHour`, and `etaMin` when the receipt describes a pending payout, and `commerceAuction` as a boolean when applicable. Optional numbers default to zero and the flag defaults to false. The caller supplies the amount currently claimable in `money`.

In Forever, a claim holds the message identity until the next timer boundary. `C_Mail.IsCommandPending()` reports the outstanding claim. The callback credits money and places attachments in carried bags before sending success and inbox notifications. A failed transfer preserves the message and publishes `MAIL_FAILED`. The timer boundary and notification order are simulator policy. [Original Forever mail consumer](https://github.com/Gethe/wow-ui-source/blob/aff0d8cd53bf4d9ef1c1dd2786b94461a276fb16/Interface/AddOns/Blizzard_MailFrame/MailFrame.lua#L766)

`A_Admin.OpenMailbox()` opens the MailInfo interaction and publishes `MAIL_SHOW`. Closing the interaction through the original window or `A_Admin.CloseMailbox()` publishes `MAIL_CLOSED`. Each event has zero arguments. The mailbox closes on `ReloadUI` and an outstanding claim keeps its original message identity. [Pinned Forever mail events](https://github.com/Gethe/wow-ui-source/blob/aff0d8cd53bf4d9ef1c1dd2786b94461a276fb16/Interface/AddOns/Blizzard_APIDocumentationGenerated/MailInfoDocumentation.lua#L93)

## Materials mailed between Forever characters

Start successive characters with the same explicit `--session-wtf-path DIR --account-mail` and set `WOW_SIM_WTF_CHARACTER` to an actual character in the selected WTF account. Set `WOW_SIM_WTF_PATH`, `WOW_SIM_WTF_ACCOUNT` and `WOW_SIM_WTF_REALM` to choose that import explicitly. Leave SavedVariables enabled. The selected character's regular addon globals and account-wide addon settings follow the existing SavedVariables paths.

Explicit Forever WTF logins allocate a stable player GUID for each account, realm and character, including its surname. The writable session WTF stores this mapping in `forever-characters.json`. The mail account can reopen existing inventories and letters from sessions created before the GUID registry.

`C_Mail.IsCODEnabled()` returns the scenario's cash-on-delivery policy. The local economy enables COD by default. Supply `A_Admin.SetMailCODEnabled(false)` for a realm with COD disabled. Changing the policy refreshes the open send form. A blocked COD send preserves its attachments and wallet. An enabled COD letter charges the recipient once at claim and delivers the payment to the sender's inbox. The [71139 send form](https://github.com/Gethe/wow-ui-source/blob/d9c22e32cb240afb82bb2ecefbb78ef935333f59/Interface/AddOns/Blizzard_MailFrame/MailFrame.lua#L1322-L1346) uses this query with its attachment count.

Each first login enrolls the character. The local account accepts material mail addressed to another enrolled character on the same realm, by name or by name and realm. It debits the sender's displayed 30-copper postage and any attached money. The send response runs on the next timer boundary so post-hooks can inspect the original draft. Unknown recipients, insufficient funds or a changed draft produce `MAIL_FAILED` and preserve the draft. A successful transfer delivers the letter to the recipient, who still has to claim the attachment through the mailbox.

The local session WTF owns `forever-mail.json`. Its per-character records include carried bags, wallet, inbox and outgoing attachments. Sends and claims atomically replace the account state before notifying addons. An orderly logout also checkpoints the character. The account login lock allows one active character in that directory at a time. Auction mail continues to use the ordinary current-character inbox. Server-wide mail addressing, postal delays and lifetime expiry are outside this local-account scenario.
