//! Rilua A_Admin handlers — Mail.
//!
//! Extracted from rilua_admin_world.rs per the 750-line file cap and to keep
//! each sub-module focused on a single concern. The parent entry
//! point in admin.rs imports these as pub(super) and weaves
//! them into the A_Admin TableBuilder chain.

use super::admin::opt_string_stack;
use crate::lua_api::methods::{borrow_state, borrow_state_mut, table_get};
use crate::lua_api::state_types::{
    AuctionMailInvoice, AuctionMailInvoiceKind, MailAttachment, MailMessage, MailStationery,
    MailStationeryTexture,
};
use crate::lua_bridge::{FromStack, stack_val};
use rilua::vm::state::LuaState;
use rilua::{LuaError, LuaResult, RuntimeError, Val};

fn invalid_stationery(message: &str) -> LuaError {
    LuaError::Runtime(RuntimeError {
        message: format!("SetStationeryCatalog: {message}"),
        level: 1,
        traceback: vec![],
    })
}

fn owned_lua_string(state: &LuaState, value: Val) -> Option<String> {
    let Val::Str(value) = value else { return None };
    state
        .gc
        .string_arena
        .get(value)
        .map(|value| String::from_utf8_lossy(value.data()).into_owned())
}

fn parse_stationery(state: &mut LuaState, entry: Val) -> LuaResult<MailStationery> {
    let name_value = table_get(state, entry, "name");
    let name = owned_lua_string(state, name_value)
        .ok_or_else(|| invalid_stationery("name must be a string"))?;
    let texture = match table_get(state, entry, "texture") {
        Val::Str(value) => MailStationeryTexture::Path(
            owned_lua_string(state, Val::Str(value))
                .ok_or_else(|| invalid_stationery("invalid texture"))?,
        ),
        Val::Num(value) if value.is_finite() && value > 0.0 => MailStationeryTexture::FileId(value),
        _ => {
            return Err(invalid_stationery(
                "texture must be a path or positive file ID",
            ));
        }
    };
    let cost = match table_get(state, entry, "cost") {
        Val::Nil => None,
        Val::Num(value) if value.is_finite() && value >= 0.0 => Some(value),
        _ => return Err(invalid_stationery("cost must be nonnegative or nil")),
    };
    Ok(MailStationery {
        name,
        texture,
        cost,
    })
}

pub(super) fn set_stationery_catalog(state: &mut LuaState) -> LuaResult<u32> {
    let Val::Table(table) = stack_val(state, 1) else {
        return Err(invalid_stationery("expected a catalog table"));
    };
    let entries = state
        .gc
        .tables
        .get(table)
        .ok_or_else(|| invalid_stationery("invalid catalog table"))?
        .array_slice()
        .to_vec();
    let catalog = entries
        .into_iter()
        .map(|entry| parse_stationery(state, entry))
        .collect::<LuaResult<Vec<_>>>()?;
    let mut model = borrow_state_mut(state)?;
    model.player.stationery_catalog = catalog;
    model.player.selected_stationery = None;
    Ok(0)
}

// ── Mail ──────────────────────────────────────────────────────────────────────

fn parse_mail_items(state: &mut LuaState, value: Val) -> Vec<MailAttachment> {
    let Val::Table(items_ref) = value else {
        return Vec::new();
    };
    let Some(entries) = state
        .gc
        .tables
        .get(items_ref)
        .map(|table| table.array_slice().to_vec())
    else {
        return Vec::new();
    };

    entries
        .into_iter()
        .filter_map(|entry| parse_mail_item(state, entry))
        .collect()
}

fn parse_mail_item(state: &mut LuaState, entry: Val) -> Option<MailAttachment> {
    let item_id = match table_get(state, entry, "item_id") {
        Val::Num(value) if value > 0.0 => value as u32,
        _ => return None,
    };
    let count = match table_get(state, entry, "count") {
        Val::Num(value) if value > 0.0 => value as i32,
        _ => 1,
    };
    let quality = match table_get(state, entry, "quality") {
        Val::Num(value) if value >= 0.0 => value as i32,
        _ => borrow_state(state)
            .ok()
            .and_then(|sim| sim.item_info(item_id))
            .map(|item| item.quality as i32)
            .unwrap_or(1),
    };
    let hyperlink = table_get(state, entry, "hyperlink");
    Some(MailAttachment {
        hyperlink: owned_lua_string(state, hyperlink),
        item_id,
        count,
        quality,
        owned_item: None,
    })
}

pub(super) fn add_mail(state: &mut LuaState) -> LuaResult<u32> {
    let sender = opt_string_stack(state, 1, "Unknown");
    let subject = opt_string_stack(state, 2, "No Subject");
    let body = opt_string_stack(state, 3, "");
    let money = match stack_val(state, 4) {
        Val::Num(n) => n as u64,
        _ => 0,
    };
    let items = parse_mail_items(state, stack_val(state, 5));
    let expiry = read_mail_expiry(state)?;
    let (text_copy_eligible, invoice) = match stack_val(state, 7) {
        Val::Nil => (true, None),
        Val::Bool(eligible) => (eligible, None),
        record @ Val::Table(_) => (false, Some(parse_auction_invoice(state, record)?)),
        _ => {
            return Err(invalid_invoice(
                "expected text copy eligibility or an invoice table",
            ));
        }
    };
    let mut mail = MailMessage::new(sender, subject, body, money, items);
    mail.text_copy_eligible = text_copy_eligible && !mail.body.is_empty();
    if let Some(days) = expiry {
        mail.days_left = days;
    }
    if invoice.is_some() {
        mail.can_reply = false;
        mail.invoice = invoice;
    }
    borrow_state_mut(state)?.player.deliver_inbox_mail(mail);
    Ok(0)
}

fn invalid_invoice(message: &str) -> LuaError {
    rilua::runtime_error(format!("A_Admin.AddMail: {message}"))
}

fn parse_auction_invoice(state: &mut LuaState, record: Val) -> LuaResult<AuctionMailInvoice> {
    let kind = table_get(state, record, "kind");
    let kind = match owned_lua_string(state, kind).as_deref() {
        Some("buyer") => AuctionMailInvoiceKind::Buyer,
        Some("seller") => AuctionMailInvoiceKind::Seller,
        Some("seller_temp_invoice") => AuctionMailInvoiceKind::PendingSeller,
        _ => return Err(invalid_invoice("invalid invoice kind")),
    };
    let name = table_get(state, record, "itemName");
    let item_name = owned_lua_string(state, name)
        .filter(|name| !name.is_empty())
        .ok_or_else(|| invalid_invoice("invoice itemName must be a nonempty string"))?;
    let player_name = match table_get(state, record, "playerName") {
        Val::Nil => None,
        name => Some(
            owned_lua_string(state, name)
                .ok_or_else(|| invalid_invoice("invoice playerName must be a string"))?,
        ),
    };
    let commerce_auction = match table_get(state, record, "commerceAuction") {
        Val::Nil => false,
        Val::Bool(value) => value,
        _ => return Err(invalid_invoice("invoice commerceAuction must be a boolean")),
    };
    let count = invoice_integer(state, record, "count")?;
    if count == 0 {
        return Err(invalid_invoice("invoice count must be positive"));
    }
    Ok(AuctionMailInvoice {
        kind,
        item_name,
        player_name,
        bid: invoice_integer(state, record, "bid")?,
        buyout: invoice_integer(state, record, "buyout")?,
        deposit: invoice_integer(state, record, "deposit")?,
        consignment: invoice_integer(state, record, "consignment")?,
        money_delay: invoice_integer(state, record, "moneyDelay")?,
        eta_hour: invoice_integer(state, record, "etaHour")?,
        eta_minute: invoice_integer(state, record, "etaMin")?,
        count,
        commerce_auction,
    })
}

fn invoice_integer<T: TryFrom<u64>>(
    state: &mut LuaState,
    record: Val,
    field: &str,
) -> LuaResult<T> {
    const MAX_EXACT_LUA_INTEGER: f64 = 9_007_199_254_740_991.0;
    let error = || invalid_invoice(&format!("invoice {field} must be a nonnegative integer"));
    let number = match table_get(state, record, field) {
        Val::Nil => 0,
        Val::Num(value)
            if (0.0..=MAX_EXACT_LUA_INTEGER).contains(&value) && value.fract() == 0.0 =>
        {
            value as u64
        }
        _ => return Err(error()),
    };
    T::try_from(number).map_err(|_| error())
}

fn read_mail_expiry(state: &mut LuaState) -> LuaResult<Option<f32>> {
    match stack_val(state, 6) {
        Val::Nil => Ok(None),
        Val::Num(days) if (days as f32).is_finite() && days >= 0.0 => Ok(Some(days as f32)),
        _ => Err(rilua::runtime_error(
            "A_Admin.AddMail: daysLeft must be a nonnegative number",
        )),
    }
}

pub(super) fn clear_inbox(state: &mut LuaState) -> LuaResult<u32> {
    let mut sim = borrow_state_mut(state)?;
    sim.player.inbox.clear();
    sim.player.refresh_pending_mail_senders();
    Ok(0)
}

pub(super) fn set_inbox_count(state: &mut LuaState) -> LuaResult<u32> {
    let count = i32::from_stack(state, 1)?;
    let mut st = borrow_state_mut(state)?;
    st.player.inbox.clear();
    for i in 0..count {
        let sender = format!("Player{}", i + 1);
        let subject = format!("Test Mail #{}", i + 1);
        let body = format!("This is test mail message {}.", i + 1);
        st.player
            .deliver_inbox_mail(MailMessage::new(sender, subject, body, 0, Vec::new()));
    }
    st.player.refresh_pending_mail_senders();
    Ok(0)
}
