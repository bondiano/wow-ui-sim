//! Auctioneer sessions and market snapshots for the Forever auction house.

use super::{c_player_interaction_manager::clear_interaction_type, ensure_namespace};
use crate::lua_api::globals::state_backed_queries::dispatch_event_now;
use crate::lua_api::methods::{
    borrow_state, borrow_state_mut, create_string, create_table_with_fields,
};
use crate::lua_api::state::ItemSearchKey;
use crate::lua_api::timer_layout::defer_rust_event;
use crate::lua_bridge::{FromStack, TableBuilder, table_set_rust_fn_static};
use rilua::vm::state::LuaState;
use rilua::{LuaResult, Val, runtime_error};
use serde::Deserialize;
use std::collections::{BTreeMap, BTreeSet};

pub(crate) mod purchase;
pub(crate) mod sales;
pub(crate) mod search;

/// Ordinal of `Enum.PlayerInteractionType.Auctioneer`.
pub(crate) const AUCTIONEER_INTERACTION: i32 = 21;
const MAX_EXACT_LUA_INTEGER: u64 = (1 << 53) - 1;

#[derive(Debug, Default)]
pub(crate) struct AuctionHouse {
    markets: BTreeMap<u32, Market>,
    session: Option<Session>,
    replication_scheduled: bool,
    search_scheduled: bool,
    purchases_scheduled: bool,
    next_session_id: u64,
    sales: sales::Sales,
}

#[derive(Debug)]
struct Market {
    offers: Vec<Offer>,
    page_size: usize,
    rules: Option<sales::Rules>,
    escrow: BTreeMap<u64, sales::Escrow>,
    settlements: BTreeMap<u64, (u64, sales::Sale)>,
}

#[derive(Debug)]
struct Session {
    id: u64,
    market_id: u32,
    creature_id: u32,
    replication_requested: bool,
    snapshot: Vec<Offer>,
    searches: search::Searches,
    pending_searches: Vec<search::SearchRequest>,
    pending_confirmation: Option<sales::Post>,
    purchases: purchase::Purchases,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(crate) struct Offer {
    auction_id: u64,
    item_id: u32,
    #[serde(default)]
    item_level: i32,
    #[serde(default)]
    item_suffix: i32,
    #[serde(default)]
    battle_pet_species_id: u32,
    item_link: Option<String>,
    name: Option<String>,
    texture: Option<u32>,
    quality: i32,
    usable: Option<bool>,
    level_type: Option<String>,
    quantity: u32,
    price: Price,
    #[serde(default)]
    bid_amount: u64,
    #[serde(default)]
    min_increment: u64,
    high_bidder: Option<String>,
    bidder_full_name: Option<String>,
    owner: Option<String>,
    owner_full_name: Option<String>,
    #[serde(default)]
    account_owned: bool,
    #[serde(default)]
    sale_status: i32,
    has_all_info: Option<bool>,
    #[serde(default)]
    time_left: u32,
    #[serde(default)]
    time_left_seconds: u32,
}

#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[serde(
    tag = "kind",
    rename_all = "camelCase",
    rename_all_fields = "camelCase",
    deny_unknown_fields
)]
enum Price {
    Commodity { unit_price: u64 },
    Item { min_bid: u64, buyout: Option<u64> },
}

impl Offer {
    fn matches_key(&self, (item_id, level, suffix, species): ItemSearchKey) -> bool {
        self.item_id as i32 == item_id
            && (level == 0 || self.item_level == level)
            && (suffix == 0 || self.item_suffix == suffix)
            && (species == 0 || self.battle_pet_species_id as i32 == species)
    }

    fn is_commodity(&self) -> bool {
        matches!(self.price, Price::Commodity { .. })
    }

    fn item_key(&self) -> ItemSearchKey {
        (
            self.item_id as i32,
            self.item_level,
            self.item_suffix,
            self.battle_pet_species_id as i32,
        )
    }

    fn buyout(&self) -> Option<u64> {
        match self.price {
            Price::Commodity { unit_price } => unit_price.checked_mul(u64::from(self.quantity)),
            Price::Item { buyout, .. } => Some(buyout.unwrap_or(0)),
        }
    }

    fn min_bid(&self) -> u64 {
        match self.price {
            Price::Commodity { .. } => 0,
            Price::Item { min_bid, .. } => min_bid,
        }
    }

    fn valid(&self) -> bool {
        self.auction_id > 0
            && self.auction_id <= MAX_EXACT_LUA_INTEGER
            && self.item_id > 0
            && self.item_id <= i32::MAX as u32
            && self.quantity > 0
            && self.quantity <= i32::MAX as u32
            && self.battle_pet_species_id <= i32::MAX as u32
            && self
                .buyout()
                .is_some_and(|price| price <= MAX_EXACT_LUA_INTEGER)
            && self.min_bid() <= MAX_EXACT_LUA_INTEGER
            && self.bid_amount <= MAX_EXACT_LUA_INTEGER
            && self.min_increment <= MAX_EXACT_LUA_INTEGER
    }

    pub(crate) fn push_replication_fields(&self, state: &mut LuaState) -> u32 {
        push_string(state, self.name.as_deref());
        state.push(
            self.texture
                .map_or(Val::Nil, |texture| Val::Num(f64::from(texture))),
        );
        state.push(Val::Num(f64::from(self.quantity)));
        state.push(Val::Num(f64::from(self.quality)));
        state.push(self.usable.map_or(Val::Nil, Val::Bool));
        state.push(Val::Num(f64::from(self.item_level)));
        push_string(state, self.level_type.as_deref());
        state.push(Val::Num(self.min_bid() as f64));
        state.push(Val::Num(self.min_increment as f64));
        state.push(Val::Num(self.buyout().unwrap_or_default() as f64));
        state.push(Val::Num(self.bid_amount as f64));
        push_string(state, self.high_bidder.as_deref());
        push_string(state, self.bidder_full_name.as_deref());
        push_string(state, self.owner.as_deref());
        push_string(state, self.owner_full_name.as_deref());
        state.push(Val::Num(f64::from(self.sale_status)));
        state.push(Val::Num(f64::from(self.item_id)));
        state.push(self.has_all_info.map_or(Val::Nil, Val::Bool));
        18
    }

    pub(crate) fn item_link(&self) -> Option<&str> {
        self.item_link.as_deref()
    }

    pub(crate) fn time_left(&self) -> u32 {
        self.time_left
    }
}

fn push_string(state: &mut LuaState, value: Option<&str>) {
    let value = value.map_or(Val::Nil, |value| create_string(state, value));
    state.push(value);
}

impl AuctionHouse {
    pub(crate) fn auctioneer(&self) -> Option<u32> {
        self.session.as_ref().map(|session| session.creature_id)
    }

    pub(crate) fn close(&mut self) -> bool {
        self.session.take().is_some()
    }

    pub(crate) fn snapshot(&self) -> Option<&[Offer]> {
        self.session
            .as_ref()
            .map(|session| session.snapshot.as_slice())
    }

    fn active_market(&self) -> Option<&Market> {
        let session = self.session.as_ref()?;
        self.markets.get(&session.market_id)
    }

    fn active_offers(&self) -> Option<&[Offer]> {
        self.active_market().map(|market| market.offers.as_slice())
    }

    pub(crate) fn is_commodity(&self, item_id: u32) -> Option<bool> {
        self.active_offers()?
            .iter()
            .find(|offer| offer.item_id == item_id)
            .map(Offer::is_commodity)
    }

    pub(crate) fn is_open(&self) -> bool {
        self.session.is_some()
    }

    pub(crate) fn has_markets(&self) -> bool {
        !self.markets.is_empty()
    }

    pub(crate) fn can_cancel(&self, auction_id: i32) -> bool {
        self.active_market()
            .is_some_and(|market| market.escrow.contains_key(&(auction_id as u64)))
    }
}

pub(crate) fn item_key_info(state: &mut LuaState, key: ItemSearchKey) -> LuaResult<Option<Val>> {
    let offer = borrow_state(state)?
        .forever_auction
        .active_offers()
        .and_then(|offers| offers.iter().find(|offer| offer.matches_key(key)))
        .cloned();
    let Some(offer) = offer else { return Ok(None) };
    let item = crate::items::get_item(offer.item_id);
    let name = offer.name.as_deref().or_else(|| item.map(|item| item.name));
    let name = name.map_or(Val::Nil, |name| create_string(state, name));
    let icon = offer
        .texture
        .or_else(|| item.map(|item| item.icon_file_data_id));
    Ok(Some(create_table_with_fields(
        state,
        &[
            ("itemName", name),
            (
                "iconFileID",
                icon.map_or(Val::Nil, |id| Val::Num(f64::from(id))),
            ),
            ("quality", Val::Num(f64::from(offer.quality))),
            ("isCommodity", Val::Bool(offer.is_commodity())),
        ],
    )))
}

pub(super) fn register(state: &mut LuaState) -> LuaResult<()> {
    let namespace = ensure_namespace(state, "C_AuctionHouse")?;
    table_set_rust_fn_static(state, namespace, "ReplicateItems", replicate_items)
}

pub(crate) fn register_admin(builder: TableBuilder) -> LuaResult<TableBuilder> {
    sales::register_admin(
        builder
            .set_function("SetAuctionMarket", set_market)?
            .set_function("OpenAuctionHouse", open)?,
    )
}

fn set_market(state: &mut LuaState) -> LuaResult<u32> {
    let market_id = u32::from_stack(state, 1)?;
    let input = String::from_stack(state, 2)?;
    let page_size = Option::<u32>::from_stack(state, 3)?.unwrap_or(50) as usize;
    let mut offers: Vec<Offer> = serde_json::from_str(&input)
        .map_err(|error| runtime_error(format!("SetAuctionMarket: {error}")))?;
    let mut ids = BTreeSet::new();
    let mut kinds = BTreeMap::new();
    if market_id == 0
        || page_size == 0
        || offers.iter().any(|offer| {
            !offer.valid()
                || !ids.insert(offer.auction_id)
                || *kinds.entry(offer.item_id).or_insert(offer.is_commodity())
                    != offer.is_commodity()
        })
    {
        return Err(runtime_error(
            "SetAuctionMarket: invalid market or auction record",
        ));
    }
    let mut sim = borrow_state_mut(state)?;
    let markets = &mut sim.forever_auction.markets;
    if let Some(market) = markets.get_mut(&market_id) {
        let owned = market
            .offers
            .iter()
            .filter(|offer| market.escrow.contains_key(&offer.auction_id));
        for offer in owned {
            if ids.contains(&offer.auction_id)
                || kinds
                    .get(&offer.item_id)
                    .is_some_and(|&kind| kind != offer.is_commodity())
            {
                return Err(runtime_error(
                    "SetAuctionMarket: conflicts with a player-owned lot",
                ));
            }
            offers.push(offer.clone());
        }
        market.offers = offers;
        market.page_size = page_size;
    } else {
        markets.insert(
            market_id,
            Market {
                offers,
                page_size,
                rules: None,
                escrow: BTreeMap::new(),
                settlements: BTreeMap::new(),
            },
        );
    }
    Ok(0)
}

fn open(state: &mut LuaState) -> LuaResult<u32> {
    let creature_id = u32::from_stack(state, 1)?;
    let market_id = u32::from_stack(state, 2)?;
    let same_session = {
        let sim = borrow_state(state)?;
        let house = &sim.forever_auction;
        if creature_id == 0 || !house.markets.contains_key(&market_id) {
            return Err(runtime_error(
                "OpenAuctionHouse: auctioneer or market missing",
            ));
        }
        house.session.as_ref().is_some_and(|session| {
            session.creature_id == creature_id && session.market_id == market_id
        })
    };
    if same_session {
        return Ok(0);
    }
    close(state)?;
    let session_id = {
        let mut sim = borrow_state_mut(state)?;
        let session_id = sim.forever_auction.next_session_id;
        sim.forever_auction.next_session_id = session_id.wrapping_add(1);
        sim.forever_auction.session = Some(Session {
            id: session_id,
            market_id,
            creature_id,
            replication_requested: false,
            snapshot: Vec::new(),
            searches: search::Searches::default(),
            pending_searches: Vec::new(),
            pending_confirmation: None,
            purchases: purchase::Purchases::default(),
        });
        sim.auction_item_searches.clear();
        sim.auction_commodity_searches.clear();
        sales::refresh_owned(&mut sim);
        sim.active_player_interactions
            .insert(AUCTIONEER_INTERACTION);
        session_id
    };
    dispatch_event_now(
        state,
        "PLAYER_INTERACTION_MANAGER_FRAME_SHOW",
        &[Val::Num(f64::from(AUCTIONEER_INTERACTION))],
    )?;
    let opened = borrow_state(state)?
        .forever_auction
        .session
        .as_ref()
        .is_some_and(|session| session.id == session_id);
    if opened {
        dispatch_event_now(state, "AUCTION_HOUSE_SHOW", &[])?;
    }
    Ok(0)
}

#[cfg(test)]
mod tests;

pub(crate) fn close(state: &mut LuaState) -> LuaResult<()> {
    clear_interaction_type(state, AUCTIONEER_INTERACTION)
}

fn replicate_items(state: &mut LuaState) -> LuaResult<u32> {
    let schedule = {
        let mut sim = borrow_state_mut(state)?;
        let house = &mut sim.forever_auction;
        let Some(session) = house.session.as_mut() else {
            return Ok(0);
        };
        session.replication_requested = true;
        !house.replication_scheduled
    };
    if schedule {
        defer_rust_event(state, publish_replication, "C_AuctionHouse.ReplicateItems")?;
        borrow_state_mut(state)?
            .forever_auction
            .replication_scheduled = true;
    }
    Ok(0)
}

fn publish_replication(state: &mut LuaState) -> LuaResult<u32> {
    {
        let mut sim = borrow_state_mut(state)?;
        let house = &mut sim.forever_auction;
        house.replication_scheduled = false;
        let Some(session) = house.session.as_mut() else {
            return Ok(0);
        };
        if !std::mem::take(&mut session.replication_requested) {
            return Ok(0);
        }
        session
            .snapshot
            .clone_from(&house.markets[&session.market_id].offers);
    }
    dispatch_event_now(state, "REPLICATE_ITEM_LIST_UPDATE", &[])?;
    Ok(0)
}
