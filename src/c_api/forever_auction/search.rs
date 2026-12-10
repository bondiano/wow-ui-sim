use super::{Offer, Price};
use crate::lua_api::globals::state_backed_queries::dispatch_event_now;
use crate::lua_api::methods::{borrow_state, borrow_state_mut, create_table_with_fields};
use crate::lua_api::state::{
    CommoditySearchResultInfo, CommoditySearchResults, ItemSearchKey, ItemSearchResultInfo,
    ItemSearchResults, SimState,
};
use crate::lua_api::timer_layout::defer_rust_event;
use rilua::{LuaResult, Val, vm::state::LuaState};
use std::collections::BTreeMap;

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub(crate) enum SearchKey {
    Commodity(u32),
    Item(ItemSearchKey),
}

impl SearchKey {
    fn item_id(self) -> u32 {
        match self {
            Self::Commodity(id) => id,
            Self::Item((id, ..)) => id as u32,
        }
    }
}

#[derive(Debug, Clone, Copy)]
pub(crate) struct SearchQuery {
    pub item: ItemSearchKey,
    pub minimum_level: Option<u32>,
    pub maximum_level: Option<u32>,
    pub buyout_order: Option<BuyoutOrder>,
}

#[derive(Debug, Clone, Copy)]
pub(crate) enum BuyoutOrder {
    Ascending,
    Descending,
}

#[derive(Debug)]
pub(crate) enum SearchRequest {
    Start(SearchQuery),
    Refresh(SearchQuery),
    More(SearchKey),
}

#[derive(Debug, Default)]
pub(super) struct Searches {
    results: BTreeMap<SearchKey, SearchPage>,
}

#[derive(Debug)]
pub(super) struct SearchPage {
    query: SearchQuery,
    offers: Vec<Offer>,
    visible_limit: usize,
}

impl SearchPage {
    pub(super) fn offers(&self) -> &[Offer] {
        &self.offers[..self.visible_limit.min(self.offers.len())]
    }

    pub(super) fn full(&self) -> bool {
        self.offers.len() <= self.visible_limit
    }

    fn advance(&mut self, page_size: usize) {
        self.visible_limit = self.visible_limit.saturating_add(page_size);
    }
}

impl Searches {
    pub(super) fn page(&self, key: SearchKey) -> Option<&SearchPage> {
        self.results.get(&key)
    }

    pub(super) fn apply(
        &mut self,
        offers: &[Offer],
        request: SearchRequest,
        page_size: usize,
    ) -> Option<SearchUpdate> {
        let refresh = matches!(&request, SearchRequest::Refresh(_));
        match request {
            SearchRequest::Start(mut query) | SearchRequest::Refresh(mut query) => {
                let key = query.key(offers);
                if refresh {
                    query.buyout_order = self.page(key).and_then(|page| page.query.buyout_order);
                }
                self.results.insert(
                    key,
                    SearchPage {
                        query,
                        offers: query.select(offers, key),
                        visible_limit: page_size,
                    },
                );
                Some(SearchUpdate::Replaced(key))
            }
            SearchRequest::More(key) => {
                let page = self.results.get_mut(&key)?;
                if page.full() {
                    return None;
                }
                page.advance(page_size);
                Some(SearchUpdate::Added(key))
            }
        }
    }
}

#[derive(Debug, Clone, Copy)]
pub(super) enum SearchUpdate {
    Replaced(SearchKey),
    Added(SearchKey),
    Refreshed(SearchKey),
}

impl SearchQuery {
    fn key(self, offers: &[Offer]) -> SearchKey {
        let item_id = self.item.0 as u32;
        let classification = offers
            .iter()
            .find(|offer| offer.item_id == item_id)
            .map(Offer::is_commodity);
        let is_commodity = classification.unwrap_or_else(|| {
            crate::items::get_item(item_id)
                .is_some_and(|item| item.stackable > 1 && item.inventory_type == 0)
        });
        if is_commodity {
            SearchKey::Commodity(item_id)
        } else {
            SearchKey::Item(self.item)
        }
    }

    fn includes(self, offer: &Offer, key: SearchKey) -> bool {
        if offer.sale_status != 0 {
            return false;
        }
        match key {
            SearchKey::Commodity(item_id) => offer.is_commodity() && offer.item_id == item_id,
            SearchKey::Item(key) => {
                if offer.is_commodity() || !offer.matches_key(key) {
                    return false;
                }
                let required_level = crate::items::get_item(offer.item_id)
                    .map_or(0, |item| u32::from(item.required_level));
                self.minimum_level
                    .is_none_or(|level| required_level >= level)
                    && self
                        .maximum_level
                        .is_none_or(|level| required_level <= level)
            }
        }
    }

    fn select(self, offers: &[Offer], key: SearchKey) -> Vec<Offer> {
        let mut selected: Vec<_> = offers
            .iter()
            .filter(|offer| self.includes(offer, key))
            .cloned()
            .collect();
        match (key, self.buyout_order) {
            (SearchKey::Item(_), Some(BuyoutOrder::Ascending)) => {
                selected
                    .sort_by_key(|offer| (offer.buyout().unwrap_or_default(), offer.auction_id));
            }
            (SearchKey::Item(_), Some(BuyoutOrder::Descending)) => {
                selected.sort_by_key(|offer| {
                    (
                        std::cmp::Reverse(offer.buyout().unwrap_or_default()),
                        offer.auction_id,
                    )
                });
            }
            _ => selected.sort_by_key(|offer| (offer.price.sort_key(), offer.auction_id)),
        }
        selected
    }
}

impl Price {
    fn sort_key(&self) -> u64 {
        match *self {
            Self::Commodity { unit_price } => unit_price,
            Self::Item { min_bid, buyout } => buyout.unwrap_or(min_bid),
        }
    }
}

pub(crate) fn enqueue(state: &mut LuaState, request: SearchRequest) -> LuaResult<()> {
    let ready = {
        let mut sim = borrow_state_mut(state)?;
        let Some(session) = sim.forever_auction.session.as_mut() else {
            return Ok(());
        };
        session.pending_searches.push(request);
        sim.auction_throttle_ready
    };
    if ready {
        schedule(state)
    } else {
        dispatch_event_now(state, "AUCTION_HOUSE_THROTTLED_MESSAGE_QUEUED", &[])
    }
}

pub(crate) fn schedule(state: &mut LuaState) -> LuaResult<()> {
    let should_schedule = {
        let sim = borrow_state(state)?;
        !sim.forever_auction.search_scheduled
            && sim.auction_throttle_ready
            && sim
                .forever_auction
                .session
                .as_ref()
                .is_some_and(|session| !session.pending_searches.is_empty())
    };
    if should_schedule {
        defer_rust_event(state, publish, "C_AuctionHouse.SearchResultsReady")?;
        borrow_state_mut(state)?.forever_auction.search_scheduled = true;
    }
    Ok(())
}

pub(crate) fn request_more(state: &mut LuaState, key: SearchKey) -> LuaResult<bool> {
    let complete = borrow_state(state)?
        .forever_auction
        .session
        .as_ref()
        .and_then(|session| session.searches.page(key))
        .is_none_or(SearchPage::full);
    if !complete {
        enqueue(state, SearchRequest::More(key))?;
    }
    Ok(complete)
}

pub(crate) fn has_results(state: &LuaState, key: ItemSearchKey) -> LuaResult<Option<bool>> {
    let sim = borrow_state(state)?;
    let searches = sim
        .forever_auction
        .session
        .as_ref()
        .map(|session| &session.searches);
    // A published empty page lets the buy display clamp its selection to zero.
    Ok(searches.map(|searches| {
        searches.page(SearchKey::Commodity(key.0 as u32)).is_some()
            || searches.page(SearchKey::Item(key)).is_some()
    }))
}

fn publish(state: &mut LuaState) -> LuaResult<u32> {
    let (session_id, requests) = {
        let mut sim = borrow_state_mut(state)?;
        sim.forever_auction.search_scheduled = false;
        if !sim.auction_throttle_ready {
            return Ok(0);
        }
        let Some(session) = sim.forever_auction.session.as_mut() else {
            return Ok(0);
        };
        (session.id, std::mem::take(&mut session.pending_searches))
    };
    for request in requests {
        if let Some(update) = apply_request(state, session_id, request)? {
            update.dispatch(state, session_id)?;
        }
    }
    Ok(0)
}

fn apply_request(
    state: &mut LuaState,
    session_id: u64,
    request: SearchRequest,
) -> LuaResult<Option<SearchUpdate>> {
    let mut sim = borrow_state_mut(state)?;
    let sim = &mut *sim;
    let house = &mut sim.forever_auction;
    let Some(session) = house
        .session
        .as_mut()
        .filter(|session| session.id == session_id)
    else {
        return Ok(None);
    };
    let market = &house.markets[&session.market_id];
    let Some(update) = session
        .searches
        .apply(&market.offers, request, market.page_size)
    else {
        return Ok(None);
    };
    project(sim, update.key());
    Ok(Some(update))
}

/// Rebuild open pages from the committed market without calling Lua.
pub(crate) fn offers_changed(
    sim: &mut SimState,
    market_id: u32,
    item_id: u32,
) -> Option<SearchChanges> {
    let house = &mut sim.forever_auction;
    let session = house
        .session
        .as_mut()
        .filter(|session| session.market_id == market_id)?;
    let market = &house.markets[&market_id];
    let session_id = session.id;
    let mut keys = Vec::new();
    for (&key, page) in &mut session.searches.results {
        if key.item_id() == item_id {
            page.offers = page.query.select(&market.offers, key);
            keys.push(key);
        }
    }
    for &key in &keys {
        project(sim, key);
    }
    (!keys.is_empty()).then_some(SearchChanges { session_id, keys })
}

pub(crate) struct SearchChanges {
    session_id: u64,
    keys: Vec<SearchKey>,
}

impl SearchChanges {
    /// Notify the still-active auctioneer session of its committed changes.
    pub(crate) fn notify(self, state: &mut LuaState) -> LuaResult<()> {
        for key in self.keys {
            SearchUpdate::Refreshed(key).dispatch(state, self.session_id)?;
        }
        Ok(())
    }
}

fn project(sim: &mut SimState, key: SearchKey) {
    let page = sim
        .forever_auction
        .session
        .as_ref()
        .and_then(|session| session.searches.page(key))
        .expect("updated search has a page");
    match key {
        SearchKey::Commodity(item_id) => {
            sim.auction_commodity_searches.insert(
                item_id as i32,
                CommoditySearchResults {
                    entries: page
                        .offers()
                        .iter()
                        .map(|offer| commodity_result(offer, &sim.player.name))
                        .collect(),
                    has_full_results: page.full(),
                },
            );
        }
        SearchKey::Item(item) => {
            sim.auction_item_searches.insert(
                item,
                ItemSearchResults {
                    entries: page
                        .offers()
                        .iter()
                        .map(|offer| item_result(offer, &sim.player.name))
                        .collect(),
                    has_full_results: page.full(),
                },
            );
        }
    }
}

fn commodity_result(offer: &Offer, player_name: &str) -> CommoditySearchResultInfo {
    let own = offer.owner.as_deref() == Some(player_name);
    CommoditySearchResultInfo {
        item_id: offer.item_id as i32,
        quantity: offer.quantity as i32,
        unit_price: offer.price.sort_key() as i64,
        auction_id: offer.auction_id as i64,
        owners: offer.owner.iter().cloned().collect(),
        time_left_seconds: i64::from(offer.time_left_seconds),
        num_owner_items: if own { offer.quantity as i32 } else { 0 },
        contains_owner_item: own,
        contains_account_item: own || offer.account_owned,
    }
}

fn item_result(offer: &Offer, player_name: &str) -> ItemSearchResultInfo {
    let own = offer.owner.as_deref() == Some(player_name);
    let buyout = match offer.price {
        Price::Item { buyout, .. } => buyout,
        Price::Commodity { .. } => offer.buyout(),
    };
    ItemSearchResultInfo {
        owners: offer.owner.iter().cloned().collect(),
        time_left: offer.time_left as i32,
        auction_id: offer.auction_id as i64,
        quantity: offer.quantity as i32,
        item_link: offer.item_link.clone().filter(|link| !link.is_empty()),
        contains_owner_item: own,
        contains_account_item: own || offer.account_owned,
        contains_socketed_item: false,
        bidder: offer.high_bidder.clone(),
        min_bid: Some(offer.min_bid() as i64),
        bid_amount: Some(offer.bid_amount as i64),
        buyout_amount: buyout.map(|price| price as i64),
        time_left_seconds: i64::from(offer.time_left_seconds),
    }
}

pub(crate) fn result_key(
    state: &mut LuaState,
    query: ItemSearchKey,
    position: usize,
) -> LuaResult<Option<ItemSearchKey>> {
    Ok(borrow_state(state)?
        .forever_auction
        .session
        .as_ref()
        .and_then(|session| session.searches.page(SearchKey::Item(query)))
        .and_then(|page| page.offers().get(position))
        .map(Offer::item_key))
}

impl SearchUpdate {
    fn key(self) -> SearchKey {
        match self {
            Self::Added(key) | Self::Replaced(key) | Self::Refreshed(key) => key,
        }
    }

    fn dispatch(self, state: &mut LuaState, session_id: u64) -> LuaResult<()> {
        if !is_current_session(state, session_id)? {
            return Ok(());
        }
        if matches!(self, Self::Replaced(SearchKey::Commodity(_))) {
            dispatch_event_now(state, "COMMODITY_SEARCH_RESULTS_RECEIVED", &[])?;
            if !is_current_session(state, session_id)? {
                return Ok(());
            }
        }
        let event = match self {
            Self::Replaced(SearchKey::Commodity(_)) | Self::Refreshed(SearchKey::Commodity(_)) => {
                "COMMODITY_SEARCH_RESULTS_UPDATED"
            }
            Self::Added(SearchKey::Commodity(_)) => "COMMODITY_SEARCH_RESULTS_ADDED",
            Self::Replaced(SearchKey::Item(_)) | Self::Refreshed(SearchKey::Item(_)) => {
                "ITEM_SEARCH_RESULTS_UPDATED"
            }
            Self::Added(SearchKey::Item(_)) => "ITEM_SEARCH_RESULTS_ADDED",
        };
        let arg = match self.key() {
            SearchKey::Commodity(item) => Val::Num(f64::from(item)),
            SearchKey::Item((item_id, level, suffix, species)) => create_table_with_fields(
                state,
                &[
                    ("itemID", Val::Num(f64::from(item_id))),
                    ("itemLevel", Val::Num(f64::from(level))),
                    ("itemSuffix", Val::Num(f64::from(suffix))),
                    ("battlePetSpeciesID", Val::Num(f64::from(species))),
                ],
            ),
        };
        dispatch_event_now(state, event, &[arg])
    }
}

fn is_current_session(state: &LuaState, session_id: u64) -> LuaResult<bool> {
    Ok(borrow_state(state)?
        .forever_auction
        .session
        .as_ref()
        .is_some_and(|session| session.id == session_id))
}

#[cfg(test)]
#[path = "search_tests.rs"]
mod tests;
