//! The item browser: the items of the game in a panel beside the open inventory, with a search,
//! category chips and a scrolling grid. Docked right while 4 columns fit beside the inventory, a
//! drawer over the right edge below. In Creative, items come out of the catalog and go back into
//! it to be destroyed. A over any item slot bookmarks its item.

use bevy::prelude::*;
use shared::world::{ItemCategory, ItemId};

use crate::state::{GameSet, GameState};
use crate::ui::hud::style_inventory_panel;
use crate::ui::menus::pause::toggle_pause_menu;

pub mod bookmarks;
pub mod catalog;
pub mod creative;
mod display;
pub mod layout;
mod setup;

pub use display::*;
pub use setup::*;

/// The title of the panel.
pub const ITEM_BROWSER_TITLE: &str = "browser.title";
/// The accessible label and the placeholder of the search field.
pub const SEARCH_LABEL: &str = "browser.search";

/// What the browser shows. It outlives the game screen: the search is still there the next time
/// the inventory opens, for the session.
#[derive(Resource, Default, Clone, PartialEq, Debug)]
pub struct ItemBrowserState {
    /// What the search field holds.
    pub query: String,
    /// The category chosen with the chips, `None` for All.
    pub category: Option<ItemCategory>,
    /// Whether the drawer is open, when the browser is one.
    pub drawer_open: bool,
}

/// Whether the local player is in Creative, where the catalog gives and takes items.
#[derive(Resource, Default, Clone, Copy, PartialEq, Eq, Debug)]
pub struct CatalogMode {
    pub creative: bool,
}

/// The panel of the browser.
#[derive(Component)]
pub struct ItemBrowser;

/// The input of the search field.
#[derive(Component)]
pub struct ItemSearchField;

/// How many items the catalog shows, out of all of them.
#[derive(Component)]
pub struct ItemCount;

/// A chip choosing a category, `None` for All.
#[derive(Component)]
pub struct CategoryChip(pub Option<ItemCategory>);

/// The grid of the catalog.
#[derive(Component)]
pub struct CatalogGrid;

/// The slot of an item of the catalog.
#[derive(Component)]
pub struct CatalogSlot(pub ItemId);

/// The bookmarks above the catalog, between the chips and the grid: their label and their row,
/// shown while there is one.
#[derive(Component)]
pub struct BookmarkBar;

/// The row of the bookmark slots, which wraps.
#[derive(Component)]
pub struct BookmarkRow;

/// A slot of the row of bookmarks. It is also the `CatalogSlot` of its item, and acts as one.
#[derive(Component, Default)]
pub struct BookmarkSlot;

/// What the catalog says when nothing matches the search.
#[derive(Component)]
pub struct NoMatch;

/// The handle of the drawer, at the right edge while it is closed.
#[derive(Component)]
pub struct DrawerHandle;

/// The first line of `NoMatch`, which names the search.
#[derive(Component)]
pub struct NoMatchMessage;

/// The second line of `NoMatch`, which says how to see more.
#[derive(Component)]
pub struct NoMatchHint;

/// The footer of the browser in Creative (`true`) or in Survival.
#[derive(Component)]
pub struct ModeFooter(pub bool);

/// The title of the panel.
#[derive(Component)]
pub struct BrowserTitle;

/// A part of the panel showing the catalog: the search, the chips and the grid.
#[derive(Component)]
pub struct CatalogPart;

/// The scroll list of the catalog: a click on it, holding a stack in Creative, destroys the stack.
#[derive(Component)]
pub struct CatalogList;

/// The trash of the footer in Creative: a click on it, holding a stack, destroys the stack.
#[derive(Component)]
pub struct TrashSlot;

/// What the observers of the browser ask `catalog_actions` to send in `Update`: Enter in the
/// search, with whether Shift was held.
#[derive(Resource, Default, Debug)]
pub struct BrowserRequests {
    pub submit: Option<bool>,
}

pub fn item_browser_plugin(app: &mut App) {
    app.init_resource::<ItemBrowserState>()
        .init_resource::<layout::BrowserLayout>()
        .init_resource::<CatalogMode>()
        .init_resource::<BrowserRequests>()
        .init_resource::<bookmarks::Bookmarks>()
        .add_systems(
            crate::ui::hud::SpawnHud,
            setup_item_browser.after(crate::ui::hud::setup_inventory),
        )
        .add_systems(OnEnter(GameState::Game), bookmarks::load_bookmarks)
        .add_systems(
            Update,
            (
                read_search,
                setup::keep_catalog_slots,
                follow_game_mode,
                layout_item_browser,
                show_item_icons,
                filter_catalog,
                show_catalog_items,
                bookmarks::show_shelf::<bookmarks::Bookmarks>,
                show_item_browser,
                style_chips,
                show_mode_footer,
            )
                .chain()
                .after(style_inventory_panel)
                .run_if(in_state(GameState::Game)),
        )
        .add_systems(
            Update,
            (focus_search, drawer_keys, catalog_actions, bookmark_key)
                .chain()
                .after(GameSet::UiMode)
                .after(toggle_pause_menu)
                .before(GameSet::Simulation)
                .run_if(in_state(GameState::Game)),
        )
        .add_observer(scroll_focused_into_view);
}
