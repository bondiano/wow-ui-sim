//! Container metadata and transactional bag placement.

use std::collections::{BTreeMap, HashMap};

use crate::lua_api::state::{BagItem, SimState};
pub use sim_inventory::BagInfo;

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
        let stack_limit = sim.item_info(item.item_id).map_or(1, |record| {
            i32::try_from(record.stackable.max(1)).unwrap_or(i32::MAX)
        });
        if item.stack_count <= 0 {
            return None;
        }
        for &slot in &slots {
            let Some(current) = placed.get(&slot).or_else(|| inventory.get(&slot)) else {
                continue;
            };
            if !stack_compatible(sim, current, &item) || current.stack_count >= stack_limit {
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

fn stack_compatible(sim: &SimState, existing: &BagItem, incoming: &BagItem) -> bool {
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
            super::item_spell::item_link_for_id(sim, existing.item_id).as_deref() == Some(link)
        }
    }
}
