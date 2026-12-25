use super::search::{self, SearchChanges};
use super::{AuctionHouse, MAX_EXACT_LUA_INTEGER, Offer, Price};
use crate::c_api::item_location::ItemSlot;
use crate::c_api::item_spell::item_equip::is_locked_at;
use crate::c_api::item_spell::item_link_for_id;
use crate::lua_api::globals::state_backed_queries::dispatch_event_now;
use crate::lua_api::methods::{borrow_state, borrow_state_mut, table_get, val_to_string};
use crate::lua_api::state::{BagItem, OwnedAuction, SimState};
use crate::lua_api::state_types::{
    AuctionMailInvoice, AuctionMailInvoiceKind, MailAttachment, MailMessage,
};
use crate::lua_api::timer_layout::{defer_rust_event, defer_rust_event_at};
use crate::lua_bridge::{FromStack, TableBuilder, stack_val};
use rilua::{LuaApiMut, LuaResult, Val, runtime_error, vm::state::LuaState};
use serde::Deserialize;
use std::collections::BTreeSet;
use std::time::{Duration, Instant};

#[derive(Debug, Default)]
pub(super) struct Sales {
    pending_post: Option<(u32, Post)>,
    delivery: Vec<Delivery>,
    next_id: i32,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(super) struct Rules {
    sender: String,
    duration_seconds: [u32; 3],
    confirmation_required: bool,
    deposits: Vec<DepositQuote>,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct DepositQuote {
    item_id: u32,
    commodity: bool,
    duration: u8,
    quantity: u32,
    copper: u64,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum PostKind {
    Commodity,
    Item,
}

#[derive(Debug, Clone, PartialEq, Eq)]
struct PostArgs {
    location: (i32, i32),
    duration: u8,
    quantity: u32,
    price: Price,
}

#[derive(Debug)]
pub(super) struct Post {
    args: PostArgs,
    item_id: u32,
    hyperlink: Option<String>,
    deposit_total: u64,
    duration: Duration,
}

#[derive(Debug)]
pub(super) struct Escrow {
    deposit_remaining: u64,
    expires_at: Instant,
}

#[derive(Debug)]
struct Delivery {
    at: Instant,
    pending_letter: u64,
    letter: MailMessage,
}

pub(crate) fn resume_after_ui_reload(state: &mut LuaState) -> LuaResult<()> {
    let (post_pending, expiry_deadlines, payout_deadlines) = {
        let sim = borrow_state(state)?;
        let house = &sim.forever_auction;
        let expiries = house
            .markets
            .values()
            .flat_map(|market| market.escrow.values().map(|escrow| escrow.expires_at))
            .collect::<BTreeSet<_>>();
        let deliveries = house
            .sales
            .delivery
            .iter()
            .map(|delivery| delivery.at)
            .collect::<BTreeSet<_>>();
        (house.sales.pending_post.is_some(), expiries, deliveries)
    };
    if post_pending {
        defer_rust_event(state, commit_post, "C_AuctionHouse.PostResponse")?;
    }
    for deadline in expiry_deadlines {
        defer_rust_event_at(
            state,
            expire_auctions,
            "C_AuctionHouse.ListingExpiry",
            deadline,
        )?;
    }
    for deadline in payout_deadlines {
        defer_rust_event_at(
            state,
            publish_deliveries,
            "C_AuctionHouse.SellerPayout",
            deadline,
        )?;
    }
    Ok(())
}

pub(super) fn register_admin(builder: TableBuilder) -> LuaResult<TableBuilder> {
    builder
        .set_function("SetAuctionMarketPolicy", set_policy)?
        .set_function("CompleteAuctionSale", complete_sale)
}

fn set_policy(state: &mut LuaState) -> LuaResult<u32> {
    let market_id = u32::from_stack(state, 1)?;
    let input = String::from_stack(state, 2)?;
    let rules: Rules = serde_json::from_str(&input)
        .map_err(|error| runtime_error(format!("SetAuctionMarketPolicy: {error}")))?;
    let mut keys = BTreeSet::new();
    if rules.sender.is_empty()
        || rules.duration_seconds.contains(&0)
        || rules.deposits.iter().any(|entry| {
            entry.item_id == 0
                || !(1..=3).contains(&entry.duration)
                || entry.quantity == 0
                || entry.copper > MAX_EXACT_LUA_INTEGER
                || !keys.insert((
                    entry.item_id,
                    entry.commodity,
                    entry.duration,
                    entry.quantity,
                ))
        })
    {
        return Err(runtime_error(
            "SetAuctionMarketPolicy: invalid or duplicate policy record",
        ));
    }
    let mut sim = borrow_state_mut(state)?;
    let market = sim
        .forever_auction
        .markets
        .get_mut(&market_id)
        .ok_or_else(|| runtime_error("SetAuctionMarketPolicy: unknown market"))?;
    market.rules = Some(rules);
    Ok(0)
}

impl Rules {
    fn deposit(&self, item_id: u32, kind: PostKind, duration: u8, quantity: u32) -> Option<u64> {
        let commodity = kind == PostKind::Commodity;
        if let Some(exact) = self.deposits.iter().find(|row| {
            row.item_id == item_id
                && row.commodity == commodity
                && row.duration == duration
                && row.quantity == quantity
        }) {
            return Some(exact.copper);
        }
        if commodity {
            return None;
        }
        self.deposits
            .iter()
            .find(|row| {
                row.item_id == item_id
                    && !row.commodity
                    && row.duration == duration
                    && row.quantity == 1
            })
            .and_then(|row| row.copper.checked_mul(u64::from(quantity)))
            .filter(|&amount| amount <= MAX_EXACT_LUA_INTEGER)
    }
}

pub(crate) fn deposit(
    state: &LuaState,
    item_id: u32,
    kind: PostKind,
    duration: i32,
    quantity: i32,
) -> LuaResult<Option<u64>> {
    let sim = borrow_state(state)?;
    let deposit = (|| {
        let market = sim.forever_auction.active_market()?;
        market.rules.as_ref()?.deposit(
            item_id,
            kind,
            u8::try_from(duration).ok()?,
            u32::try_from(quantity).ok()?,
        )
    })();
    Ok(deposit)
}

fn read_post_args(state: &mut LuaState, kind: PostKind) -> LuaResult<Option<PostArgs>> {
    let location = stack_val(state, 1);
    if !matches!(location, Val::Table(_)) {
        return Ok(None);
    }
    let bag = exact_integer(table_get(state, location, "bagID"));
    let slot = exact_integer(table_get(state, location, "slotIndex"));
    let duration = exact_integer(stack_val(state, 2)).filter(|n| (1..=3).contains(n));
    let quantity = exact_integer(stack_val(state, 3)).filter(|n| (1..=i32::MAX as u64).contains(n));
    let (Some(bag), Some(slot), Some(duration), Some(quantity)) = (bag, slot, duration, quantity)
    else {
        return Ok(None);
    };
    let Ok(bag) = i32::try_from(bag) else {
        return Ok(None);
    };
    let Ok(slot) = i32::try_from(slot) else {
        return Ok(None);
    };
    let price = match kind {
        PostKind::Commodity => {
            let Some(unit_price) = exact_integer(stack_val(state, 4)).filter(|&n| n > 0) else {
                return Ok(None);
            };
            if unit_price
                .checked_mul(quantity)
                .is_none_or(|amount| amount > MAX_EXACT_LUA_INTEGER)
            {
                return Ok(None);
            }
            Price::Commodity { unit_price }
        }
        PostKind::Item => {
            let Some(min_bid) = optional_price(stack_val(state, 4)) else {
                return Ok(None);
            };
            let Some(buyout) = optional_price(stack_val(state, 5)) else {
                return Ok(None);
            };
            if min_bid == 0 && buyout == 0 || buyout > 0 && min_bid > buyout {
                return Ok(None);
            }
            Price::Item {
                min_bid,
                buyout: (buyout > 0).then_some(buyout),
            }
        }
    };
    Ok(Some(PostArgs {
        location: (bag, slot),
        duration: duration as u8,
        quantity: quantity as u32,
        price,
    }))
}

fn exact_integer(value: Val) -> Option<u64> {
    match value {
        Val::Num(n) if (0.0..=MAX_EXACT_LUA_INTEGER as f64).contains(&n) && n.fract() == 0.0 => {
            Some(n as u64)
        }
        _ => None,
    }
}

fn optional_price(value: Val) -> Option<u64> {
    if matches!(value, Val::Nil) {
        Some(0)
    } else {
        exact_integer(value)
    }
}

pub(crate) fn request_post(state: &mut LuaState, kind: PostKind) -> LuaResult<u32> {
    let request = read_post_args(state, kind)?;
    let prepared = {
        let sim = borrow_state(state)?;
        request.and_then(|request| prepare_post(&sim, kind, request))
    };
    let Some((market_id, post, confirmation)) = prepared else {
        reject_post(state)?;
        state.push(Val::Bool(false));
        return Ok(1);
    };
    if confirmation {
        if let Some(session) = borrow_state_mut(state)?.forever_auction.session.as_mut() {
            session.pending_confirmation = Some(post);
        }
    } else {
        enqueue_post(state, market_id, post)?;
    }
    state.push(Val::Bool(confirmation));
    Ok(1)
}

fn prepare_post(sim: &SimState, kind: PostKind, args: PostArgs) -> Option<(u32, Post, bool)> {
    let house = &sim.forever_auction;
    if house.sales.pending_post.is_some() {
        return None;
    }
    let session = house.session.as_ref()?;
    let market = house.active_market()?;
    let rules = market.rules.as_ref()?;
    let item = sim.bag_items.get(&args.location)?;
    let catalog = sim.item_info(item.item_id)?;
    if matches!(catalog.bonding, 1 | 4) {
        return None;
    }
    if house
        .is_commodity(item.item_id)
        .is_some_and(|value| value != (kind == PostKind::Commodity))
    {
        return None;
    }
    let deposit_total = rules.deposit(item.item_id, kind, args.duration, args.quantity)?;
    if u64::try_from(sim.player.money).ok()? < deposit_total
        || deposit_total > MAX_EXACT_LUA_INTEGER
    {
        return None;
    }
    stock_debits(sim, &args, item.item_id, item.hyperlink.as_deref())?;
    let duration = Duration::from_secs(u64::from(
        rules.duration_seconds[usize::from(args.duration - 1)],
    ));
    Some((
        session.market_id,
        Post {
            args,
            item_id: item.item_id,
            hyperlink: item.hyperlink.clone(),
            deposit_total,
            duration,
        },
        rules.confirmation_required,
    ))
}

pub(crate) fn confirm_post(state: &mut LuaState, kind: PostKind) -> LuaResult<u32> {
    let args = read_post_args(state, kind)?;
    let pending = {
        let mut sim = borrow_state_mut(state)?;
        let house = &mut sim.forever_auction;
        if house.sales.pending_post.is_some() {
            return Ok(0);
        }
        house.session.as_mut().and_then(|session| {
            session
                .pending_confirmation
                .take()
                .map(|post| (session.market_id, post))
        })
    };
    if let Some((market, post)) = pending {
        if args.as_ref() == Some(&post.args) {
            enqueue_post(state, market, post)?
        } else {
            reject_post(state)?
        }
    }
    Ok(0)
}

pub(crate) fn cancel_confirmation(state: &LuaState) -> LuaResult<()> {
    if let Some(session) = borrow_state_mut(state)?.forever_auction.session.as_mut() {
        session.pending_confirmation = None;
    }
    Ok(())
}

fn enqueue_post(state: &mut LuaState, market: u32, post: Post) -> LuaResult<()> {
    defer_rust_event(state, commit_post, "C_AuctionHouse.PostResponse")?;
    borrow_state_mut(state)?.forever_auction.sales.pending_post = Some((market, post));
    Ok(())
}

fn reject_post(state: &mut LuaState) -> LuaResult<()> {
    defer_rust_event(state, post_error, "C_AuctionHouse.PostError")?;
    Ok(())
}

fn post_error(state: &mut LuaState) -> LuaResult<u32> {
    dispatch_event_now(state, "AUCTION_HOUSE_POST_ERROR", &[])?;
    Ok(0)
}

fn stock_debits(
    sim: &SimState,
    args: &PostArgs,
    item_id: u32,
    hyperlink: Option<&str>,
) -> Option<Vec<((i32, i32), i32)>> {
    let matches = |slot: (i32, i32), item: &BagItem| {
        (0..=4).contains(&slot.0)
            && slot.1 >= 1
            && slot.1 <= sim.bag_num_slots(slot.0)
            && item.item_id == item_id
            && item.hyperlink.as_deref() == hyperlink
            && item.stack_count > 0
            && !is_locked_at(sim, ItemSlot::Bag(slot.0, slot.1))
    };
    let origin = sim
        .bag_items
        .get(&args.location)
        .filter(|item| matches(args.location, item))?;
    let mut remaining = args.quantity as i32;
    let origin_count = origin.stack_count.min(remaining);
    let mut debits = vec![(args.location, origin_count)];
    remaining -= origin_count;
    if remaining != 0 {
        let mut other_stacks: Vec<_> = sim
            .bag_items
            .iter()
            .filter(|&(slot, item)| *slot != args.location && matches(*slot, item))
            .collect();
        other_stacks.sort_by_key(|&(slot, _)| *slot);
        for (&slot, item) in other_stacks {
            let count = item.stack_count.min(remaining);
            debits.push((slot, count));
            remaining -= count;
            if remaining == 0 {
                break;
            }
        }
    }
    (remaining == 0).then_some(debits)
}

fn commit_post(state: &mut LuaState) -> LuaResult<u32> {
    let pending = borrow_state_mut(state)?
        .forever_auction
        .sales
        .pending_post
        .take();
    let Some((market_id, post)) = pending else {
        return Ok(0);
    };
    let expires_at = borrow_state(state)?.clock_now() + post.duration;
    defer_rust_event_at(
        state,
        expire_auctions,
        "C_AuctionHouse.ListingExpiry",
        expires_at,
    )?;
    let committed = apply_post(&mut *borrow_state_mut(state)?, market_id, post, expires_at);
    let Some(committed) = committed else {
        return post_error(state);
    };
    for id in committed.auction_ids {
        dispatch_event_now(
            state,
            "AUCTION_HOUSE_AUCTION_CREATED",
            &[Val::Num(f64::from(id))],
        )?;
    }
    for bag in committed.bags {
        dispatch_event_now(state, "BAG_UPDATE", &[Val::Num(f64::from(bag))])?;
    }
    dispatch_event_now(state, "BAG_UPDATE_DELAYED", &[])?;
    if committed.deposit_paid > 0 {
        dispatch_event_now(state, "PLAYER_MONEY", &[])?
    }
    dispatch_event_now(state, "OWNED_AUCTIONS_UPDATED", &[])?;
    if let Some(changes) = committed.search_changes {
        changes.notify(state)?;
    }
    Ok(0)
}

struct PostCommit {
    auction_ids: Vec<i32>,
    bags: BTreeSet<i32>,
    deposit_paid: u64,
    search_changes: Option<SearchChanges>,
}

fn apply_post(
    sim: &mut SimState,
    market_id: u32,
    post: Post,
    expires_at: Instant,
) -> Option<PostCommit> {
    let catalog = sim.item_info(post.item_id)?;
    let debits = stock_debits(sim, &post.args, post.item_id, post.hyperlink.as_deref())?;
    let (lots, quantity) = match post.args.price {
        Price::Commodity { .. } => (1, post.args.quantity),
        Price::Item { .. } => (post.args.quantity, 1),
    };
    let deposit_paid = post.deposit_total;
    let money = u64::try_from(sim.player.money)
        .ok()?
        .checked_sub(deposit_paid)?;
    let auction_ids = post_ids(&sim.forever_auction, market_id, lots)?;
    let link = post
        .hyperlink
        .or_else(|| item_link_for_id(sim, post.item_id));
    let suffix = link.as_deref().and_then(item_suffix).unwrap_or_default();
    let market = sim.forever_auction.markets.get_mut(&market_id)?;
    let owner = sim.player.name.clone();
    let deposit_each = deposit_paid / u64::from(lots);
    let extra_copper = deposit_paid % u64::from(lots);
    for (index, &auction_id) in auction_ids.iter().enumerate() {
        let auction_id = auction_id as u64;
        let deposit_remaining = deposit_each + u64::from((index as u64) < extra_copper);
        market.escrow.insert(
            auction_id,
            Escrow {
                deposit_remaining,
                expires_at,
            },
        );
        market.offers.push(Offer {
            auction_id,
            item_id: post.item_id,
            item_level: i32::from(catalog.item_level),
            item_suffix: suffix,
            battle_pet_species_id: 0,
            item_link: link.clone(),
            name: Some(catalog.name.to_owned()),
            texture: Some(catalog.icon_file_data_id),
            quality: i32::from(catalog.quality),
            usable: None,
            level_type: None,
            quantity,
            price: post.args.price.clone(),
            bid_amount: 0,
            min_increment: 0,
            high_bidder: None,
            bidder_full_name: None,
            owner: Some(owner.clone()),
            owner_full_name: None,
            account_owned: true,
            sale_status: 0,
            has_all_info: Some(true),
            time_left: 4,
            time_left_seconds: post.duration.as_secs() as u32,
        });
    }
    sim.forever_auction.sales.next_id = *auction_ids.last()?;
    sim.player.money = money as i64;
    let mut bags = BTreeSet::new();
    for (slot, count) in debits {
        let stack = sim
            .bag_items
            .get_mut(&slot)
            .expect("auction stock was preflighted");
        stack.stack_count -= count;
        if stack.stack_count == 0 {
            sim.bag_items.remove(&slot);
            sim.new_bag_items.remove(&slot);
        }
        bags.insert(slot.0);
    }
    refresh_owned(sim);
    let search_changes = search::offers_changed(sim, market_id, post.item_id);
    Some(PostCommit {
        auction_ids,
        bags,
        deposit_paid,
        search_changes,
    })
}

fn post_ids(house: &AuctionHouse, market_id: u32, count: u32) -> Option<Vec<i32>> {
    let market = house.markets.get(&market_id)?;
    let taken: BTreeSet<_> = market.offers.iter().map(|offer| offer.auction_id).collect();
    let mut id = house.sales.next_id;
    let mut ids = Vec::new();
    while ids.len() < count as usize {
        id = id.checked_add(1)?;
        if !taken.contains(&(id as u64)) {
            ids.push(id)
        }
    }
    Some(ids)
}

fn item_suffix(link: &str) -> Option<i32> {
    link.split_once("item:")?.1.split(':').nth(6)?.parse().ok()
}

pub(crate) fn refresh_owned(sim: &mut SimState) {
    let now = sim.clock_now();
    if let Some(market) = sim.forever_auction.active_market() {
        sim.auction_owned = market
            .offers
            .iter()
            .filter_map(|offer| {
                let escrow = market.escrow.get(&offer.auction_id)?;
                let seconds = escrow.expires_at.saturating_duration_since(now).as_secs();
                Some(OwnedAuction {
                    auction_id: offer.auction_id as i32,
                    item_id: offer.item_id as i32,
                    item_level: offer.item_level,
                    quantity: offer.quantity as i32,
                    bid_amount: offer.bid_amount as i64,
                    buyout_amount: offer.buyout().unwrap_or_default() as i64,
                    status: 0,
                    time_left: offer.time_left as i32,
                    time_left_seconds: seconds as i64,
                })
            })
            .collect();
    }
}

pub(crate) fn query_owned(state: &mut LuaState) -> LuaResult<u32> {
    defer_rust_event(state, publish_owned, "C_AuctionHouse.OwnedAuctionsReady")?;
    Ok(0)
}

fn publish_owned(state: &mut LuaState) -> LuaResult<u32> {
    if borrow_state(state)?.forever_auction.is_open() {
        refresh_owned(&mut *borrow_state_mut(state)?);
        dispatch_event_now(state, "OWNED_AUCTIONS_UPDATED", &[])?;
    }
    Ok(0)
}

#[derive(Debug, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(super) struct Sale {
    execution_id: u64,
    quantity: u32,
    gross: u64,
    cut: u64,
    deposit_returned: u64,
    delivery_seconds: u32,
    buyer: Option<String>,
}

fn complete_sale(state: &mut LuaState) -> LuaResult<u32> {
    let market_id = u32::from_stack(state, 1)?;
    let auction_id = exact_integer(stack_val(state, 2))
        .ok_or_else(|| runtime_error("CompleteAuctionSale: invalid auction ID"))?;
    let input = String::from_stack(state, 3)?;
    let sale: Sale = serde_json::from_str(&input)
        .map_err(|error| runtime_error(format!("CompleteAuctionSale: {error}")))?;
    if let Some(repeated) = borrow_state(state)?
        .forever_auction
        .markets
        .get(&market_id)
        .and_then(|market| market.settlements.get(&sale.execution_id))
    {
        return if repeated.0 == auction_id && repeated.1 == sale {
            Ok(0)
        } else {
            Err(runtime_error(
                "CompleteAuctionSale: execution ID reused with different data",
            ))
        };
    }
    let settlement = prepare_sale(&*borrow_state(state)?, market_id, auction_id, &sale)
        .ok_or_else(|| {
            runtime_error("CompleteAuctionSale: invalid settlement or unknown owned auction")
        })?;
    if let Some(at) = settlement.delivery_at {
        defer_rust_event_at(state, publish_deliveries, "C_AuctionHouse.SellerPayout", at)?;
    }
    let subject = localized_subject(
        state,
        "AUCTION_SOLD_MAIL_SUBJECT",
        "Auction successful: %s",
        &settlement.invoice.item_name,
    );
    let search_changes = apply_sale(
        &mut *borrow_state_mut(state)?,
        market_id,
        auction_id,
        sale,
        settlement,
        subject,
    );
    dispatch_event_now(state, "OWNED_AUCTIONS_UPDATED", &[])?;
    dispatch_event_now(state, "MAIL_INBOX_UPDATE", &[])?;
    if let Some(changes) = search_changes {
        changes.notify(state)?;
    }
    Ok(0)
}

struct Settlement {
    sender: String,
    invoice: AuctionMailInvoice,
    payout: u64,
    delivery_at: Option<Instant>,
}

fn prepare_sale(
    sim: &SimState,
    market_id: u32,
    auction_id: u64,
    sale: &Sale,
) -> Option<Settlement> {
    let market = sim.forever_auction.markets.get(&market_id)?;
    let escrow = market.escrow.get(&auction_id)?;
    let offer = market
        .offers
        .iter()
        .find(|offer| offer.auction_id == auction_id)?;
    if !(1..=MAX_EXACT_LUA_INTEGER).contains(&sale.execution_id)
        || sale.quantity == 0
        || sale.quantity > offer.quantity
        || sale.gross == 0
        || sale.gross > MAX_EXACT_LUA_INTEGER
        || sale.cut > sale.gross
        || sale.deposit_returned > escrow.deposit_remaining
        || escrow.expires_at <= sim.clock_now()
    {
        return None;
    }
    let expected_gross = match offer.price {
        Price::Commodity { unit_price } => unit_price.checked_mul(u64::from(sale.quantity))?,
        Price::Item { min_bid, buyout }
            if sale.gross >= min_bid && buyout.is_none_or(|price| sale.gross <= price) =>
        {
            sale.gross
        }
        Price::Item { .. } => return None,
    };
    if expected_gross != sale.gross {
        return None;
    }
    let payout = (sale.gross - sale.cut).checked_add(sale.deposit_returned)?;
    if payout > MAX_EXACT_LUA_INTEGER {
        return None;
    }
    let eta = (sim.clock_elapsed().as_secs() + u64::from(sale.delivery_seconds)) % (24 * 60 * 60);
    Some(Settlement {
        sender: market.rules.as_ref()?.sender.clone(),
        payout,
        delivery_at: (sale.delivery_seconds > 0)
            .then(|| sim.clock_now() + Duration::from_secs(u64::from(sale.delivery_seconds))),
        invoice: AuctionMailInvoice {
            kind: AuctionMailInvoiceKind::Seller,
            item_name: offer.name.clone()?,
            player_name: sale.buyer.clone(),
            bid: sale.gross,
            buyout: if offer.is_commodity() {
                sale.gross
            } else {
                offer.buyout().unwrap_or_default()
            },
            deposit: sale.deposit_returned,
            consignment: sale.cut,
            money_delay: sale.delivery_seconds,
            eta_hour: (eta / 3600) as u8,
            eta_minute: ((eta / 60) % 60) as u8,
            count: sale.quantity,
            commerce_auction: offer.is_commodity(),
        },
    })
}

fn apply_sale(
    sim: &mut SimState,
    market_id: u32,
    auction_id: u64,
    sale: Sale,
    settlement: Settlement,
    subject: String,
) -> Option<SearchChanges> {
    let market = sim
        .forever_auction
        .markets
        .get_mut(&market_id)
        .expect("market validated");
    let remaining = market
        .offers
        .iter_mut()
        .find(|offer| offer.auction_id == auction_id)
        .expect("auction validated");
    let item_id = remaining.item_id;
    remaining.quantity -= settlement.invoice.count;
    if remaining.quantity == 0 {
        market.offers.retain(|offer| offer.auction_id != auction_id);
        market.escrow.remove(&auction_id);
    } else {
        market
            .escrow
            .get_mut(&auction_id)
            .expect("escrow validated")
            .deposit_remaining -= settlement.invoice.deposit;
    }
    market
        .settlements
        .insert(sale.execution_id, (auction_id, sale));
    let mut letter = MailMessage::new(
        settlement.sender,
        subject,
        String::new(),
        settlement.payout,
        Vec::new(),
    );
    letter.can_reply = false;
    letter.invoice = Some(settlement.invoice);
    if let Some(at) = settlement.delivery_at {
        let mut pending = letter.clone();
        pending.money = 0;
        pending.invoice.as_mut().expect("seller invoice").kind =
            AuctionMailInvoiceKind::PendingSeller;
        let pending_letter = sim.player.deliver_inbox_mail(pending);
        sim.forever_auction.sales.delivery.push(Delivery {
            at,
            pending_letter,
            letter,
        });
    } else {
        sim.player.deliver_inbox_mail(letter);
    }
    refresh_owned(sim);
    search::offers_changed(sim, market_id, item_id)
}

fn publish_deliveries(state: &mut LuaState) -> LuaResult<u32> {
    let delivered = {
        let mut sim = borrow_state_mut(state)?;
        let now = sim.clock_now();
        let due: Vec<_> = sim
            .forever_auction
            .sales
            .delivery
            .extract_if(.., |delivery| delivery.at <= now)
            .collect();
        let delivered = !due.is_empty();
        for mut delivery in due {
            if let Some(pending) = sim
                .player
                .inbox
                .iter_mut()
                .find(|mail| mail.id == delivery.pending_letter)
            {
                delivery.letter.id = pending.id;
                *pending = delivery.letter;
            } else {
                sim.player.deliver_inbox_mail(delivery.letter);
            }
        }
        delivered
    };
    if delivered {
        dispatch_event_now(state, "MAIL_INBOX_UPDATE", &[])?
    }
    Ok(0)
}

pub(crate) fn cancel_auction(state: &mut LuaState, auction_id: u64) -> LuaResult<u32> {
    let market = borrow_state(state)?
        .forever_auction
        .session
        .as_ref()
        .map(|session| session.market_id);
    if let Some(market) = market {
        return_goods(state, market, auction_id, ReturnReason::Canceled)?;
    }
    Ok(0)
}

#[derive(Clone, Copy)]
enum ReturnReason {
    Canceled,
    Expired,
}

fn expire_auctions(state: &mut LuaState) -> LuaResult<u32> {
    let expired = {
        let sim = borrow_state(state)?;
        let now = sim.clock_now();
        sim.forever_auction
            .markets
            .iter()
            .flat_map(|(&market, data)| {
                data.escrow
                    .iter()
                    .filter(move |&(_, escrow)| escrow.expires_at <= now)
                    .map(move |(&auction, _)| (market, auction))
            })
            .collect::<Vec<_>>()
    };
    for (market, auction) in expired {
        return_goods(state, market, auction, ReturnReason::Expired)?
    }
    Ok(0)
}

fn return_goods(
    state: &mut LuaState,
    market_id: u32,
    auction_id: u64,
    reason: ReturnReason,
) -> LuaResult<()> {
    let returned = {
        let mut sim = borrow_state_mut(state)?;
        let Some(market) = sim.forever_auction.markets.get_mut(&market_id) else {
            return Ok(());
        };
        let Some(index) = market
            .offers
            .iter()
            .position(|offer| offer.auction_id == auction_id)
        else {
            return Ok(());
        };
        if market.escrow.remove(&auction_id).is_none() {
            return Ok(());
        }
        let sender = market
            .rules
            .as_ref()
            .expect("owned auction has policy")
            .sender
            .clone();
        let offer = market.offers.remove(index);
        refresh_owned(&mut sim);
        let changes = search::offers_changed(&mut sim, market_id, offer.item_id);
        (sender, offer, changes)
    };
    let (sender, offer, changes) = returned;
    let (event, subject_key, fallback) = match reason {
        ReturnReason::Canceled => (
            "AUCTION_CANCELED",
            "AUCTION_REMOVED_MAIL_SUBJECT",
            "Auction cancelled: %s",
        ),
        ReturnReason::Expired => (
            "AUCTION_HOUSE_AUCTIONS_EXPIRED",
            "AUCTION_EXPIRED_MAIL_SUBJECT",
            "Auction expired: %s",
        ),
    };
    let subject = localized_subject(
        state,
        subject_key,
        fallback,
        offer.name.as_deref().unwrap_or(""),
    );
    let mut mail = MailMessage::new(
        sender,
        subject,
        String::new(),
        0,
        vec![MailAttachment {
            item_id: offer.item_id,
            count: offer.quantity as i32,
            quality: offer.quality,
            hyperlink: offer.item_link,
            owned_item: None,
        }],
    );
    mail.can_reply = false;
    borrow_state_mut(state)?.player.deliver_inbox_mail(mail);
    dispatch_event_now(state, event, &[Val::Num(auction_id as f64)])?;
    dispatch_event_now(state, "OWNED_AUCTIONS_UPDATED", &[])?;
    dispatch_event_now(state, "MAIL_INBOX_UPDATE", &[])?;
    if let Some(changes) = changes {
        changes.notify(state)?;
    }
    Ok(())
}

fn localized_subject(state: &mut LuaState, key: &str, fallback: &str, name: &str) -> String {
    let value = LuaApiMut::get_global_val(state, key);
    let template = val_to_string(state, value);
    let template = template.as_deref().unwrap_or(fallback);
    let placeholder = if template.contains("%1$s") {
        "%1$s"
    } else {
        "%s"
    };
    template.replacen(placeholder, name, 1)
}
