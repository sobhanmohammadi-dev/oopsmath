use bevy::{
    input::{
        keyboard::{Key, KeyboardInput},
        ButtonState,
    },
    input_focus::{
        tab_navigation::TabIndex, FocusCause, FocusGained, FocusedInput, InputFocus,
        InputFocusVisible,
    },
    picking::hover::Hovered,
    prelude::*,
    text::EditableText,
    ui::Checked,
    ui_widgets::{Activate, ScrollIntoView},
};

use shared::players::{Inventory, Player};
use shared::world::ItemId;
use shared::GameFolderPaths;

use super::bookmarks::{bookmark_message, write_bookmarks, Bookmarks};
use super::catalog::{
    catalog, count_label, item_on, no_match_hint, no_match_message, shown_in, CatalogItems,
};
use super::creative::{creative_action, creative_hint, destroyed_message, Gesture};
use super::layout::{browser_layout, BrowserLayout};
use super::{
    BookmarkSlot, BrowserRequests, CatalogGrid, CatalogList, CatalogMode, CatalogSlot,
    CategoryChip, DrawerHandle, ItemBrowser, ItemBrowserState, ItemCount, ItemSearchField,
    ModeFooter, NoMatch, NoMatchHint, NoMatchMessage, TrashSlot,
};
use crate::network::buffered_client::CurrentFrameInputs;
use crate::player::CurrentPlayerMarker;
use crate::ui::assets::load_font;
use crate::ui::hud::inventory::stack_in;
use crate::ui::hud::{HudBottom, InventoryCell, InventoryDialog, InventoryRoot, UIMode};
use crate::ui::theme;
use crate::ui::widgets::slot::{SlotIcon, SLOT_SIZE};
use crate::ui::widgets::text_field::{set_text, Cancel, Submit};
use crate::ui::widgets::toast::{show_toast, ToastKind};
use crate::ui::widgets::tooltip::Tooltip;
use crate::world::ClientWorldMap;
use shared::players::inventory::InventoryAction;

/// Keeps the search of the state up to date with its field.
pub fn read_search(
    fields: Query<&EditableText, (With<ItemSearchField>, Changed<EditableText>)>,
    mut state: ResMut<ItemBrowserState>,
) {
    for text in &fields {
        let query = text.value().to_string();
        if state.query != query {
            state.query = query;
        }
    }
}

/// A chip activated chooses its category.
pub fn choose_category(
    activate: On<Activate>,
    chips: Query<&CategoryChip>,
    mut state: ResMut<ItemBrowserState>,
) {
    if let Ok(chip) = chips.get(activate.entity) {
        if state.category != chip.0 {
            state.category = chip.0;
        }
    }
}

/// Follows the game mode of the local player: the catalog gives items in Creative only.
pub fn follow_game_mode(
    player: Query<&Player, With<CurrentPlayerMarker>>,
    mut mode: ResMut<CatalogMode>,
) {
    let creative = player
        .single()
        .is_ok_and(|player| player.game_mode.is_creative());
    mode.set_if_neq(CatalogMode { creative });
}

/// Lays the browser out for the window, which `HudBottom` covers, and the inventory panel.
pub fn layout_item_browser(
    bottom: Single<&ComputedNode, With<HudBottom>>,
    dialog: Single<(&Node, &ComputedNode), With<InventoryDialog>>,
    mut layout: ResMut<BrowserLayout>,
) {
    let window = bottom.size() * bottom.inverse_scale_factor();
    let (node, computed) = *dialog;
    let scale = computed.inverse_scale_factor();
    let grown = match node.padding.right {
        Val::Px(padding) => padding - computed.padding.max_inset.x * scale,
        _ => 0.0,
    };
    let inventory_width = computed.size().x * scale + grown;
    if window.x <= 0.0 || inventory_width <= 0.0 {
        return;
    }
    layout.set_if_neq(browser_layout(window, inventory_width));
}

/// Shows the icon of each new slot of the catalog.
pub fn show_item_icons(
    slots: Query<&Children, Added<CatalogSlot>>,
    mut icons: Query<&mut Visibility, With<SlotIcon>>,
) {
    for children in &slots {
        for child in children.iter() {
            if let Ok(mut visibility) = icons.get_mut(child) {
                visibility.set_if_neq(Visibility::Inherited);
            }
        }
    }
}

/// Whether the browser shows: while the inventory is open, docked or as an open drawer.
pub fn browser_shown(
    inventory_open: bool,
    layout: &BrowserLayout,
    state: &ItemBrowserState,
) -> bool {
    inventory_open && (!layout.compact || state.drawer_open)
}

/// Shows the slots of the items the search and the category keep, how many they are, and what
/// the catalog says when there is none. The bookmarks are neither searched nor counted.
#[allow(clippy::type_complexity)]
pub fn filter_catalog(
    state: Res<ItemBrowserState>,
    features: Option<Res<shared::ActiveFeatures>>,
    mut slots: Query<(&CatalogSlot, &mut Node), (Without<BookmarkSlot>,)>,
    mut no_match: Query<&mut Node, (With<NoMatch>, Without<CatalogSlot>)>,
    mut count: Query<&mut Text, With<ItemCount>>,
    mut message: Query<&mut Text, (With<NoMatchMessage>, Without<ItemCount>)>,
    mut hint: Query<
        &mut Text,
        (
            With<NoMatchHint>,
            Without<ItemCount>,
            Without<NoMatchMessage>,
        ),
    >,
) {
    let (mut shown, mut total) = (0, 0);
    for (slot, mut node) in &mut slots {
        let on = item_on(slot.0, features.as_deref());
        if on {
            total += 1;
        }
        let kept = on && shown_in(&state.query, state.category, slot.0);
        let display = if kept {
            shown += 1;
            Display::Flex
        } else {
            Display::None
        };
        if node.display != display {
            node.display = display;
        }
    }
    for mut text in &mut count {
        text.0 = count_label(shown, total);
    }
    for mut node in &mut no_match {
        node.display = if shown == 0 {
            Display::Flex
        } else {
            Display::None
        };
    }
    for mut text in &mut message {
        text.0 = no_match_message(&state.query, state.category, false);
    }
    for mut text in &mut hint {
        text.0 = no_match_hint(&state.query, false).to_string();
    }
}

/// Shows the footer of the game mode.
pub fn show_mode_footer(mode: Res<CatalogMode>, mut footers: Query<(&ModeFooter, &mut Node)>) {
    for (footer, mut node) in &mut footers {
        let display = if footer.0 != mode.creative {
            Display::Flex
        } else {
            Display::None
        };
        if node.display != display {
            node.display = display;
        }
    }
}

/// Sets the tooltip of each catalog slot: the gestures in Creative, or the bookmark key.
pub fn show_catalog_items(
    mode: Res<CatalogMode>,
    bookmarks: Res<Bookmarks>,
    mut slots: Query<(&CatalogSlot, &mut Tooltip), Changed<CatalogSlot>>,
) {
    for (slot, mut tooltip) in &mut slots {
        let keys = if bookmarks.contains(slot.0) {
            format!(
                "{}  {}",
                key_hint("A", "browser.hint.unbookmark"),
                key_hint("RMB", "browser.hint.remove_bookmark")
            )
        } else {
            key_hint("A", "browser.hint.bookmark")
        };
        let hint = if mode.creative {
            format!("{}\n{keys}", creative_hint(slot.0))
        } else {
            keys
        };
        if tooltip.hint != hint {
            tooltip.hint = hint;
        }
    }
}

fn key_hint(key: &str, text: &str) -> String {
    format!("{key} {}", crate::i18n::tr(text))
}

/// The focusable parts of the browser.
type BrowserStops<'w, 's> = Query<
    'w,
    's,
    (&'static mut TabIndex, &'static Node, Has<TrashSlot>),
    (
        Or<(
            With<ItemSearchField>,
            With<CategoryChip>,
            With<CatalogSlot>,
            With<TrashSlot>,
        )>,
        Without<ItemBrowser>,
        Without<InventoryDialog>,
        Without<CatalogGrid>,
        Without<DrawerHandle>,
    ),
>;

/// Shows the browser while the inventory is open, docked or as an open drawer, with the columns
/// of its layout, and slides the open inventory panel to the left of the docked browser.
#[allow(clippy::type_complexity)]
pub fn show_item_browser(
    layout: Res<BrowserLayout>,
    state: Res<ItemBrowserState>,
    mode: Res<CatalogMode>,
    inventory_root: Query<&Visibility, (With<InventoryRoot>, Without<ItemBrowser>)>,
    bottom: Single<&ComputedNode, With<HudBottom>>,
    mut dialog: Single<(&mut Node, &ComputedNode), With<InventoryDialog>>,
    mut panel: Single<(&mut Node, &mut Visibility), (With<ItemBrowser>, Without<InventoryDialog>)>,
    mut handle: Single<
        (&mut Visibility, &mut TabIndex),
        (
            With<DrawerHandle>,
            Without<ItemBrowser>,
            Without<InventoryRoot>,
        ),
    >,
    mut grid: Single<
        &mut Node,
        (
            With<CatalogGrid>,
            Without<ItemBrowser>,
            Without<InventoryDialog>,
        ),
    >,
    mut stops: BrowserStops,
) {
    let open = matches!(inventory_root.single(), Ok(&Visibility::Visible));
    let shown = browser_shown(open, &layout, &state);
    let handle_shown = open && layout.compact && !state.drawer_open;
    let (handle_visibility, handle_index) = &mut *handle;
    handle_visibility.set_if_neq(if handle_shown {
        Visibility::Inherited
    } else {
        Visibility::Hidden
    });
    handle_index.set_if_neq(TabIndex(if handle_shown { 0 } else { -1 }));

    let (node, visibility) = &mut *panel;
    visibility.set_if_neq(if shown {
        Visibility::Inherited
    } else {
        Visibility::Hidden
    });
    let (width, right) = (
        px(layout.width),
        px(if layout.compact {
            0.0
        } else {
            theme::space_l()
        }),
    );
    if node.width != width || node.right != right {
        node.width = width;
        node.right = right;
    }
    let columns = RepeatedGridTrack::px(layout.columns.max(1) as u16, SLOT_SIZE);
    if grid.grid_template_columns != columns {
        grid.grid_template_columns = columns;
    }

    let (dialog_node, dialog_size) = &mut *dialog;
    let left = if open && !layout.compact {
        let window = bottom.size().x * bottom.inverse_scale_factor();
        let scale = dialog_size.inverse_scale_factor();
        let inventory_width = dialog_size.size().x * scale;
        px(layout.inventory_left - (window - inventory_width) / 2.0)
    } else {
        Val::Auto
    };
    if dialog_node.left != left {
        dialog_node.left = left;
    }

    for (mut index, node, is_trash) in &mut stops {
        let stop = if is_trash {
            shown && mode.creative
        } else {
            shown && node.display != Display::None
        };
        index.set_if_neq(TabIndex(if stop { 0 } else { -1 }));
    }
}

/// The handle activated opens the drawer.
pub fn open_drawer(_: On<Activate>, mut state: ResMut<ItemBrowserState>) {
    state.drawer_open = true;
}

/// Opens and closes the drawer: B toggles it, Escape closes it, and so does a press of the mouse
/// on neither the drawer nor its handle. The inventory closing closes it too.
#[allow(clippy::too_many_arguments)]
pub fn drawer_keys(
    keys: Res<ButtonInput<KeyCode>>,
    mouse: Res<ButtonInput<MouseButton>>,
    ui_mode: Res<UIMode>,
    layout: Res<BrowserLayout>,
    mut state: ResMut<ItemBrowserState>,
    inventory_root: Query<&Visibility, With<InventoryRoot>>,
    panel: Single<(Entity, &Hovered), With<ItemBrowser>>,
    handle: Single<&Hovered, With<DrawerHandle>>,
    parents: Query<&ChildOf>,
    mut focus: ResMut<InputFocus>,
) {
    let open = matches!(inventory_root.single(), Ok(&Visibility::Visible));
    if !open && state.drawer_open {
        state.drawer_open = false;
    }
    if !open || !layout.compact {
        return;
    }
    let typing = *ui_mode == UIMode::Typing;
    let (panel, over_panel) = *panel;
    let toggle = !typing && keys.just_pressed(KeyCode::KeyB);
    let escape = !typing && keys.just_pressed(KeyCode::Escape);
    let outside = mouse.any_just_pressed([MouseButton::Left, MouseButton::Right])
        && !over_panel.get()
        && !handle.get();
    let drawer_open = if toggle {
        !state.drawer_open
    } else {
        state.drawer_open && !escape && !outside
    };
    if drawer_open == state.drawer_open {
        return;
    }
    state.drawer_open = drawer_open;
    let inside = focus
        .get()
        .is_some_and(|focused| parents.iter_ancestors(focused).any(|e| e == panel));
    if !drawer_open && inside {
        focus.clear();
    }
}

/// Focuses the search, with its ring, on Ctrl+F, or on the character `/` typed while the
/// inventory is open and the player is not typing already.
#[allow(clippy::too_many_arguments)]
pub fn focus_search(
    mut key_events: MessageReader<KeyboardInput>,
    keys: Res<ButtonInput<KeyCode>>,
    ui_mode: Res<UIMode>,
    layout: Res<BrowserLayout>,
    mut state: ResMut<ItemBrowserState>,
    inventory_root: Query<&Visibility, With<InventoryRoot>>,
    field: Single<Entity, With<ItemSearchField>>,
    mut armed: Local<Option<KeyCode>>,
    mut focus: ResMut<InputFocus>,
    mut focus_visible: ResMut<InputFocusVisible>,
) {
    let ready =
        *ui_mode == UIMode::Opened && matches!(inventory_root.single(), Ok(&Visibility::Visible));
    if !ready {
        *armed = None;
    }
    let mut slash = false;
    for key in key_events.read() {
        match key.state {
            ButtonState::Pressed
                if ready && !key.repeat && key.logical_key == Key::Character("/".into()) =>
            {
                *armed = Some(key.key_code);
            }
            ButtonState::Released if *armed == Some(key.key_code) => {
                *armed = None;
                slash = true;
            }
            _ => {}
        }
    }
    let ctrl = keys.any_pressed([KeyCode::ControlLeft, KeyCode::ControlRight]);
    let ctrl_f = ready && ctrl && keys.just_pressed(KeyCode::KeyF);
    if !slash && !ctrl_f {
        return;
    }
    if layout.compact && !state.drawer_open {
        state.drawer_open = true;
    }
    focus.set(*field, FocusCause::Navigated);
    focus_visible.0 = true;
}

/// Puts the focus, with its ring, on the first item the catalog shows, if any.
pub fn focus_first_result(
    grid: Single<&Children, With<CatalogGrid>>,
    slots: Query<&Node, With<CatalogSlot>>,
    mut focus: ResMut<InputFocus>,
    mut focus_visible: ResMut<InputFocusVisible>,
) {
    let first = grid.iter().find(|&slot| {
        slots
            .get(slot)
            .is_ok_and(|node| node.display != Display::None)
    });
    if let Some(first) = first {
        focus.set(first, FocusCause::Navigated);
        focus_visible.0 = true;
    }
}

/// Enter in the search acts as a click on its first result, Shift+Enter as a Shift+click.
pub fn submit_search(
    _: On<Submit>,
    keys: Res<ButtonInput<KeyCode>>,
    mut requests: ResMut<BrowserRequests>,
) {
    requests.submit = Some(keys.any_pressed([KeyCode::ShiftLeft, KeyCode::ShiftRight]));
}

/// Sends what the gestures on the catalog do, as actions of the frame's input, which the client
/// predicts and the server applies. In Creative, a click on an item, Enter on the focused one or
/// Enter in the search takes it (`creative_action`); holding a stack, a click on the list or the
/// trash, or Enter on the focused trash, destroys it, and a toast says what. In Survival the
/// catalog only bookmarks.
#[allow(clippy::too_many_arguments)]
pub fn catalog_actions(
    mouse: Res<ButtonInput<MouseButton>>,
    keys: Res<ButtonInput<KeyCode>>,
    ui_mode: Res<UIMode>,
    focus: Res<InputFocus>,
    focus_visible: Res<InputFocusVisible>,
    mode: Res<CatalogMode>,
    inventory: Res<Inventory>,
    asset_server: Res<AssetServer>,
    inventory_root: Query<&Visibility, With<InventoryRoot>>,
    grid: Single<&Children, With<CatalogGrid>>,
    catalog_slots: Query<(Entity, &Hovered, &CatalogSlot, &Node)>,
    list: Query<&Hovered, With<CatalogList>>,
    trash: Query<(Entity, &Hovered), With<TrashSlot>>,
    mut requests: ResMut<BrowserRequests>,
    mut frame_inputs: ResMut<CurrentFrameInputs>,
    mut commands: Commands,
) {
    let submit = requests.submit.take();
    if !mode.creative || !matches!(inventory_root.single(), Ok(&Visibility::Visible)) {
        return;
    }
    let actions = &mut frame_inputs.0.inventory_actions;
    let first_result = || {
        grid.iter().find_map(|entity| {
            let (_, _, slot, node) = catalog_slots.get(entity).ok()?;
            (node.display != Display::None).then_some(slot.0)
        })
    };
    let shift_gesture = |shift: bool| {
        if shift {
            Gesture::ShiftClick
        } else {
            Gesture::Click
        }
    };
    let typing = *ui_mode == UIMode::Typing;
    let shift = keys.any_pressed([KeyCode::ShiftLeft, KeyCode::ShiftRight]);
    let ctrl = keys.any_pressed([KeyCode::ControlLeft, KeyCode::ControlRight]);
    let (left, right) = (
        mouse.just_pressed(MouseButton::Left) && !ctrl,
        mouse.just_pressed(MouseButton::Right),
    );
    let (enter, space) = (
        !typing && keys.any_just_pressed([KeyCode::Enter, KeyCode::NumpadEnter]),
        !typing && keys.just_pressed(KeyCode::Space),
    );
    let focused = focus.get().filter(|_| focus_visible.0);
    let gesture = |entity: Entity, hovered: &Hovered| {
        let (click, right_click) = if focused == Some(entity) {
            (enter, space)
        } else if hovered.get() {
            (left, right)
        } else {
            (false, false)
        };
        if click {
            Some(shift_gesture(shift))
        } else if right_click {
            Some(Gesture::RightClick)
        } else {
            None
        }
    };
    let on_item = catalog_slots
        .iter()
        .find_map(|(entity, hovered, slot, _)| Some((slot.0, gesture(entity, hovered)?)))
        .or_else(|| Some((first_result()?, shift_gesture(submit?))));
    let held = inventory.floating;
    let on_trash = trash
        .iter()
        .any(|(entity, hovered)| gesture(entity, hovered).is_some());
    let on_list = (left || right) && list.iter().any(Hovered::get);
    let action = match on_item {
        Some((item, gesture)) => creative_action(item, gesture, held),
        None if held.is_some() && (on_trash || on_list) => InventoryAction::DestroyFloating,
        None => return,
    };
    if let (InventoryAction::DestroyFloating, Some(held)) = (action, held) {
        show_toast(
            &mut commands,
            &destroyed_message(held),
            ToastKind::Info,
            load_font(&asset_server),
        );
    }
    actions.push(action);
}

/// Down in the search goes to its first result.
pub fn search_arrow_down(input: On<FocusedInput<KeyboardInput>>, mut commands: Commands) {
    let key = &input.input;
    if key.key_code == KeyCode::ArrowDown && key.state == ButtonState::Pressed {
        commands.run_system_cached(focus_first_result);
    }
}

/// Escape in the search clears it, or leaves it once it is empty: the inventory takes the focus
/// back.
pub fn clear_or_leave_search(
    cancel: On<Cancel>,
    mut texts: Query<&mut EditableText>,
    mut focus: ResMut<InputFocus>,
) {
    let Ok(mut text) = texts.get_mut(cancel.entity) else {
        return;
    };
    if text.value() == "" {
        focus.clear();
    } else {
        set_text(&mut text, "");
    }
}

/// The chosen category chip takes the accent; the others are raised, lighter under the cursor.
pub fn style_chips(
    state: Res<ItemBrowserState>,
    mut chips: Query<(
        Entity,
        &CategoryChip,
        &Hovered,
        Has<Checked>,
        &mut BackgroundColor,
        &mut BorderColor,
        &Children,
    )>,
    mut texts: Query<&mut TextColor>,
    mut commands: Commands,
) {
    for (entity, chip, hovered, checked, mut background, mut border, children) in &mut chips {
        let chosen = chip.0 == state.category;
        let fill = if chosen {
            theme::accent()
        } else if hovered.get() {
            theme::raise_hover()
        } else {
            theme::raise()
        };
        let edge = if chosen {
            BorderColor {
                top: theme::accent_hi(),
                left: theme::accent_hi(),
                bottom: theme::accent_lo(),
                right: theme::accent_lo(),
            }
        } else {
            BorderColor {
                top: theme::bevel_hi(),
                left: theme::bevel_hi(),
                bottom: theme::bevel_lo(),
                right: theme::bevel_lo(),
            }
        };
        let text = if chosen {
            theme::panel()
        } else if hovered.get() {
            theme::text()
        } else {
            theme::muted()
        };
        background.set_if_neq(BackgroundColor(fill));
        border.set_if_neq(edge);
        for child in children.iter() {
            if let Ok(mut color) = texts.get_mut(child) {
                color.set_if_neq(TextColor(text));
            }
        }
        if chosen && !checked {
            commands.entity(entity).insert(Checked);
        } else if !chosen && checked {
            commands.entity(entity).remove::<Checked>();
        }
    }
}

/// Brings a chip or a slot of the catalog into view when it takes the focus, from the arrows or
/// Tab.
pub fn scroll_focused_into_view(
    gained: On<FocusGained>,
    targets: Query<(), Or<(With<CatalogSlot>, With<CategoryChip>)>>,
    mut commands: Commands,
) {
    let entity = gained.original_event_target();
    if gained.entity == entity && targets.contains(entity) {
        commands.trigger(ScrollIntoView { entity });
    }
}

/// The slot the keys act on: the focused one while its ring shows, else the one under the
/// cursor, in the catalog (its bookmarks included), the inventory or a chest.
#[derive(bevy::ecs::system::SystemParam)]
pub struct KeyedSlot<'w, 's> {
    focus: Res<'w, InputFocus>,
    focus_visible: Res<'w, InputFocusVisible>,
    inventory: Res<'w, Inventory>,
    world_map: Res<'w, ClientWorldMap>,
    catalog: Query<'w, 's, (Entity, &'static Hovered, &'static CatalogSlot)>,
    cells: Query<'w, 's, (Entity, &'static Hovered, &'static InventoryCell)>,
}

impl KeyedSlot<'_, '_> {
    /// The item of the slot the keys act on, if it holds one.
    pub fn item(&self) -> Option<ItemId> {
        let slots = self
            .catalog
            .iter()
            .map(|(entity, hovered, slot)| (entity, hovered.get(), Some(slot.0)))
            .chain(self.cells.iter().map(|(entity, hovered, cell)| {
                let stack = stack_in(cell.id, &self.inventory, &self.world_map);
                (entity, hovered.get(), stack.map(|stack| stack.item_id))
            }));
        let focused = self.focus.get().filter(|_| self.focus_visible.0);
        let (mut on_focus, mut on_hover) = (None, None);
        for (entity, hovered, item) in slots {
            if focused == Some(entity) {
                on_focus = item;
            } else if hovered && on_hover.is_none() {
                on_hover = item;
            }
        }
        on_focus.or(on_hover)
    }
}

/// A bookmarks the item of the `KeyedSlot`, or removes it from the bookmarks, saves them and says
/// so in a toast. Not while the player types.
#[allow(clippy::too_many_arguments)]
pub fn bookmark_key(
    keys: Res<ButtonInput<KeyCode>>,
    ui_mode: Res<UIMode>,
    inventory_root: Query<&Visibility, With<InventoryRoot>>,
    slot: KeyedSlot,
    paths: Res<GameFolderPaths>,
    asset_server: Res<AssetServer>,
    mut bookmarks: ResMut<Bookmarks>,
    mut commands: Commands,
) {
    if !keys.just_pressed(KeyCode::KeyA)
        || *ui_mode == UIMode::Typing
        || !matches!(inventory_root.single(), Ok(&Visibility::Visible))
    {
        return;
    }
    let Some(item) = slot.item() else {
        return;
    };
    let added = bookmarks.toggle(item);
    if let Some(key) = &bookmarks.key {
        write_bookmarks(&paths, key, &bookmarks.items);
    }
    show_toast(
        &mut commands,
        &bookmark_message(item, added),
        ToastKind::Info,
        load_font(&asset_server),
    );
}

/// Escape belongs to the browser while it is an open drawer, never otherwise.
pub fn browser_takes_escape(
    state: Option<Res<ItemBrowserState>>,
    layout: Option<Res<BrowserLayout>>,
    inventory_root: Query<&Visibility, With<InventoryRoot>>,
) -> bool {
    let open = matches!(inventory_root.single(), Ok(&Visibility::Visible));
    let (Some(state), Some(layout)) = (state, layout) else {
        return false;
    };
    open && layout.compact && state.drawer_open
}
