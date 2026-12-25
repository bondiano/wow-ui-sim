//! Buyer requests against the active Forever market and their mail settlement.

use super::{
    MAX_EXACT_LUA_INTEGER, Offer, Price,
    search::{SearchChanges, offers_changed},
};
use crate::c_api::item_spell::item_link_for_id;
use crate::lua_api::globals::state_backed_queries::dispatch_event_now;
use crate::lua_api::methods::{borrow_state, borrow_state_mut};
use crate::lua_api::state::{ItemSearchKey, SimState};
use crate::lua_api::state_types::{
    AuctionMailInvoice, AuctionMailInvoiceKind, MailAttachment, MailMessage,
};
use crate::lua_api::timer_layout::defer_rust_event;
use crate::lua_bridge::stack_val;
use rilua::{LuaResult, Val, runtime_error, vm::state::LuaState};
use std::collections::BTreeMap;
use std::time::{Duration, Instant};

const QUOTE_LIFETIME: Duration = Duration::from_secs(15);

#[derive(Debug, Default)]
pub(super) struct Purchases {
    quote: Option<Quote>,
    requests: Vec<Request>,
}

#[derive(Debug)]
struct Quote {
    request: ItemQuantity,
    plan: PurchasePlan,
    expiry: Instant,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct ItemQuantity {
    item_id: u32,
    quantity: u32,
}

#[derive(Debug)]
enum Request {
    Quote(ItemQuantity),
    Confirm {
        request: ItemQuantity,
        quote: Option<Quote>,
    },
    Buyout {
        auction_id: u64,
        amount: u64,
        expected: Result<PurchasePlan, AuctionError>,
    },
}

#[derive(Debug, PartialEq, Eq)]
struct PurchasePlan {
    total: u64,
    fills: Vec<Fill>,
}

#[derive(Debug, PartialEq, Eq)]
struct Fill {
    auction_id: u64,
    item: ReceiptItem,
    seller: Option<String>,
    total: u64,
    quantity: u32,
}

#[derive(Debug, PartialEq, Eq, PartialOrd, Ord)]
struct ReceiptItem {
    key: ItemSearchKey,
    name: String,
    link: String,
    quality: i32,
}

struct Receipt<'a> {
    seller: Option<&'a str>,
    total: u64,
    quantity: u32,
}

// AuctionHouseEnumsDocumentation.lua, Forever 70707.
#[derive(Debug, Clone, Copy)]
#[repr(u8)]
enum AuctionError {
    NotEnoughMoney = 0,
    BidOwn = 3,
    ItemNotAvailable = 25,
}

enum Reply {
    Price { unit: u64, total: u64 },
    PriceUnavailable,
    CommodityPurchased(ItemQuantity, Option<SearchChanges>),
    CommodityFailed,
    ItemPurchased(u64, Option<SearchChanges>),
    ItemFailed(AuctionError),
}

/// Keep closed modeled sessions separate from the legacy fixture-backed auction.
pub(crate) fn uses_model(state: &LuaState) -> LuaResult<bool> {
    Ok(!borrow_state(state)?.forever_auction.markets.is_empty())
}

pub(crate) fn quote_duration_remaining(state: &LuaState) -> LuaResult<Option<f64>> {
    let sim = borrow_state(state)?;
    let house = &sim.forever_auction;
    if house.markets.is_empty() {
        return Ok(None);
    }
    let quote = house
        .session
        .as_ref()
        .and_then(|session| session.purchases.quote.as_ref());
    Ok(Some(quote.map_or(0.0, |quote| {
        quote
            .expiry
            .saturating_duration_since(sim.clock_now())
            .as_secs_f64()
            .ceil()
    })))
}

pub(crate) fn start(state: &mut LuaState) -> LuaResult<u32> {
    let request = read_item_quantity(state)?;
    enqueue(state, Request::Quote(request))
}

pub(crate) fn confirm(state: &mut LuaState) -> LuaResult<u32> {
    let request = read_item_quantity(state)?;
    enqueue(
        state,
        Request::Confirm {
            request,
            quote: None,
        },
    )
}

pub(crate) fn cancel(state: &mut LuaState) -> LuaResult<u32> {
    let mut sim = borrow_state_mut(state)?;
    if let Some(session) = &mut sim.forever_auction.session {
        session.purchases.quote = None;
        session
            .purchases
            .requests
            .retain(|request| matches!(request, Request::Buyout { .. }));
    }
    Ok(0)
}

pub(crate) fn place_bid(state: &mut LuaState) -> LuaResult<u32> {
    let auction_id = read_positive_integer(state, 1, MAX_EXACT_LUA_INTEGER, "auctionID")?;
    let amount = read_positive_integer(state, 2, MAX_EXACT_LUA_INTEGER, "bidAmount")?;
    let expected = {
        let sim = borrow_state(state)?;
        let Some(offers) = sim.forever_auction.active_offers() else {
            return Ok(0);
        };
        plan_buyout(&sim, offers, auction_id, amount)
    };
    enqueue(
        state,
        Request::Buyout {
            auction_id,
            amount,
            expected,
        },
    )
}

fn read_item_quantity(state: &LuaState) -> LuaResult<ItemQuantity> {
    let maximum = i32::MAX as u64;
    Ok(ItemQuantity {
        item_id: read_positive_integer(state, 1, maximum, "itemID")? as u32,
        quantity: read_positive_integer(state, 2, maximum, "quantity")? as u32,
    })
}

fn read_positive_integer(
    state: &LuaState,
    index: i32,
    maximum: u64,
    field: &str,
) -> LuaResult<u64> {
    let value = rilua::table_security::unwrap_secret(state, stack_val(state, index))?;
    if let Val::Num(value) = value
        && (1.0..=maximum as f64).contains(&value)
        && value.fract() == 0.0
    {
        return Ok(value as u64);
    }
    Err(runtime_error(format!("{field} must be a positive integer")))
}

fn enqueue(state: &mut LuaState, mut request: Request) -> LuaResult<u32> {
    let schedule = {
        let sim = borrow_state(state)?;
        let house = &sim.forever_auction;
        if house.session.is_none() {
            return Ok(0);
        }
        !house.purchases_scheduled
    };
    if schedule {
        defer_rust_event(state, publish, "C_AuctionHouse.PurchaseResponse")?;
    }
    let mut sim = borrow_state_mut(state)?;
    let house = &mut sim.forever_auction;
    house.purchases_scheduled = true;
    let session = house
        .session
        .as_mut()
        .expect("purchase enqueue holds the session");
    match &mut request {
        Request::Quote(_) => {
            session.purchases.quote = None;
            session
                .purchases
                .requests
                .retain(|request| !matches!(request, Request::Quote(_)));
        }
        Request::Confirm { quote, .. } => *quote = session.purchases.quote.take(),
        Request::Buyout { .. } => {}
    }
    session.purchases.requests.push(request);
    Ok(0)
}

fn publish(state: &mut LuaState) -> LuaResult<u32> {
    let (session_id, requests) = {
        let mut sim = borrow_state_mut(state)?;
        let house = &mut sim.forever_auction;
        house.purchases_scheduled = false;
        let Some(session) = house.session.as_mut() else {
            return Ok(0);
        };
        (session.id, std::mem::take(&mut session.purchases.requests))
    };
    for request in requests {
        let reply = apply_request(&mut *borrow_state_mut(state)?, session_id, request);
        if let Some(reply) = reply {
            reply.dispatch(state)?;
        }
    }
    Ok(0)
}

fn apply_request(sim: &mut SimState, session_id: u64, request: Request) -> Option<Reply> {
    let now = sim.clock_now();
    let house = &sim.forever_auction;
    let session = house
        .session
        .as_ref()
        .filter(|session| session.id == session_id)?;
    let market_id = session.market_id;
    let offers = &house.markets[&market_id].offers;
    match request {
        Request::Quote(request) => {
            let Some(plan) = plan_commodity(sim, offers, request) else {
                return Some(Reply::PriceUnavailable);
            };
            let Some(expiry) = now.checked_add(QUOTE_LIFETIME) else {
                return Some(Reply::PriceUnavailable);
            };
            let total = plan.total;
            let unit = total.div_ceil(u64::from(request.quantity));
            let session = sim
                .forever_auction
                .session
                .as_mut()
                .expect("quote retains the session");
            session.purchases.quote = Some(Quote {
                request,
                plan,
                expiry,
            });
            Some(Reply::Price { unit, total })
        }
        Request::Confirm { request, quote } => {
            let plan = quote
                .filter(|quote| quote.request == request && now < quote.expiry)
                .map(|quote| quote.plan);
            let Some(plan) =
                plan.filter(|plan| plan_commodity(sim, offers, request).as_ref() == Some(plan))
            else {
                return Some(Reply::CommodityFailed);
            };
            Some(match settle(sim, market_id, &plan) {
                Ok(changes) => Reply::CommodityPurchased(request, changes),
                Err(_) => Reply::CommodityFailed,
            })
        }
        Request::Buyout {
            auction_id,
            amount,
            expected,
        } => {
            let plan = expected.and_then(|expected| {
                let plan = plan_buyout(sim, offers, auction_id, amount)?;
                (plan == expected)
                    .then_some(plan)
                    .ok_or(AuctionError::ItemNotAvailable)
            });
            let result = plan.and_then(|plan| settle(sim, market_id, &plan));
            Some(match result {
                Ok(changes) => Reply::ItemPurchased(auction_id, changes),
                Err(error) => Reply::ItemFailed(error),
            })
        }
    }
}

fn player_owns(offer: &Offer, player: &str) -> bool {
    offer.account_owned
        || offer.owner.as_deref() == Some(player)
        || offer.owner_full_name.as_deref() == Some(player)
}

fn plan_commodity(sim: &SimState, offers: &[Offer], request: ItemQuantity) -> Option<PurchasePlan> {
    let mut lots = Vec::new();
    for offer in offers {
        if let Price::Commodity { unit_price } = offer.price
            && offer.item_id == request.item_id
            && offer.sale_status == 0
            && unit_price > 0
            && !player_owns(offer, &sim.player.name)
        {
            lots.push((unit_price, offer));
        }
    }
    lots.sort_unstable_by_key(|(price, offer)| (*price, offer.auction_id));
    let mut plan = PurchasePlan {
        total: 0,
        fills: Vec::new(),
    };
    let mut remaining = request.quantity;
    for (unit_price, offer) in lots {
        let quantity = remaining.min(offer.quantity);
        let total = unit_price.checked_mul(u64::from(quantity))?;
        plan.total = plan
            .total
            .checked_add(total)
            .filter(|sum| *sum <= MAX_EXACT_LUA_INTEGER)?;
        plan.fills.push(Fill::new(sim, offer, quantity, total)?);
        remaining -= quantity;
        if remaining == 0 {
            return Some(plan);
        }
    }
    None
}

fn plan_buyout(
    sim: &SimState,
    offers: &[Offer],
    auction_id: u64,
    amount: u64,
) -> Result<PurchasePlan, AuctionError> {
    let offer = offers
        .iter()
        .find(|offer| offer.auction_id == auction_id && offer.sale_status == 0)
        .ok_or(AuctionError::ItemNotAvailable)?;
    if player_owns(offer, &sim.player.name) {
        return Err(AuctionError::BidOwn);
    }
    if !matches!(offer.price, Price::Item { buyout: Some(buyout), .. } if buyout == amount) {
        return Err(AuctionError::ItemNotAvailable);
    }
    let fill =
        Fill::new(sim, offer, offer.quantity, amount).ok_or(AuctionError::ItemNotAvailable)?;
    Ok(PurchasePlan {
        total: amount,
        fills: vec![fill],
    })
}

impl Fill {
    fn new(sim: &SimState, offer: &Offer, quantity: u32, total: u64) -> Option<Self> {
        let catalog = sim.item_info(offer.item_id);
        let name = offer
            .name
            .as_deref()
            .or_else(|| catalog.map(|item| item.name))?;
        let link = offer.item_link.clone().or_else(|| {
            let catalog = catalog?;
            if offer.item_suffix != 0
                || offer.battle_pet_species_id != 0
                || (offer.item_level != 0 && offer.item_level != catalog.item_level as i32)
            {
                return None;
            }
            item_link_for_id(sim, offer.item_id)
        })?;
        Some(Self {
            auction_id: offer.auction_id,
            item: ReceiptItem {
                key: offer.item_key(),
                name: name.into(),
                link,
                quality: offer.quality,
            },
            seller: offer
                .owner_full_name
                .clone()
                .or_else(|| offer.owner.clone()),
            total,
            quantity,
        })
    }
}

fn settle(
    sim: &mut SimState,
    market_id: u32,
    plan: &PurchasePlan,
) -> Result<Option<SearchChanges>, AuctionError> {
    let total = i64::try_from(plan.total).map_err(|_| AuctionError::ItemNotAvailable)?;
    let item_id = plan
        .fills
        .first()
        .ok_or(AuctionError::ItemNotAvailable)?
        .item
        .key
        .0 as u32;
    if sim.player.money < total {
        return Err(AuctionError::NotEnoughMoney);
    }
    let receipts = build_receipts(&plan.fills);
    let fills: BTreeMap<_, _> = plan
        .fills
        .iter()
        .map(|fill| (fill.auction_id, fill.quantity))
        .collect();
    let market = sim
        .forever_auction
        .markets
        .get_mut(&market_id)
        .expect("purchase retains the market");
    market.offers.retain_mut(|offer| {
        if let Some(quantity) = fills.get(&offer.auction_id) {
            offer.quantity -= quantity;
        }
        offer.quantity > 0
    });
    sim.player.money -= total;
    for receipt in receipts {
        sim.player.deliver_inbox_mail(receipt);
    }
    Ok(offers_changed(sim, market_id, item_id))
}

fn build_receipts(fills: &[Fill]) -> Vec<MailMessage> {
    let mut receipts = BTreeMap::<&ReceiptItem, Receipt<'_>>::new();
    // Each exact item variant gets an attachment with its own paid amount.
    for fill in fills {
        let seller = fill.seller.as_deref();
        let receipt = receipts.entry(&fill.item).or_insert(Receipt {
            seller,
            total: 0,
            quantity: 0,
        });
        if receipt.seller != seller {
            receipt.seller = None;
        }
        receipt.total += fill.total;
        receipt.quantity += fill.quantity;
    }
    receipts
        .into_iter()
        .map(|(item, receipt)| {
            let mut mail = MailMessage::new(
                "Auction House".into(),
                format!("Auction won: {}", item.name),
                String::new(),
                0,
                vec![MailAttachment {
                    item_id: item.key.0 as u32,
                    count: receipt.quantity as i32,
                    quality: item.quality,
                    hyperlink: Some(item.link.clone()),
                    owned_item: None,
                }],
            );
            mail.can_reply = false;
            mail.invoice = Some(AuctionMailInvoice {
                kind: AuctionMailInvoiceKind::Buyer,
                item_name: item.name.clone(),
                player_name: receipt.seller.map(str::to_owned),
                bid: receipt.total,
                buyout: receipt.total,
                deposit: 0,
                consignment: 0,
                money_delay: 0,
                eta_hour: 0,
                eta_minute: 0,
                count: receipt.quantity,
                commerce_auction: false,
            });
            mail
        })
        .collect()
}

impl Reply {
    fn dispatch(self, state: &mut LuaState) -> LuaResult<()> {
        match self {
            Self::Price { unit, total } => dispatch_event_now(
                state,
                "COMMODITY_PRICE_UPDATED",
                &[Val::Num(unit as f64), Val::Num(total as f64)],
            ),
            Self::PriceUnavailable => dispatch_event_now(state, "COMMODITY_PRICE_UNAVAILABLE", &[]),
            Self::CommodityFailed => dispatch_event_now(state, "COMMODITY_PURCHASE_FAILED", &[]),
            Self::CommodityPurchased(request, changes) => {
                dispatch_event_now(state, "PLAYER_MONEY", &[])?;
                dispatch_event_now(state, "COMMODITY_PURCHASE_SUCCEEDED", &[])?;
                dispatch_event_now(
                    state,
                    "COMMODITY_PURCHASED",
                    &[
                        Val::Num(f64::from(request.item_id)),
                        Val::Num(f64::from(request.quantity)),
                    ],
                )?;
                notify_purchase_delivery(state, changes)
            }
            Self::ItemPurchased(auction_id, changes) => {
                dispatch_event_now(state, "PLAYER_MONEY", &[])?;
                dispatch_event_now(
                    state,
                    "AUCTION_HOUSE_PURCHASE_COMPLETED",
                    &[Val::Num(auction_id as f64)],
                )?;
                notify_purchase_delivery(state, changes)
            }
            Self::ItemFailed(error) => dispatch_event_now(
                state,
                "AUCTION_HOUSE_SHOW_ERROR",
                &[Val::Num(f64::from(error as u8))],
            ),
        }
    }
}

fn notify_purchase_delivery(state: &mut LuaState, changes: Option<SearchChanges>) -> LuaResult<()> {
    dispatch_event_now(state, "MAIL_INBOX_UPDATE", &[])?;
    if let Some(changes) = changes {
        changes.notify(state)?;
    }
    Ok(())
}

#[cfg(test)]
#[path = "purchase_tests.rs"]
mod tests;
