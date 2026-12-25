use crate::lua_api::WowLuaEnv;
use crate::saved_variables::WtfConfig;
use std::path::Path;

fn login(root: &Path, name: &str) -> WowLuaEnv {
    login_on_realm(root, name, "Home Realm")
}

fn login_on_realm(root: &Path, name: &str, realm: &str) -> WowLuaEnv {
    let env = WowLuaEnv::with_session_wtf_path(root.to_owned()).expect("create isolated login");
    let config = WtfConfig::new(root, "Fixtures", realm, name);
    {
        let mut sim = env.state().borrow_mut();
        sim.player.name = name.to_string();
        sim.player.realm_name = Some(config.realm.clone());
        sim.open_mail_account(&config)
            .expect("open character's mail account");
    }
    env.exec("A_Admin.SetManualClock(0)").expect("set clock");
    env
}

#[test]
fn deliveries_and_claims_survive_relogin_without_charging_twice() {
    let temp = tempfile::tempdir().unwrap();
    let root = temp.path();
    let recipient = login(root, "Tailor");
    recipient
        .exec("A_Admin.ClearInbox(); A_Admin.ClearBags()")
        .unwrap();
    recipient.state().borrow().save_mail_account().unwrap();
    drop(recipient);
    let sender = login(root, "Supplier");
    sender
        .exec(
            r#"
        A_Admin.ClearBags()
        A_Admin.ClearInbox()
        A_Admin.SetMoney(90)
        A_Admin.AddBagItem(0, 1, 2589, 20)
        C_Container.SplitContainerItem(0, 1, 2)
        ClickSendMailItemButton(1)
        SendMail('Bad-Realm', 'Wrong destination', '')
        A_Admin.AdvanceTime(0)
        assert(GetMoney() == 90 and select(4, GetSendMailItem(1)) == 2)
        SendMail('taiLOR-HomeRealm', 'Materials', '')
        SendMail('taiLOR-HomeRealm', 'Materials', '')
        assert(select(4, GetSendMailItem(1)) == 2)
        A_Admin.AdvanceTime(0)
        assert(not HasSendMailItem(1) and GetMoney() == 60 and GetInboxNumItems() == 0)
    "#,
        )
        .unwrap();
    drop(sender);
    let outsider = login(root, "Other");
    outsider.exec("for i=1,GetInboxNumItems() do assert(select(4,GetInboxHeaderInfo(i)) ~= 'Materials') end").unwrap();
    drop(outsider);
    let recipient = login(root, "Tailor");
    recipient
        .exec(
            r#"
        assert(GetInboxNumItems() == 1 and select(3, GetInboxHeaderInfo(1)) == 'Supplier')
        assert(select(4, GetInboxItem(1,1)) == 2)
        TakeInboxItem(1,1)
        TakeInboxItem(1,1)
        A_Admin.AdvanceTime(0)
        assert(C_Item.GetItemCount(2589) == 2 and not HasInboxItem(1,1))
    "#,
        )
        .unwrap();
    drop(recipient);
    let recipient = login(root, "Tailor");
    recipient
        .exec("assert(C_Item.GetItemCount(2589) == 2 and not HasInboxItem(1,1))")
        .unwrap();
    drop(recipient);
    let sender = login(root, "Supplier");
    sender
        .exec("assert(C_Item.GetItemCount(2589) == 18 and GetMoney() == 60)")
        .unwrap();
}

#[test]
fn persisted_send_charges_the_quote_and_drops_session_item_ids() {
    let temp = tempfile::tempdir().unwrap();
    let root = temp.path();
    let recipient = login(root, "Tailor");
    recipient.exec("A_Admin.ClearInbox()").unwrap();
    recipient.state().borrow().save_mail_account().unwrap();
    drop(recipient);
    let sender = login(root, "Supplier");
    sender
        .exec(
            r#"
        A_Admin.ClearBags()
        A_Admin.SetMoney(90)
        A_Admin.AddBagItem(0, 1, 2589, 2)
        A_Admin.AddBagItem(0, 2, 159, 1)
    "#,
        )
        .unwrap();
    sender
        .state()
        .borrow_mut()
        .bag_items
        .get_mut(&(0, 1))
        .unwrap()
        .owned_identity = Some(42);
    sender
        .exec(
            r#"
        for slot = 1, 2 do
            C_Container.PickupContainerItem(0, slot)
            ClickSendMailItemButton(slot)
        end
        assert(GetSendMailPrice() == 60)
        SendMail('Tailor', 'Materials', '')
        A_Admin.AdvanceTime(0)
        assert(GetMoney() == 30)
    "#,
        )
        .unwrap();
    drop(sender);
    let recipient = login(root, "Tailor");
    let sim = recipient.state().borrow();
    let items = &sim.player.inbox[0].items;
    assert_eq!(items.len(), 2);
    let cloth = items[0].owned_item.as_ref().unwrap();
    assert_eq!(
        (cloth.item_id, cloth.stack_count, cloth.owned_identity),
        (2589, 2, None)
    );
}

#[test]
fn legacy_draft_preserves_attachment_link_across_relogin() {
    let temp = tempfile::tempdir().unwrap();
    let root = temp.path();
    drop(login(root, "Supplier"));

    let path = root.join("forever-mail.json");
    let mut store: serde_json::Value =
        serde_json::from_slice(&std::fs::read(&path).unwrap()).unwrap();
    let key = super::character_key("Supplier", "Home Realm");
    let link = "|cffffffff|Hitem:2589:0:0:0|h[Linen Cloth]|h|r";
    store["characters"][key.as_str()]["draft_items"][0] = serde_json::json!({
        "item_id": 2589,
        "count": 2,
        "quality": 1,
        "hyperlink": link,
    });
    std::fs::write(&path, serde_json::to_vec(&store).unwrap()).unwrap();

    let verify_draft = |env: &WowLuaEnv| {
        assert_eq!(
            env.eval::<String>("return GetSendMailItemLink(1)").unwrap(),
            link
        );
        assert_eq!(
            env.eval::<i32>("return select(4, GetSendMailItem(1))")
                .unwrap(),
            2
        );
    };
    let sender = login(root, "Supplier");
    verify_draft(&sender);
    sender.state().borrow().save_mail_account().unwrap();
    drop(sender);
    verify_draft(&login(root, "Supplier"));
}

#[test]
fn canceled_draft_waiting_for_bag_space_survives_relogin() {
    let temp = tempfile::tempdir().unwrap();
    let root = temp.path();
    let sender = login(root, "Supplier");
    sender
        .exec("A_Admin.ClearBags(); A_Admin.AddBagItem(0, 1, 159, 2)")
        .unwrap();
    let link = "|cffffffff|Hitem:159:0:0:0:0:0:-19|h[Refreshing Spring Water]|h|r";
    {
        let state = sender.state();
        let mut sim = state.borrow_mut();
        let item = sim.bag_items.get_mut(&(0, 1)).unwrap();
        item.hyperlink = Some(link.into());
        item.owned_identity = Some(42);
    }
    sender
        .exec(
            r#"
        A_Admin.OpenMailbox()
        C_Container.PickupContainerItem(0, 1)
        ClickSendMailItemButton(1)
        assert(HasSendMailItem(1))
        for bag = 0, 5 do
            for slot = 1, C_Container.GetContainerNumSlots(bag) do
                A_Admin.AddBagItem(bag, slot, 6948, 1)
            end
        end
        CloseMail()
        assert(not HasSendMailItem(1))
    "#,
        )
        .unwrap();
    {
        let state = sender.state();
        let sim = state.borrow();
        let [pending] = sim.player.canceled_mail_returns.as_slice() else {
            panic!("expected exactly one canceled attachment awaiting space");
        };
        assert_eq!(pending.item.owned_identity, Some(42));
        sim.save_mail_account().unwrap();
    }
    drop(sender);

    let sender = login(root, "Supplier");
    sender
        .exec("A_Admin.OpenMailbox(); A_Admin.RemoveBagItem(0, 2); A_Admin.OpenMailbox()")
        .unwrap();
    let state = sender.state();
    let sim = state.borrow();
    assert!(sim.player.canceled_mail_returns.is_empty());
    assert_eq!(sim.bag_items[&(0, 1)].item_id, 6948);
    let item = &sim.bag_items[&(0, 2)];
    assert_eq!(item.item_id, 159);
    assert_eq!(item.stack_count, 2);
    assert_eq!(item.hyperlink.as_deref(), Some(link));
    assert_eq!(item.owned_identity, None);
}

#[test]
fn legacy_inbox_without_copy_fields_preserves_its_contents() {
    let temp = tempfile::tempdir().unwrap();
    let root = temp.path();
    let env = login(root, "Tailor");
    env.exec("A_Admin.ClearInbox(); A_Admin.AddMail('Supplier', 'Legacy', 'Stored body', 12)")
        .unwrap();
    env.state().borrow().save_mail_account().unwrap();
    drop(env);

    let path = root.join("forever-mail.json");
    let mut store: serde_json::Value =
        serde_json::from_slice(&std::fs::read(&path).unwrap()).unwrap();
    let key = super::character_key("Tailor", "Home Realm");
    let letter = store["characters"][key.as_str()]["inbox"][0]
        .as_object_mut()
        .unwrap();
    assert!(letter.remove("text_copy_eligible").is_some());
    assert!(letter.remove("text_copied").is_some());
    std::fs::write(&path, serde_json::to_vec(&store).unwrap()).unwrap();

    login(root, "Tailor")
        .exec(
            r#"
        assert(GetInboxNumItems() == 1)
        local _, _, sender, subject, money = GetInboxHeaderInfo(1)
        assert(sender == 'Supplier' and subject == 'Legacy' and money == 12)
        assert(GetInboxText(1) == 'Stored body' and not select(4, GetInboxText(1)))
        assert(not select(11, GetInboxHeaderInfo(1)))
    "#,
        )
        .unwrap();
}

#[test]
fn copied_letter_remains_readable_after_account_relogin() {
    let temp = tempfile::tempdir().unwrap();
    let root = temp.path();
    let env = login(root, "Tailor");
    env.exec(
        r#"
        A_Admin.ClearInbox()
        A_Admin.ClearBags()
        A_Admin.AddMail('Supplier', 'Survey', 'Check the west tower.')
        TakeInboxTextItem(1)
        assert(select(11, GetInboxHeaderInfo(1)) and C_Item.GetItemCount(8383) == 1)
    "#,
    )
    .unwrap();
    env.state().borrow().save_mail_account().unwrap();
    drop(env);

    login(root, "Tailor")
        .exec(
            r#"
        assert(select(11, GetInboxHeaderInfo(1)) and not select(4, GetInboxText(1)))
        assert(C_Container.GetContainerItemID(0, 1) == 8383)
        TakeInboxTextItem(1)
        assert(C_Item.GetItemCount(8383) == 1)
        C_Container.UseContainerItem(0, 1)
        assert(ItemTextGetItem() == 'Survey')
        assert(ItemTextGetCreator() == 'Supplier')
        assert(ItemTextGetText() == 'Check the west tower.')
    "#,
        )
        .unwrap();
}

#[test]
fn active_login_and_other_account_cannot_replace_the_store() {
    let temp = tempfile::tempdir().unwrap();
    let root = temp.path();
    let active = login(root, "Tailor");
    let other = WowLuaEnv::with_session_wtf_path(root.to_owned()).unwrap();
    let config = WtfConfig::new(root, "Fixtures", "Home Realm", "Other");
    assert!(
        other
            .state()
            .borrow_mut()
            .open_mail_account(&config)
            .is_err()
    );
    let path = root.join("forever-mail.json");
    let original = std::fs::read(&path).unwrap();
    drop(active);
    let other_account = WtfConfig::new(root, "Another", "Home Realm", "Tailor");
    assert!(
        other
            .state()
            .borrow_mut()
            .open_mail_account(&other_account)
            .is_err()
    );
    assert_eq!(std::fs::read(&path).unwrap(), original);
}

#[test]
fn realm_qualified_recipients_preserve_surnames_and_dashed_realms() {
    let temp = tempfile::tempdir().unwrap();
    let realm = "Azjol-Nerub";
    let root = temp.path();
    drop(login_on_realm(root, "Tora", realm));
    drop(login_on_realm(root, "Tora-Stone", realm));
    let sender = login_on_realm(root, "Sender", realm);
    {
        let sim = sender.state().borrow();
        let account = sim.mail_account.as_ref().unwrap();
        assert_eq!(
            account.recipient("Tora-Azjol-Nerub"),
            Some(super::character_key("Tora", realm))
        );
        assert_eq!(
            account.recipient("tora-stone-Azjol-Nerub"),
            Some(super::character_key("Tora-Stone", realm))
        );
        assert_eq!(account.recipient("Tora-Stone-Elsewhere"), None);
    }
    drop(sender);
    drop(login_on_realm(root, "Tora-Azjol-Nerub", realm));
    let sender = login_on_realm(root, "Sender", realm);
    let sim = sender.state().borrow();
    assert_eq!(
        sim.mail_account
            .as_ref()
            .unwrap()
            .recipient("Tora-Azjol-Nerub"),
        Some(super::character_key("Tora-Azjol-Nerub", realm))
    );
}

#[test]
fn disabled_cod_preserves_the_draft_and_enabled_cod_settles_once() {
    let dir = tempfile::tempdir().unwrap();
    let recipient = login(dir.path(), "Tailor");
    recipient
        .exec("A_Admin.ClearInbox(); A_Admin.ClearBags(); A_Admin.SetMoney(50)")
        .unwrap();
    recipient.state().borrow().save_mail_account().unwrap();
    let recipient_guid: String = recipient.eval("return UnitGUID('player')").unwrap();
    drop(recipient);
    let sender = login(dir.path(), "Supplier");
    let sender_guid: String = sender.eval("return UnitGUID('player')").unwrap();
    assert_ne!(recipient_guid, sender_guid);
    sender
        .exec(
            r#"
        assert(UnitTokenFromGUID(UnitGUID('player')) == 'player')
        assert(select(6, GetPlayerInfoByGUID(UnitGUID('player'))) == 'Supplier')
        assert(UnitNameFromGUID(UnitGUID('player')) == 'Supplier')
        A_Admin.ClearInbox()
        A_Admin.ClearBags()
        A_Admin.SetMoney(100)
        A_Admin.AddBagItem(0, 1, 2589, 20)
        C_Container.SplitContainerItem(0, 1, 2)
        ClickSendMailItemButton(1)
        SetSendMailCOD(40)
        A_Admin.SetMailCODEnabled(false)
        assert(not C_Mail.IsCODEnabled())
        SendMail('Tailor', 'COD cloth', '')
        A_Admin.AdvanceTime(0)
        assert(GetMoney() == 100 and select(4, GetSendMailItem(1)) == 2)
        A_Admin.SetMailCODEnabled(true)
        assert(C_Mail.IsCODEnabled())
        SendMail('Tailor', 'COD cloth', '')
        A_Admin.AdvanceTime(0)
        assert(GetMoney() == 70 and not HasSendMailItem(1))
    "#,
        )
        .unwrap();
    drop(sender);
    let recipient = login(dir.path(), "Tailor");
    assert_eq!(
        recipient
            .eval::<String>("return UnitGUID('player')")
            .unwrap(),
        recipient_guid
    );
    recipient
        .exec(
            r#"
        assert(GetInboxNumItems() == 1 and select(6, GetInboxHeaderInfo(1)) == 40)
        TakeInboxItem(1,1)
        TakeInboxItem(1,1)
        A_Admin.AdvanceTime(0)
        assert(GetMoney() == 10 and C_Item.GetItemCount(2589) == 2)
    "#,
        )
        .unwrap();
    drop(recipient);
    let sender = login(dir.path(), "Supplier");
    assert_eq!(
        sender.eval::<String>("return UnitGUID('player')").unwrap(),
        sender_guid
    );
    sender
        .exec(
            r#"
        assert(GetInboxNumItems() == 1 and select(5, GetInboxHeaderInfo(1)) == 40)
        TakeInboxMoney(1)
        A_Admin.AdvanceTime(0)
        TakeInboxMoney(1)
        A_Admin.AdvanceTime(0)
        assert(GetMoney() == 110 and C_Item.GetItemCount(2589) == 18)
    "#,
        )
        .unwrap();
}
