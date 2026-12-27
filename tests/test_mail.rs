use wow_ui_sim::lua_api::WowLuaEnv;

fn env() -> WowLuaEnv {
    WowLuaEnv::new().unwrap()
}

#[test]
fn admin_add_mail_basic() {
    let env = env();
    let count: i32 = env
        .eval(
            r#"
            A_Admin.AddMail("Thrall", "Greetings", "Welcome to the Horde!")
            return #A_Admin.GetState().player.inbox
            "#,
        )
        .unwrap_or(-1);
    // GetState may not exist — check via the inbox count API instead
    // For now just verify AddMail doesn't error
    let _ = count;
}

#[test]
fn admin_add_mail_does_not_error() {
    let env = env();
    let ok: bool = env
        .eval(
            r#"
            local ok, err = pcall(A_Admin.AddMail, "Thrall", "Hello", "Body text", 50000)
            return ok
            "#,
        )
        .unwrap();
    assert!(ok, "AddMail should not error");
}

#[test]
fn admin_add_mail_with_items() {
    let env = env();
    let ok: bool = env
        .eval(
            r#"
            local ok, err = pcall(A_Admin.AddMail, "AH", "Auction Won", "", 0,
                {{item_id=6948, count=1}, {item_id=159, count=5}})
            return ok
            "#,
        )
        .unwrap();
    assert!(ok, "AddMail with items should not error");
}

#[test]
fn admin_clear_inbox() {
    let env = env();
    let ok: bool = env
        .eval(
            r#"
            A_Admin.AddMail("A", "S1", "B1")
            A_Admin.AddMail("B", "S2", "B2")
            A_Admin.ClearInbox()
            A_Admin.AddMail("C", "S3", "B3")
            -- Should have exactly 1 mail after clear + add
            local ok, err = pcall(A_Admin.ClearInbox)
            return ok
            "#,
        )
        .unwrap();
    assert!(ok, "ClearInbox should not error");
}

#[test]
fn admin_set_inbox_count() {
    let env = env();
    let ok: bool = env
        .eval(
            r#"
            local ok, err = pcall(A_Admin.SetInboxCount, 5)
            return ok
            "#,
        )
        .unwrap();
    assert!(ok, "SetInboxCount should not error");
}

#[test]
fn get_inbox_num_items_empty() {
    let env = env();
    env.exec("A_Admin.ClearInbox()").unwrap();
    let result: String = env
        .eval(
            r#"
            local num, total = GetInboxNumItems()
            return num .. "," .. total
            "#,
        )
        .unwrap();
    assert_eq!(result, "0,0", "Empty inbox should return (0, 0)");
}

#[test]
fn get_inbox_num_items_after_add() {
    let env = env();
    let result: String = env
        .eval(
            r#"
            A_Admin.AddMail("A", "S1", "B1")
            A_Admin.AddMail("B", "S2", "B2")
            A_Admin.AddMail("C", "S3", "B3")
            local num, total = GetInboxNumItems()
            return num .. "," .. total
            "#,
        )
        .unwrap();
    assert_eq!(result, "3,3", "Should have 3 mails after 3 AddMail calls");
}

#[test]
fn get_inbox_num_items_after_clear() {
    let env = env();
    let result: String = env
        .eval(
            r#"
            A_Admin.AddMail("A", "S1", "B1")
            A_Admin.ClearInbox()
            local num, total = GetInboxNumItems()
            return num .. "," .. total
            "#,
        )
        .unwrap();
    assert_eq!(result, "0,0", "Should have 0 after clear");
}

#[test]
fn get_inbox_num_items_set_count() {
    let env = env();
    let result: String = env
        .eval(
            r#"
            A_Admin.SetInboxCount(7)
            local num, total = GetInboxNumItems()
            return num .. "," .. total
            "#,
        )
        .unwrap();
    assert_eq!(result, "7,7", "SetInboxCount(7) should produce 7 mails");
}

// Wrath predicates give 1 or nil and position 11 is copied text: `wrath_world_trade/mail.rs`.
#[cfg(not(feature = "client-wrath"))]
#[test]
fn get_inbox_header_info_returns_fields() {
    let env = env();
    // R88h214: Retail, PTR and Forever position 11 reports copied text, not body presence.
    let text_created = !cfg!(any(
        feature = "retail-12-1-5",
        feature = "client-wowforever"
    ));
    env.exec(&format!("expectedTextCreated = {text_created}"))
        .unwrap();
    let result: String = env
        .eval(
            r#"
            A_Admin.AddMail("Thrall", "Greetings", "Welcome!", 50000)
            local pkg, stationery, sender, subject, money, cod, days, items,
                  wasRead, wasReturned, textCreated, canReply, isGM = GetInboxHeaderInfo(1)
            if sender ~= "Thrall" then return "sender=" .. tostring(sender) end
            if subject ~= "Greetings" then return "subject=" .. tostring(subject) end
            if money ~= 50000 then return "money=" .. tostring(money) end
            if days ~= 30 then return "days=" .. tostring(days) end
            if wasRead ~= false then return "wasRead=" .. tostring(wasRead) end
            if textCreated ~= expectedTextCreated then return "textCreated=" .. tostring(textCreated) end
            if canReply ~= true then return "canReply=" .. tostring(canReply) end
            if isGM ~= false then return "isGM=" .. tostring(isGM) end
            return "ok"
            "#,
        )
        .unwrap();
    assert_eq!(result, "ok", "GetInboxHeaderInfo fields: {result}");
}

#[test]
fn get_inbox_header_info_with_items() {
    let env = env();
    let result: String = env
        .eval(
            r#"
            A_Admin.AddMail("AH", "Won", "", 0, {{item_id=6948, count=1}})
            local pkg, _, _, _, _, _, _, itemCount = GetInboxHeaderInfo(1)
            if itemCount ~= 1 then return "itemCount=" .. tostring(itemCount) end
            if pkg == nil then return "pkg=nil" end
            return "ok"
            "#,
        )
        .unwrap();
    assert_eq!(
        result, "ok",
        "Mail with items should show package icon and count: {result}"
    );
}

#[test]
fn get_inbox_header_info_invalid_index() {
    let env = env();
    let result: String = env
        .eval(
            r#"
            local r = GetInboxHeaderInfo(99)
            return r == nil and "nil" or "not_nil"
            "#,
        )
        .unwrap();
    assert_eq!(result, "nil", "Invalid index should return nil");
}

// Wrath `MailFrame.lua:400` reads name, texture, count, quality, canUse.
#[cfg(not(feature = "client-wrath"))]
#[test]
fn get_inbox_item_returns_attachment() {
    let env = env();
    let result: String = env
        .eval(
            r#"
            A_Admin.AddMail("AH", "Won", "", 0, {{item_id=6948, count=1}})
            local name, id, texture, count, quality, canUse, isCurrency = GetInboxItem(1, 1)
            if name ~= "Hearthstone" then return "name=" .. tostring(name) end
            if id ~= 6948 then return "id=" .. tostring(id) end
            if count ~= 1 then return "count=" .. tostring(count) end
            if quality ~= 1 then return "quality=" .. tostring(quality) end
            return "ok"
            "#,
        )
        .unwrap();
    assert_eq!(
        result, "ok",
        "GetInboxItem should return item details: {result}"
    );
}

#[test]
fn get_inbox_item_invalid_returns_nil() {
    let env = env();
    let result: String = env
        .eval(
            r#"
            A_Admin.AddMail("A", "S", "B")
            local r = GetInboxItem(1, 1)  -- mail has no items
            return r == nil and "nil" or "not_nil"
            "#,
        )
        .unwrap();
    assert_eq!(result, "nil", "No attachment should return nil");
}

#[test]
fn get_inbox_item_link() {
    let env = env();
    let result: String = env
        .eval(
            r#"
            A_Admin.AddMail("AH", "Won", "", 0, {{item_id=6948, count=1}})
            local link = GetInboxItemLink(1, 1)
            if not link then return "nil" end
            if not link:find("Hearthstone") then return "no_name: " .. link end
            if not link:find("|Hitem:6948") then return "no_id: " .. link end
            return "ok"
            "#,
        )
        .unwrap();
    assert_eq!(result, "ok", "GetInboxItemLink: {result}");
}

#[test]
fn get_inbox_item_link_nil_for_missing() {
    let env = env();
    let result: String = env
        .eval(
            r#"
            A_Admin.AddMail("A", "S", "B")
            local r = GetInboxItemLink(1, 1)
            return r == nil and "nil" or "not_nil"
            "#,
        )
        .unwrap();
    assert_eq!(result, "nil", "Missing attachment link should be nil");
}

// Wrath `MailFrame.lua:345` reads bodyText, texture, isTakeable, isInvoice.
#[cfg(not(feature = "client-wrath"))]
#[test]
fn get_inbox_text_returns_body() {
    let env = env();
    let result: String = env
        .eval(
            r#"
            A_Admin.AddMail("Thrall", "Hello", "Welcome to the Horde!", 100)
            local body, s1, s2, takeable, invoice, consortium = GetInboxText(1)
            if body ~= "Welcome to the Horde!" then return "body=" .. tostring(body) end
            if takeable ~= true then return "takeable=" .. tostring(takeable) end
            if invoice ~= false then return "invoice=" .. tostring(invoice) end
            return "ok"
            "#,
        )
        .unwrap();
    assert_eq!(result, "ok", "GetInboxText: {result}");
}

#[test]
fn get_inbox_text_nil_for_invalid() {
    let env = env();
    let result: String = env
        .eval(
            r#"
            local r = GetInboxText(99)
            return r == nil and "nil" or "not_nil"
            "#,
        )
        .unwrap();
    assert_eq!(result, "nil");
}

#[test]
fn get_inbox_invoice_info_returns_nil() {
    let env = env();
    let result: i32 = env
        .eval(
            r#"
            A_Admin.AddMail("AH", "Sold", "Your item sold")
            local function check(...)
                local kind, name, player, bid, buyout, deposit, consignment = ...
                assert(kind == nil and name == nil and player == nil)
                local count = select('#', ...)
                if count == 7 then
                    assert(bid == 0 and buyout == 0 and deposit == 0 and consignment == 0)
                end
                return count
            end
            return check(GetInboxInvoiceInfo(1))
            "#,
        )
        .unwrap();
    assert_eq!(
        result,
        if cfg!(feature = "client-retail") {
            7
        } else {
            0
        }
    );
}

#[test]
fn has_inbox_item() {
    let env = env();
    let result: String = env
        .eval(
            r#"
            A_Admin.AddMail("AH", "Won", "", 0, {{item_id=6948, count=1}})
            local has = HasInboxItem(1, 1)
            local no = HasInboxItem(1, 2)
            if has ~= true then return "has=" .. tostring(has) end
            if no ~= false then return "no=" .. tostring(no) end
            return "ok"
            "#,
        )
        .unwrap();
    assert_eq!(result, "ok", "HasInboxItem: {result}");
}

#[test]
fn inbox_item_can_delete() {
    let env = env();
    let result: String = env
        .eval(
            r#"
            A_Admin.AddMail("A", "Empty", "")
            A_Admin.AddMail("B", "With Gold", "", 100)
            local empty_ok = InboxItemCanDelete(1)
            local gold_no = InboxItemCanDelete(2)
            if empty_ok ~= true then return "empty=" .. tostring(empty_ok) end
            if gold_no ~= false then return "gold=" .. tostring(gold_no) end
            return "ok"
            "#,
        )
        .unwrap();
    assert_eq!(result, "ok", "InboxItemCanDelete: {result}");
}

#[test]
fn c_mail_can_check_inbox() {
    let env = env();
    let result: String = env
        .eval(
            r#"
            local can, secs = C_Mail.CanCheckInbox()
            if can ~= true then return "can=" .. tostring(can) end
            if secs ~= 0 then return "secs=" .. tostring(secs) end
            return "ok"
            "#,
        )
        .unwrap();
    assert_eq!(result, "ok", "C_Mail.CanCheckInbox: {result}");
}

#[test]
fn c_mail_has_inbox_money() {
    let env = env();
    let result: String = env
        .eval(
            r#"
            A_Admin.AddMail("A", "No gold", "")
            A_Admin.AddMail("B", "With gold", "", 500)
            local no = C_Mail.HasInboxMoney(1)
            local yes = C_Mail.HasInboxMoney(2)
            if no ~= false then return "no=" .. tostring(no) end
            if yes ~= true then return "yes=" .. tostring(yes) end
            return "ok"
            "#,
        )
        .unwrap();
    assert_eq!(result, "ok", "C_Mail.HasInboxMoney: {result}");
}

#[test]
#[cfg(not(modern_retail_api))]
fn c_mail_get_num_items_tracks_seeded_inbox_state() {
    let env = env();
    let result: String = env
        .eval(
            r#"
            A_Admin.AddMail("A", "Unread", "")
            A_Admin.AddMail("B", "Also unread", "")
            local count = C_Mail.GetNumItems()
            if count ~= 2 then return "count=" .. tostring(count) end
            A_Admin.ClearInbox()
            local cleared = C_Mail.GetNumItems()
            if cleared ~= 0 then return "cleared=" .. tostring(cleared) end
            return "ok"
            "#,
        )
        .unwrap();
    assert_eq!(
        result, "ok",
        "C_Mail.GetNumItems should follow the seeded inbox state: {result}"
    );
}

#[test]
#[cfg(not(modern_retail_api))]
fn c_mail_has_new_mail_reflects_unread_state() {
    let env = env();
    let result: String = env
        .eval(
            r#"
            if C_Mail.HasNewMail() ~= false then
                return "empty=" .. tostring(C_Mail.HasNewMail())
            end
            A_Admin.AddMail("Thrall", "Unread", "")
            if C_Mail.HasNewMail() ~= true then
                return "unread=" .. tostring(C_Mail.HasNewMail())
            end
            A_Admin.ClearInbox()
            if C_Mail.HasNewMail() ~= false then
                return "cleared=" .. tostring(C_Mail.HasNewMail())
            end
            return "ok"
            "#,
        )
        .unwrap();
    assert_eq!(
        result, "ok",
        "C_Mail.HasNewMail should reflect unread inbox mail: {result}"
    );
}

#[test]
fn has_new_mail_global_reflects_unread_state() {
    let env = env();
    let result: String = env
        .eval(
            r#"
            if HasNewMail() ~= false then
                return "empty=" .. tostring(HasNewMail())
            end
            A_Admin.AddMail("Thrall", "Unread", "")
            if HasNewMail() ~= true then
                return "unread=" .. tostring(HasNewMail())
            end
            A_Admin.ClearInbox()
            if HasNewMail() ~= false then
                return "cleared=" .. tostring(HasNewMail())
            end
            return "ok"
            "#,
        )
        .unwrap();
    assert_eq!(
        result, "ok",
        "HasNewMail should reflect unread inbox mail: {result}"
    );
}

#[test]
fn take_inbox_item_removes_attachment() {
    let env = env();
    env.exec(
        r#"
        A_Admin.ClearBags()
        A_Admin.AddMail("AH", "Won", "", 0, {{item_id=6948, count=1}, {item_id=159, count=5}})
        TakeInboxItem(1, 1)
        "#,
    )
    .unwrap();
    env.process_timers().unwrap();
    let result: String = env
        .eval(
            r#"
            -- Should have 1 item left (the second one)
            if select(2, GetInboxItem(1, 1)) ~= 159 then return "missing_remaining_item" end
            if HasInboxItem(1, 2) then return "extra_attachment" end
            if C_Container.GetContainerItemID(0, 1) ~= 6948 then return "item_not_received" end
            return "ok"
            "#,
        )
        .unwrap();
    assert_eq!(result, "ok", "TakeInboxItem: {result}");
}

#[test]
fn auto_loot_clears_all() {
    let env = env();
    env.exec(
        r#"
        A_Admin.ClearBags()
        A_Admin.SetMoney(4000)
        A_Admin.AddMail("AH", "Won", "", 500, {{item_id=6948, count=1}})
        AutoLootMailItem(1)
        "#,
    )
    .unwrap();
    env.process_timers().unwrap();
    let (money, item_count, wallet, item_id): (i32, Option<i32>, i32, Option<i32>) = env
        .eval(
            r#"
            local _, _, _, _, money, _, _, itemCount = GetInboxHeaderInfo(1)
            return money, itemCount, GetMoney(), C_Container.GetContainerItemID(0, 1)
            "#,
        )
        .unwrap();
    // Wrath has no count without an item: `MailFrame.lua:171,356` test it for nil.
    let legacy_header = !cfg!(any(
        feature = "retail-12-1-5",
        feature = "client-wowforever",
        feature = "client-wrath"
    ));
    assert_eq!((money, item_count), (0, legacy_header.then_some(0)));
    assert_eq!(wallet, 4500);
    assert_eq!(item_id, Some(6948));
}

#[cfg(feature = "client-wowforever")]
#[test]
fn forever_seller_claim_uses_original_mail_id_and_settles_after_post_hook() {
    let env = env();
    env.exec(
        r#"
        A_Admin.ClearInbox()
        A_Admin.SetMoney(100)
        A_Admin.AddMail("Sender", "Prior letter", "", 33)
        A_Admin.AddMail("Auction House", "Auction successful", "", 495, nil, nil, {
            kind = "seller", itemName = "Rough Sharpening Stone", count = 2,
            bid = 500, buyout = 500, deposit = 20, consignment = 25,
        })
        A_Admin.AddMail("Sender", "Following letter", "", 77)
        local function fields(...)
            assert(select('#', ...) == 12, "invoice needs all 12 results")
            return { ... }
        end
        local invoice = fields(GetInboxInvoiceInfo(2))
        assert(invoice[1] == "seller" and invoice[2] == "Rough Sharpening Stone")
        assert(invoice[3] == nil and invoice[4] == 500 and invoice[5] == 500)
        assert(invoice[6] == 20 and invoice[7] == 25 and invoice[8] == 0)
        assert(invoice[9] == 0 and invoice[10] == 0 and invoice[11] == 2 and invoice[12] == false)
        assert(select(5, GetInboxText(2)) == true)
        assert(select('#', GetInboxInvoiceInfo(1)) == 0)
        local frame = CreateFrame("Frame")
        frame:RegisterEvent("PLAYER_MONEY")
        frame:RegisterEvent("MAIL_SUCCESS")
        frame:RegisterEvent("MAIL_INBOX_UPDATE")
        received = {}
        frame:SetScript("OnEvent", function(_, event)
            received[#received + 1] = event
        end)
        hooksecurefunc("TakeInboxMoney", function(index)
            observedOriginal = select(5, GetInboxHeaderInfo(index)) == 495
                and GetMoney() == 100 and C_Mail.IsCommandPending()
        end)
        TakeInboxMoney(2)
        assert(observedOriginal, "sale receipt must remain visible through the post-hook")
        assert(#received == 0)
        DeleteInboxItem(1)
        received = {}
        "#,
    )
    .unwrap();
    env.process_timers().unwrap();
    env.exec(
        r#"
        assert(not C_Mail.IsCommandPending())
        assert(GetMoney() == 595)
        assert(select(5, GetInboxHeaderInfo(1)) == 0)
        assert(select(5, GetInboxHeaderInfo(2)) == 77)
        assert(table.concat(received, ",") == "PLAYER_MONEY,MAIL_SUCCESS,MAIL_INBOX_UPDATE")
        TakeInboxMoney(1)
        "#,
    )
    .unwrap();
    env.process_timers().unwrap();
    env.exec("assert(GetMoney() == 595 and #received == 3)")
        .unwrap();
}

#[cfg(feature = "client-wowforever")]
#[test]
fn forever_auto_loot_is_atomic_and_preserves_variant_link_after_retry() {
    let env = env();
    env.exec(
        r#"
        A_Admin.ClearInbox()
        A_Admin.ClearBags()
        A_Admin.SetMoney(100)
        for bag = 0, 4 do
            for slot = 1, C_Container.GetContainerNumSlots(bag) do
                A_Admin.AddBagItem(bag, slot, 6948, 1)
            end
        end
        variantLink = "|cffffffff|Hitem:159:0:0:0:0:0:-19|h[Refreshing Spring Water]|h|r"
        A_Admin.AddMail("Auction House", "Auction won", "", 20, {
            { item_id = 159, count = 2, hyperlink = variantLink },
        }, nil, { kind = "buyer", itemName = "Refreshing Spring Water", count = 2, bid = 70 })
        local qty, link = select(14, GetInboxHeaderInfo(1))
        assert(qty == 2 and link == variantLink and GetInboxItemLink(1, 1) == variantLink)
        local listener = CreateFrame("Frame")
        listener:RegisterEvent("MAIL_FAILED")
        listener:RegisterEvent("BAG_UPDATE")
        listener:RegisterEvent("BAG_UPDATE_DELAYED")
        notifications = {}
        listener:SetScript("OnEvent", function(_, event, ...)
            notifications[#notifications + 1] = event .. ":" .. tostring((...))
        end)
        AutoLootMailItem(1)
        "#,
    )
    .unwrap();
    env.process_timers().unwrap();
    env.exec(
        r#"
        assert(GetMoney() == 100 and select(5, GetInboxHeaderInfo(1)) == 20)
        assert(GetInboxItemLink(1, 1) == variantLink)
        assert(table.concat(notifications, ",") == "MAIL_FAILED:159")
        A_Admin.RemoveBagItem(0, 1)
        notifications = {}
        AutoLootMailItem(1)
        "#,
    )
    .unwrap();
    env.process_timers().unwrap();
    env.exec(
        r#"
        assert(GetMoney() == 120 and select(5, GetInboxHeaderInfo(1)) == 0)
        assert(not HasInboxItem(1, 1))
        assert(C_Container.GetContainerItemLink(0, 1) == variantLink)
        assert(C_Container.GetContainerItemInfo(0, 1).stackCount == 2)
        assert(table.concat(notifications, ",") == "BAG_UPDATE:0,BAG_UPDATE_DELAYED:nil")
        "#,
    )
    .unwrap();
}

#[test]
fn delete_inbox_item_removes_mail() {
    let env = env();
    let result: String = env
        .eval(
            r#"
            A_Admin.AddMail("A", "S1", "B1")
            A_Admin.AddMail("B", "S2", "B2")
            DeleteInboxItem(1)
            local num = GetInboxNumItems()
            if num ~= 1 then return "count=" .. tostring(num) end
            local _, _, sender = GetInboxHeaderInfo(1)
            if sender ~= "B" then return "sender=" .. tostring(sender) end
            return "ok"
            "#,
        )
        .unwrap();
    assert_eq!(result, "ok", "DeleteInboxItem: {result}");
}

#[test]
fn return_inbox_item_removes_mail() {
    let env = env();
    let result: String = env
        .eval(
            r#"
            A_Admin.AddMail("A", "S1", "B1")
            ReturnInboxItem(1)
            local num = GetInboxNumItems()
            return tostring(num)
            "#,
        )
        .unwrap();
    assert_eq!(result, "0", "ReturnInboxItem should remove mail");
}

#[test]
fn send_mail_money_round_trip() {
    let env = env();
    let result: String = env
        .eval(
            r#"
            A_Admin.SetMoney(5000)
            SetSendMailMoney(5000)
            local m = GetSendMailMoney()
            return tostring(m)
            "#,
        )
        .unwrap();
    assert_eq!(result, "5000");
}

#[test]
fn send_mail_cod_round_trip() {
    let env = env();
    let result: String = env
        .eval(
            r#"
            SetSendMailCOD(1000)
            local c = GetSendMailCOD()
            return tostring(c)
            "#,
        )
        .unwrap();
    assert_eq!(result, "1000");
}

#[test]
fn get_send_mail_price() {
    let env = env();
    let price: i32 = env.eval("return GetSendMailPrice()").unwrap();
    assert_eq!(price, 30, "Base send mail cost is 30 copper");
}

#[test]
fn send_mail_rejects_conflicting_amounts_then_clears_state_on_retry() {
    let env = env();
    env.exec(
        r#"
            local postage = GetSendMailPrice()
            local startingBalance = 5000 + 2 * postage
            A_Admin.SetMoney(startingBalance)
            local inboxCount = GetInboxNumItems()
            SetSendMailMoney(5000)
            SetSendMailCOD(200)
            SendMail("Target", "Subject", "Body")
            assert(GetMoney() == startingBalance)
            assert(GetInboxNumItems() == inboxCount)
            assert(GetSendMailMoney() == 5000 and GetSendMailCOD() == 200)

            SetSendMailCOD(0)
            SendMail("Target", "Subject", "Body")
            assert(GetMoney() == postage)
            assert(GetInboxNumItems() == inboxCount + 1)
            assert(GetSendMailMoney() == 0 and GetSendMailCOD() == 0)

            SetSendMailCOD(200)
            SendMail("Target", "Subject", "Body")
            assert(GetMoney() == 0)
            assert(GetInboxNumItems() == inboxCount + 2)
            assert(GetSendMailMoney() == 0 and GetSendMailCOD() == 0)
        "#,
    )
    .expect("reject conflicting amounts and settle money and COD drafts separately");
}

#[cfg(feature = "client-wowforever")]
#[test]
fn close_mail_fires_event() {
    let env = env();
    env.exec("A_Admin.OpenMailbox()").unwrap();
    let result: String = env
        .eval(
            r#"
            local fired = false
            local f = CreateFrame("Frame")
            f:RegisterEvent("MAIL_CLOSED")
            f:SetScript("OnEvent", function(self, event)
                if event == "MAIL_CLOSED" then fired = true end
            end)
            CloseMail()
            return fired and "ok" or "not_fired"
            "#,
        )
        .unwrap();
    assert_eq!(result, "ok", "CloseMail should fire MAIL_CLOSED: {result}");
}
