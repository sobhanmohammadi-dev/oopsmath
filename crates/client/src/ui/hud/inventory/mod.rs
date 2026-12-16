//! The inventory panel, whose bottom row is the hotbar.

use bevy::prelude::Component;
use shared::world::ItemId;

use crate::input::data::GameAction;
use crate::input::keyboard::default_bindings;
use crate::state::KeyMap;
use crate::ui::menus::settings::controls::key_label;

/// The name of the first key bound to `action`, the default one without a key map.
pub(crate) fn bound_key(key_map: Option<&KeyMap>, action: GameAction) -> String {
    key_map
        .and_then(|map| map.map.get(&action)?.first().copied())
        .or_else(|| default_bindings().map[&action].first().copied())
        .map_or_else(String::new, key_label)
}

mod display;
mod drop;
mod feedback;
mod furnace;
mod gestures;
mod setup;
mod trade;

pub use display::*;
pub use drop::*;
pub use feedback::*;
pub use furnace::*;
pub use gestures::*;
pub use setup::*;
pub use trade::*;

/// The name of an item as a player reads it, in the language of the game.
pub fn item_name(item: ItemId) -> String {
    crate::i18n::item_name(item).to_string()
}

/// The name of a stack as a player reads it: the one an anvil gave it, else that of its item.
pub fn stack_name(stack: &shared::world::ItemStack) -> String {
    match stack.custom_name() {
        Some(name) => name.to_string(),
        None => item_name(stack.item_id),
    }
}

/// The node over the whole window holding the panel, at the bottom and centred, and the item
/// browser.
#[derive(Component)]
pub struct HudBottom;

/// The upper part of the panel, above the hotbar: shown while the inventory is open.
#[derive(Component)]
pub struct InventoryRoot;

/// The panel holding the inventory and the hotbar. It is drawn only while the inventory is open.
#[derive(Component)]
pub struct InventoryDialog;

/// A slot of the player's inventory, in the hotbar or in the inventory panel.
#[derive(Component)]
#[require(crate::ui::widgets::tooltip::TooltipPicture)]
pub struct InventoryCell {
    pub id: u32,
}

/// The title of the inventory panel, which names the open chest, furnace or trade.
#[derive(Component)]
pub struct InventoryTitle;

/// The offers of the open trade: shown while one is open.
#[derive(Component)]
pub struct TradeGrid;

/// The 3x9 slots of the open chest, above the backpack: shown while a chest is open.
#[derive(Component)]
pub struct ChestGrid;

/// The name of the player's inventory over its 3x9 slots, under a groove that parts it from the
/// slots of the open chest, furnace or trade above: shown while one is open.
#[derive(Component)]
pub struct BackpackHeading;

/// The slots, the flame and the arrow of the open furnace, above the backpack: shown while a
/// furnace is open.
#[derive(Component)]
pub struct FurnaceRow;

/// Shows the stack held by the cursor, `Inventory::floating`.
#[derive(Component)]
pub struct FloatingStack;

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn item_names_are_split_into_words() {
        for (item, name) in [
            (ItemId::Dirt, "Dirt"),
            (ItemId::OakPlanks, "Oak Planks"),
            (ItemId::CraftingTable, "Crafting Table"),
            (ItemId::TallGrass, "Tall Grass"),
        ] {
            assert_eq!(item_name(item), name);
        }
    }
}
