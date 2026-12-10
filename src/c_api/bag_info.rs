//! Container metadata shared by C_Container queries and bag mutations.

use std::collections::{BTreeMap, HashMap};

use crate::client_profile::{ACTIVE, ClientProfile};
use crate::lua_api::state::{BagItem, SimState};

// INFERRED (R88h73): Retail character bank uses fixed-size purchased tabs.
// Blizzard Ghosts of K'aresh content update notes, 11.2.0, Character Bank Updates.
const CHARACTER_BANK_TAB_IDS: std::ops::RangeInclusive<i32> = 6..=11;
pub(crate) const CHARACTER_BANK_TYPE: i32 = 0;
const BANK_TAB_CAPACITY: i32 = 98;
// Enum.BagIndex.AccountBankTab_1 through AccountBankTab_5 (Retail).
const RETAIL_ACCOUNT_TABS: std::ops::RangeInclusive<i32> = 12..=16;
// Forever BagIndex IDs, published by forever_finite_constants.rs.
const FOREVER_CHARACTER_TABS: std::ops::RangeInclusive<i32> = 6..=14;
const FOREVER_ACCOUNT_TABS: std::ops::RangeInclusive<i32> = 15..=23;
pub(crate) const ACCOUNT_BANK_TYPE: i32 = 2;

// INFERRED pending R88h181: mainline's named bag slots follow the existing
// contiguous profession equipment catalog, rather than aliasing its slots.
pub(crate) const LAST_PROFESSION_SLOT_ID: i32 = 28;
const LEGACY_FIRST_BAG_SLOT: i32 = 20;
const FIRST_CARRIED_BAG_ID: i32 = 1;
const LAST_CARRIED_BAG_ID: i32 = 5;

pub(crate) const fn uses_distinct_profession_slots() -> bool {
    matches!(
        ACTIVE,
        ClientProfile::Retail | ClientProfile::Ptr | ClientProfile::WowForever
    )
}

pub(crate) const fn named_bag_slot(index: i32) -> i32 {
    let first = if uses_distinct_profession_slots() {
        LAST_PROFESSION_SLOT_ID + 1
    } else {
        LEGACY_FIRST_BAG_SLOT
    };
    first + index
}

pub(crate) const fn carried_bag_inventory_slot(bag: i32) -> Option<i32> {
    if uses_distinct_profession_slots() {
        if bag >= FIRST_CARRIED_BAG_ID && bag <= LAST_CARRIED_BAG_ID {
            Some(named_bag_slot(bag - FIRST_CARRIED_BAG_ID))
        } else {
            None
        }
    } else {
        Some(LEGACY_FIRST_BAG_SLOT + bag)
    }
}

pub(crate) fn is_named_bag_slot(slot: i32) -> bool {
    let last = if uses_distinct_profession_slots() {
        named_bag_slot(4)
    } else {
        25
    };
    (named_bag_slot(0)..=last).contains(&slot)
}

#[derive(Debug, Clone, PartialEq, Eq)]
#[cfg_attr(
    feature = "client-wowforever",
    derive(serde::Serialize, serde::Deserialize)
)]
pub struct BagInfo {
    pub num_slots: i32,
    pub family: i32,
    pub name: Option<String>,
    pub inventory_slot: Option<i32>,
    pub item_id: Option<u32>,
    pub hyperlink: Option<String>,
    /// Identity of an equipped bag when no equipment item represents it.
    pub owned_identity: Option<u64>,
}

impl BagInfo {
    pub fn default_bags() -> HashMap<i32, Self> {
        let mut bags = HashMap::new();
        for (bag, num_slots) in [
            (-4, 7),
            (-1, 28),
            (0, 16),
            (1, 16),
            (2, 16),
            (3, 16),
            (4, 16),
            (5, 0),
        ] {
            bags.insert(
                bag,
                Self {
                    num_slots,
                    family: 0,
                    name: (bag == 0).then(|| "Backpack".to_string()),
                    inventory_slot: carried_bag_inventory_slot(bag),
                    item_id: None,
                    hyperlink: None,
                    owned_identity: None,
                },
            );
        }
        bags
    }
}

impl SimState {
    /// Modern character bank capacities follow ownership; ordinary bags use their metadata.
    pub fn bag_num_slots(&self, bag: i32) -> i32 {
        if ACTIVE == ClientProfile::Retail && CHARACTER_BANK_TAB_IDS.contains(&bag) {
            return self.fixed_bank_tab_capacity(CHARACTER_BANK_TYPE, bag);
        }
        if ACTIVE == ClientProfile::Retail && RETAIL_ACCOUNT_TABS.contains(&bag) {
            return self.fixed_bank_tab_capacity(ACCOUNT_BANK_TYPE, bag);
        }
        if ACTIVE == ClientProfile::WowForever {
            if let Some(bank) = self.forever_fixed_bank_type(bag) {
                return self.fixed_bank_tab_capacity(bank, bag);
            }
        }
        self.bag_info.get(&bag).map_or(0, |info| info.num_slots)
    }

    pub(crate) fn forever_fixed_bank_type(&self, bag: i32) -> Option<i32> {
        if FOREVER_CHARACTER_TABS.contains(&bag)
            && !self.forever_startup.should_use_player_bags_in_bank
        {
            return Some(CHARACTER_BANK_TYPE);
        }
        if FOREVER_ACCOUNT_TABS.contains(&bag) {
            return Some(ACCOUNT_BANK_TYPE);
        }
        None
    }

    // INFERRED R88h90: Camelot selects the same fixed-tab 14-column
    // BankPanelMixin path as Retail when ShouldUsePlayerBagsInBank is false.
    // Reuse its existing 98-slot fixture; player-bag mode keeps metadata sizes.
    fn fixed_bank_tab_capacity(&self, bank: i32, bag: i32) -> i32 {
        let purchased = self
            .forever_startup
            .purchased_bank_tabs
            .get(&bank)
            .is_some_and(|tabs| tabs.iter().any(|tab| tab.id == bag as u32));
        if purchased { BANK_TAB_CAPACITY } else { 0 }
    }

    pub fn bag_free_slots(&self, bag: i32) -> i32 {
        (1..=self.bag_num_slots(bag))
            .filter(|slot| !self.bag_items.contains_key(&(bag, *slot)))
            .count() as i32
    }
}

/// Plan placement in carried bags without changing inventory.
///
/// The caller may supply a view with space freed by an earlier part of the same
/// transaction. New slots use ordinary bags. Existing compatible stacks may
/// also be filled in a special-purpose bag.
pub(crate) fn plan_bag_placement(
    sim: &SimState,
    inventory: &HashMap<(i32, i32), BagItem>,
    items: impl IntoIterator<Item = BagItem>,
) -> Option<BTreeMap<(i32, i32), BagItem>> {
    let slots: Vec<_> = (0..=4)
        .flat_map(|bag| (1..=sim.bag_num_slots(bag)).map(move |slot| (bag, slot)))
        .collect();
    let mut placed = BTreeMap::<_, BagItem>::new();
    for mut item in items {
        let stack_limit = crate::items::get_item(item.item_id).map_or(1, |record| {
            i32::try_from(record.stackable.max(1)).unwrap_or(i32::MAX)
        });
        if item.stack_count <= 0 {
            return None;
        }
        for &slot in &slots {
            let Some(current) = placed.get(&slot).or_else(|| inventory.get(&slot)) else {
                continue;
            };
            if !stack_compatible(current, &item) || current.stack_count >= stack_limit {
                continue;
            }
            let count = item.stack_count.min(stack_limit - current.stack_count);
            let mut merged = current.clone();
            merged.stack_count += count;
            placed.insert(slot, merged);
            item.stack_count -= count;
            if item.stack_count == 0 {
                break;
            }
        }
        for &slot in &slots {
            if item.stack_count == 0 {
                break;
            }
            if inventory.contains_key(&slot)
                || placed.contains_key(&slot)
                || sim.bag_info.get(&slot.0).is_none_or(|bag| bag.family != 0)
            {
                continue;
            }
            let count = item.stack_count.min(stack_limit);
            let mut stack = item.clone();
            stack.stack_count = count;
            placed.insert(slot, stack);
            item.stack_count -= count;
            item.owned_identity = None;
        }
        if item.stack_count != 0 {
            return None;
        }
    }
    Some(placed)
}

fn stack_compatible(existing: &BagItem, incoming: &BagItem) -> bool {
    if existing.item_id != incoming.item_id
        || existing.stack_count <= 0
        || existing.durability != incoming.durability
        || existing.applied_transmog != incoming.applied_transmog
    {
        return false;
    }
    match (existing.hyperlink.as_deref(), incoming.hyperlink.as_deref()) {
        (Some(existing), Some(incoming)) => existing == incoming,
        (None, None) => true,
        (Some(link), None) | (None, Some(link)) => {
            super::item_spell::item_link_for_id(existing.item_id).as_deref() == Some(link)
        }
    }
}
