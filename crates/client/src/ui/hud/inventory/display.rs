use super::gestures::{planned_drag, CellGestures};
use super::setup::hud_bottom_padding;
use super::{
    CHEST_TITLE, ENDER_CHEST_TITLE, HOLD_TITLE, INVENTORY_TITLE, LARGE_CHEST_TITLE, PACK_TITLE,
};
use crate::constants::MAX_HOTBAR_SLOTS;
use crate::i18n::{item_summary, tr, trf};
use crate::input::data::GameAction;
use crate::input::keyboard::is_action_just_pressed;
use crate::network::buffered_client::CurrentFrameInputs;
use crate::player::compass::SlotPictures;
use crate::player::CurrentPlayerMarker;
use crate::state::KeyMap;
use crate::ui::hud::hotbar::{hotbar_key_index, Hotbar};
use crate::ui::hud::item_browser::ItemBrowser;
use crate::ui::hud::{
    BackpackHeading, ChestGrid, FloatingStack, FurnaceRow, HudBottom, InventoryCell,
    InventoryDialog, InventoryRoot, InventoryTitle, OpenTrade, TradeGrid, UIMode,
};
use crate::ui::theme;
use crate::ui::widgets::slot::{
    count_label, durability_bar, tool_wear, Slot, SlotCount, SlotDurability, SlotGem, SlotIcon,
    SlotSelected, ENCHANTED_TINT, ICON_SIZE, SLOT_SIZE,
};
use crate::ui::widgets::tooltip::{Tooltip, TooltipPicture};
use crate::world::ClientWorldMap;
use bevy::input_focus::tab_navigation::TabIndex;
use bevy::input_focus::{FocusCause, InputFocus, InputFocusVisible};
use bevy::picking::hover::Hovered;
use bevy::prelude::*;
use bevy::ui::UiGlobalTransform;
use bevy::window::PrimaryWindow;
use shared::players::inventory::{
    chest_slots, second_half_slots, InventoryAction, CHEST_SLOT_START, FURNACE_FUEL_SLOT,
    FURNACE_INPUT_SLOT, FURNACE_OUTPUT_SLOT, SECOND_HALF_START,
};
use shared::players::{Inventory, Player};
use shared::world::portal_far::rules as far_rules;
use shared::world::{fuel_ticks, smelting_result, ItemStack};
use shared::MAX_INVENTORY_SLOTS;

/// What a click does on a slot of the hotbar, of the backpack, of the crafting grid, of a chest
/// or of a furnace (`HINT_GRID`), on a slot of the inventory while a chest is open, or while a
/// furnace is open when it holds what smelts or burns, and on the result.
pub const HINT_HOTBAR: &str = "inventory.hint.hotbar";
pub const HINT_BACKPACK: &str = "inventory.hint.backpack";
pub const HINT_TO_CHEST: &str = "inventory.hint.chest";
pub const HINT_TO_FURNACE: &str = "inventory.hint.furnace";

/// The durability bars of the slots, which `show_stack` sizes and colours, and their gems.
type DurabilityBars<'w, 's> = Query<
    'w,
    's,
    (
        &'static mut Node,
        &'static mut BackgroundColor,
        &'static mut Visibility,
        Has<SlotGem>,
    ),
    (
        Or<(With<SlotDurability>, With<SlotGem>)>,
        Without<SlotIcon>,
        Without<InventoryRoot>,
        Without<FloatingStack>,
        Without<ChestGrid>,
        Without<FurnaceRow>,
        Without<TradeGrid>,
        Without<BackpackHeading>,
    ),
>;

/// The counts of the slots, which `show_stack` writes and colours.
type SlotCounts<'w, 's> =
    Query<'w, 's, (&'static mut Text, Option<&'static mut TextColor>), With<SlotCount>>;

/// Opens the inventory when no dialog is open, and closes it when it is open. Not while the player
/// types: the key is then a letter of the text.
pub fn toggle_inventory_system(
    keyboard_input: Res<ButtonInput<KeyCode>>,
    key_map: Res<KeyMap>,
    ui_mode: Res<UIMode>,
    mut inventory_root: Query<&mut Visibility, With<InventoryRoot>>,
) {
    let Ok(mut visibility) = inventory_root.single_mut() else {
        return;
    };
    if *ui_mode == UIMode::Typing
        || !is_action_just_pressed(GameAction::ToggleInventory, &keyboard_input, &key_map)
    {
        return;
    }
    let is_hidden = *visibility == Visibility::Hidden;
    let a_dialog_is_open = *ui_mode != UIMode::Closed;
    if is_hidden != a_dialog_is_open {
        *visibility = if is_hidden {
            Visibility::Visible
        } else {
            Visibility::Hidden
        };
    }
}

/// Sends a press on a cell of the open inventory, or a number key pressed over one, as an action
/// of the frame's input, which the client predicts and the server applies. A press with a held
/// stack starts a drag (`CellGestures`), sent on release; the other button cancels it. Shift
/// turns the left click into a move of the whole stack. Drop over a cell holding a stack
/// throws one item of it, Ctrl+Drop the stack. While the focus ring shows, the keys act on the
/// ringed cell, wherever the cursor is: Enter is the left click, Space the right one, and a
/// number key swaps it. Without the ring, the focus is not one the player can see: the keys
/// leave it alone, and a number key or Drop goes to the cell under the cursor. While the player
/// types, in the item browser's search, the keys are letters of the text: only the mouse acts.
#[allow(clippy::too_many_arguments)]
pub fn click_inventory_cells_system(
    mouse_input: Res<ButtonInput<MouseButton>>,
    keyboard_input: Res<ButtonInput<KeyCode>>,
    key_map: Res<KeyMap>,
    ui_mode: Res<UIMode>,
    focus: Res<InputFocus>,
    focus_visible: Res<InputFocusVisible>,
    inventory_root: Query<&Visibility, With<InventoryRoot>>,
    cells: Query<(Entity, &Hovered, &InventoryCell)>,
    inventory: Res<Inventory>,
    world_map: Res<ClientWorldMap>,
    time: Res<Time<Real>>,
    mut gestures: ResMut<CellGestures>,
    mut frame_inputs: ResMut<CurrentFrameInputs>,
) {
    if !matches!(inventory_root.single(), Ok(&Visibility::Visible)) {
        return;
    }
    let left = mouse_input.just_pressed(MouseButton::Left);
    let right = mouse_input.just_pressed(MouseButton::Right);
    let keys = *ui_mode != UIMode::Typing;
    let enter = keys && keyboard_input.any_just_pressed([KeyCode::Enter, KeyCode::NumpadEnter]);
    let space = keys && keyboard_input.just_pressed(KeyCode::Space);
    let shift = keyboard_input.any_pressed([KeyCode::ShiftLeft, KeyCode::ShiftRight]);
    let hotbar = hotbar_key_index(&keyboard_input).filter(|_| keys);
    let drop = keys && is_action_just_pressed(GameAction::Drop, &keyboard_input, &key_map);
    let swap = keys && is_action_just_pressed(GameAction::SwapHands, &keyboard_input, &key_map);
    let ctrl = keyboard_input.any_pressed([KeyCode::ControlLeft, KeyCode::ControlRight]);
    let focused = focus.get().filter(|_| focus_visible.0);
    let actions = &mut frame_inputs.0.inventory_actions;

    let hovered_slot = cells
        .iter()
        .find(|(_, hovered, _)| hovered.0)
        .map(|(_, _, cell)| cell.id);
    let focused_slot = cells
        .iter()
        .find(|(entity, _, _)| Some(*entity) == focused)
        .map(|(_, _, cell)| cell.id);
    // A press of the mouse on the hovered cell
    let pressed = match (left, right) {
        (true, _) => Some(MouseButton::Left),
        (false, true) => Some(MouseButton::Right),
        (false, false) => None,
    };
    if let Some(button) = pressed {
        if let Some(drag) = gestures.drag {
            if drag.button != button {
                gestures.drag = None;
            }
        } else if let Some(slot) = hovered_slot {
            let in_slot = stack_in(slot, &inventory, &world_map);
            let now = time.elapsed();
            let held = inventory.floating;
            actions.extend(gestures.press(slot, button, shift, held, in_slot, now));
        } else {
            gestures.forget_press();
        }
    }

    // A key on the focused cell
    if let Some(slot) = focused_slot {
        if enter {
            actions.push(if shift {
                InventoryAction::QuickMoveSlot(slot)
            } else {
                InventoryAction::LeftClickSlot(slot)
            });
        } else if space {
            actions.push(InventoryAction::RightClickSlot(slot));
        }
    }
    let key_slot = if focused.is_some() {
        focused_slot
    } else {
        hovered_slot
    };
    if let (Some(hotbar), Some(slot)) = (hotbar, key_slot) {
        actions.push(InventoryAction::SwapWithHotbar { slot, hotbar });
    }
    // The key of the hands trades the slot with the off hand, as in Minecraft
    if let Some(slot) = key_slot.filter(|_| swap) {
        actions.push(InventoryAction::SwapHands(slot));
    }
    let drop_slot =
        key_slot.filter(|&slot| drop && stack_in(slot, &inventory, &world_map).is_some());
    if let Some(slot) = drop_slot {
        actions.push(InventoryAction::DropSlot { slot, all: ctrl });
    }
}

/// Puts the focus on the selected hotbar slot when the inventory opens, without its ring until a
/// key moves it, and takes it back when the inventory closes. While it is open, a click on no
/// slot clears the focus, and a crafting cell that disappears lets go of it: it goes back to the
/// last focused cell while it is shown, or to the selected slot, so that the keyboard always has
/// a cell to start from. A focus in the item browser beside the panel is kept as one inside it.
/// The slots of the closed inventory leave the Tab and arrow navigation, as do the hidden cells,
/// of the crafting grid or of the chest, so that Tab in the game never lands on the hotbar.
pub fn sync_inventory_focus(
    inventory_root: Query<&Visibility, With<InventoryRoot>>,
    hotbar: Query<&Hotbar>,
    mut slots: Query<(Entity, &mut TabIndex, &InventoryCell)>,
    nodes: Query<&Node>,
    dialog: Query<(), Or<(With<InventoryDialog>, With<ItemBrowser>)>>,
    parents: Query<&ChildOf>,
    mut was_open: Local<bool>,
    mut last_focused: Local<Option<Entity>>,
    mut focus: ResMut<InputFocus>,
    mut focus_visible: ResMut<InputFocusVisible>,
) {
    let is_open = matches!(inventory_root.single(), Ok(&Visibility::Visible));
    // A cell is hidden by its own node, or by that of a row holding it
    let shown = |cell: Entity| {
        std::iter::once(cell)
            .chain(parents.iter_ancestors(cell))
            .all(|entity| {
                nodes
                    .get(entity)
                    .map_or(true, |node| node.display != Display::None)
            })
    };
    for (cell, mut index, _) in &mut slots {
        index.set_if_neq(TabIndex(if is_open && shown(cell) { 0 } else { -1 }));
    }
    let in_dialog = focus.get().is_some_and(|focused| {
        parents
            .iter_ancestors(focused)
            .any(|ancestor| dialog.contains(ancestor))
    });
    let on_hidden_cell = focus
        .get()
        .is_some_and(|focused| slots.contains(focused) && !shown(focused));

    if is_open {
        if !*was_open {
            *last_focused = None;
            focus_visible.0 = false;
        }
        if *was_open && in_dialog && !on_hidden_cell {
            *last_focused = focus.get();
        } else {
            let selected = hotbar.single().map(|hotbar| hotbar.selected).ok();
            let selected_cell = || {
                slots
                    .iter()
                    .find_map(|(entity, _, cell)| (Some(cell.id) == selected).then_some(entity))
            };
            let target = last_focused
                .filter(|&cell| slots.contains(cell) && shown(cell))
                .or_else(selected_cell);
            if let Some(target) = target {
                focus.set(target, FocusCause::Navigated);
            }
            *last_focused = target;
        }
    } else if *was_open {
        if in_dialog {
            focus.clear();
        }
        *last_focused = None;
    }
    *was_open = is_open;
}

/// Sends `Close` when the inventory gets hidden, whichever key hid it, so that the stack held
/// by the cursor goes back into the inventory.
pub fn close_inventory_system(
    inventory_root: Query<&Visibility, With<InventoryRoot>>,
    mut was_open: Local<bool>,
    mut frame_inputs: ResMut<CurrentFrameInputs>,
) {
    let is_open = matches!(inventory_root.single(), Ok(&Visibility::Visible));
    if *was_open && !is_open {
        frame_inputs
            .0
            .inventory_actions
            .push(InventoryAction::Close);
    }
    *was_open = is_open;
}

/// Takes the closed inventory out of the layout (`Display::None`), and puts it back once open:
/// hidden, its hundred cells were laid out, stacked and clipped each frame all the same. Its
/// `Visibility` stays what says it is open. Run before the focus of its cells is set, by
/// `style_inventory_panel`, and before the layout, for a change made later in the frame.
#[allow(clippy::type_complexity)]
pub fn lay_out_inventory_root(
    mut roots: Query<(&Visibility, Option<&mut Node>), With<InventoryRoot>>,
) {
    for (visibility, node) in &mut roots {
        let Some(mut node) = node else {
            continue;
        };
        let display = if *visibility == Visibility::Hidden {
            Display::None
        } else {
            Display::Flex
        };
        if node.display != display {
            node.display = display;
        }
    }
}

/// Whether `display_inventory_system` has something to show: always while the inventory is open
/// or a stack is held, which follows the cursor; closed, only its hotbar shows, which changes
/// with the inventory, the selected slot, the gestures, the keys, the item pictures (a compass's
/// turns with the player) or the focus. It walks every cell of the inventory: idle, it did so
/// each frame for nothing.
#[allow(clippy::too_many_arguments)]
pub fn inventory_display_stale(
    inventory: Res<Inventory>,
    root: Query<Ref<Visibility>, With<InventoryRoot>>,
    hotbar: Query<Ref<Hotbar>>,
    new_cells: Query<(), Added<InventoryCell>>,
    (gestures, key_map): (Res<CellGestures>, Option<Res<KeyMap>>),
    (focus, focus_visible): (Res<InputFocus>, Res<InputFocusVisible>),
    materials: Res<crate::world::MaterialResource>,
    needles: (
        Option<Res<crate::player::compass::CompassNeedle>>,
        Option<Res<crate::player::compass::HomeNeedle>>,
    ),
    prints: Option<Res<crate::photo::Prints>>,
) -> bool {
    let root_stale = root
        .iter()
        .any(|visibility| *visibility == Visibility::Visible || visibility.is_changed());
    root_stale
        || inventory.is_changed()
        || inventory.floating.is_some()
        || hotbar.iter().any(|hotbar| hotbar.is_changed())
        || !new_cells.is_empty()
        || gestures.is_changed()
        || key_map.is_some_and(|keys| keys.is_changed())
        || focus.is_changed()
        || focus_visible.is_changed()
        || materials.is_changed()
        || needles.0.is_some_and(|needle| needle.is_changed())
        || needles.1.is_some_and(|needle| needle.is_changed())
        || prints.is_some_and(|prints| prints.is_changed())
}

/// Shows every slot in its cell and the floating stack centred on the cursor, or on the focused
/// slot while the focus shows, and selects the cell of the selected hotbar slot, whether the
/// inventory is open or not.
pub fn display_inventory_system(
    inventory: Res<Inventory>,
    world_map: Res<ClientWorldMap>,
    pictures: SlotPictures,
    inventory_root: Query<&Visibility, With<InventoryRoot>>,
    hotbar: Query<&Hotbar>,
    (window, touch): (
        Query<&Window, With<PrimaryWindow>>,
        Option<Res<crate::input::touch::TouchCursor>>,
    ),
    ui_scale: Res<UiScale>,
    (focus, focus_visible): (Res<InputFocus>, Res<InputFocusVisible>),
    (gestures, key_map): (Res<CellGestures>, Option<Res<KeyMap>>),
    player: Query<&Player, With<CurrentPlayerMarker>>,
    slots: Query<(&UiGlobalTransform, &ComputedNode), With<Slot>>,
    mut floating_stack: Query<(&mut Node, &Children), With<FloatingStack>>,
    mut cells: Query<(
        &mut SlotSelected,
        &InventoryCell,
        &mut Tooltip,
        &mut TooltipPicture,
        &Children,
    )>,
    mut counts: SlotCounts,
    mut icons: Query<(&mut ImageNode, &mut Visibility), (With<SlotIcon>, Without<InventoryRoot>)>,
    mut bars: DurabilityBars,
) {
    let is_open = inventory_root
        .single()
        .is_ok_and(|visibility| *visibility == Visibility::Visible);
    let selected = hotbar.single().map(|hotbar| hotbar.selected).ok();
    // A drag over two slots or more shows what it would leave; over one, it is a click
    let creative = player
        .single()
        .is_ok_and(|player| player.game_mode.is_creative());
    let plan = gestures
        .drag
        .filter(|drag| drag.slots.count_ones() > 1)
        .and_then(|drag| {
            planned_drag(
                &inventory,
                &world_map,
                drag.slots,
                drag.one_each(),
                creative,
            )
        });
    let held = match &plan {
        Some(plan) => plan.held,
        None => inventory.floating,
    };

    if let Ok((mut node, children)) = floating_stack.single_mut() {
        let focused_slot = focus
            .get()
            .filter(|_| focus_visible.0)
            .and_then(|focused| slots.get(focused).ok())
            .map(|(transform, slot)| transform.translation * slot.inverse_scale_factor());
        // `Val::Px` is multiplied by the UI scale: the window position is divided by it
        let cursor = || {
            let window = window.single().ok()?;
            let cursor = crate::input::touch::cursor_position(window, touch.as_deref())?;
            Some(cursor / ui_scale.0)
        };
        if let Some(center) = focused_slot.or_else(cursor) {
            let mut top_left = center - SLOT_SIZE / 2.;
            // over the finger, which would hide it
            if touch.as_ref().is_some_and(|touch| touch.0.is_some()) {
                top_left.y -= SLOT_SIZE;
            }
            // A write marks the node changed, which lays the UI out again: only on a move
            if node.left != Val::Px(top_left.x) || node.top != Val::Px(top_left.y) {
                node.left = Val::Px(top_left.x);
                node.top = Val::Px(top_left.y);
            }
        }
        show_stack(
            held,
            theme::text(),
            children,
            &mut counts,
            &mut icons,
            &mut bars,
            &pictures,
        );
    }

    for (mut is_selected, cell, mut tooltip, mut picture, children) in &mut cells {
        is_selected.set_if_neq(SlotSelected(selected == Some(cell.id)));
        // The cells of a closed inventory have no tooltip, and only those of the hotbar are
        // shown: no need to update the others
        if !is_open && cell.id >= MAX_HOTBAR_SLOTS {
            tooltip.set_if_neq(Tooltip::default());
            continue;
        }
        let planned = plan.as_ref().and_then(|plan| {
            let (_, stack) = plan.slots.iter().find(|(slot, _)| *slot == cell.id)?;
            Some(*stack)
        });
        let stack = planned.or_else(|| stack_in(cell.id, &inventory, &world_map));
        // Only the tooltip of a stack, while the inventory is open and nothing is held, shows
        // a hint (`tooltip_of`)
        let hint = if !is_open || stack.is_none() || inventory.floating.is_some() {
            ""
        } else if inventory.has_chest_open() && cell.id < MAX_INVENTORY_SLOTS {
            crate::i18n::tr(HINT_TO_CHEST)
        } else if inventory.open_furnace.is_some() && cell.id < MAX_INVENTORY_SLOTS {
            // A shift-click leaves what neither smelts nor burns
            match stack {
                Some(stack)
                    if smelting_result(stack.item_id).is_some()
                        || fuel_ticks(stack.item_id).is_some() =>
                {
                    crate::i18n::tr(HINT_TO_FURNACE)
                }
                _ => "",
            }
        } else if cell.id < MAX_HOTBAR_SLOTS {
            crate::i18n::tr(HINT_HOTBAR)
        } else if cell.id < MAX_INVENTORY_SLOTS {
            crate::i18n::tr(HINT_BACKPACK)
        } else {
            ""
        };
        let shown = tooltip_of(stack, hint, is_open, &inventory);
        // A photo's tooltip shows its print, and tells who took it and what it shows
        let print = stack.filter(|_| !shown.title.is_empty());
        picture.set_if_neq(TooltipPicture(
            print.and_then(|stack| pictures.print_picture(&stack)),
        ));
        tooltip.set_if_neq(match print.and_then(|stack| pictures.print_lines(&stack)) {
            Some((detail, shows)) => Tooltip {
                detail,
                note: shows,
                ..shown
            },
            None => shown,
        });
        let color = if planned.is_some() {
            theme::accent()
        } else {
            theme::text()
        };
        show_stack(
            stack,
            color,
            children,
            &mut counts,
            &mut icons,
            &mut bars,
            &pictures,
        );
    }
}

/// Shows only the slots of the chest grid the open container uses: the first nine of an ejector,
/// the first five of a funnel (`logistics::container_slots`), and the second half of a large
/// chest only while one is open (`container::large_chest`).
pub fn display_ejector_slots_system(
    inventory: Res<Inventory>,
    world_map: Res<ClientWorldMap>,
    mut cells: Query<(&InventoryCell, &mut Node)>,
) {
    let open = inventory
        .open_chest
        .filter(|_| inventory.open_pack.is_none());
    let used = open
        .and_then(|pos| inventory.chest_map(&world_map.blocks)?.get_block(pos))
        .map_or(chest_slots().len(), |block| {
            shared::world::logistics::container_slots(block.id)
        });
    let large = open
        .zip(inventory.chest_map(&world_map.blocks))
        .is_some_and(|(pos, map)| shared::world::large_chest(map, pos).is_some());
    let last = CHEST_SLOT_START + used as u32;
    for (cell, mut node) in &mut cells {
        let shown = if chest_slots().contains(&cell.id) {
            cell.id < last
        } else if second_half_slots().contains(&cell.id) {
            large
        } else {
            continue;
        };
        let display = if shown { Display::Flex } else { Display::None };
        if node.display != display {
            node.display = display;
        }
    }
}

/// What the cell of `slot` shows: a slot of the open chest or furnace shows what it holds, once
/// the server sent it.
pub(crate) fn stack_in(
    slot: u32,
    inventory: &Inventory,
    world_map: &ClientWorldMap,
) -> Option<ItemStack> {
    if chest_slots().contains(&slot) {
        let chest = match inventory.open_pack {
            Some(pack) => world_map.blocks.packs.get(&pack)?,
            None => {
                // the first half of a large chest
                let open = inventory.open_chest?;
                let map = inventory.chest_map(&world_map.blocks)?;
                let first = shared::world::large_chest(map, open).map_or(open, |(first, _)| first);
                map.container(first)?
            }
        };
        return chest.slots[(slot - CHEST_SLOT_START) as usize];
    }
    if second_half_slots().contains(&slot) {
        let map = inventory.chest_map(&world_map.blocks)?;
        let (_, second) = shared::world::large_chest(map, inventory.open_chest?)?;
        return map.container(second)?.slots[(slot - SECOND_HALF_START) as usize];
    }
    let furnace = || {
        let map = inventory.chest_map(&world_map.blocks)?;
        map.furnace(inventory.open_furnace?)
    };
    match slot {
        FURNACE_INPUT_SLOT => furnace()?.input,
        FURNACE_FUEL_SLOT => furnace()?.fuel,
        FURNACE_OUTPUT_SLOT => furnace()?.output,
        _ => inventory.inner.get(&slot).copied(),
    }
}

/// Draws the panel, a raised bevel on its background, while the inventory is open: closed, only
/// the hotbar shows. Open, the panel stands in the middle of the window, the hotbar its bottom
/// row (#193); closed, the hotbar is back at the bottom.
#[allow(clippy::type_complexity)]
pub fn style_inventory_panel(
    mut inventory_root: Query<(&Visibility, Option<&mut Node>), With<InventoryRoot>>,
    mut panel: Query<(&mut BackgroundColor, &mut BorderColor), With<InventoryDialog>>,
    mut bottom: Query<&mut Node, (With<HudBottom>, Without<InventoryRoot>)>,
    mut hotbar: Query<
        (&mut BackgroundColor, &mut BorderColor),
        (With<Hotbar>, Without<InventoryDialog>),
    >,
) {
    let is_open = inventory_root
        .single()
        .is_ok_and(|(visibility, _)| *visibility == Visibility::Visible);
    lay_out_inventory_root(inventory_root.reborrow());
    let (background, border) = if is_open {
        (theme::panel(), theme::panel_border())
    } else {
        (Color::NONE, BorderColor::all(Color::NONE))
    };
    for (mut panel_background, mut panel_border) in &mut panel {
        panel_background.set_if_neq(BackgroundColor(background));
        panel_border.set_if_neq(border);
    }
    // closed, the hotbar has a frame of its own over the world, as in the mockup of Braise
    let (frame_background, frame_border) = if is_open {
        (Color::NONE, BorderColor::all(Color::NONE))
    } else {
        (theme::side().with_alpha(0.8), theme::panel_border())
    };
    for (mut hotbar_background, mut hotbar_border) in &mut hotbar {
        hotbar_background.set_if_neq(BackgroundColor(frame_background));
        hotbar_border.set_if_neq(frame_border);
    }
    // as much room above as the hotbar leaves below: the middle of the window
    let (justify, top) = if is_open {
        (JustifyContent::Center, px(hud_bottom_padding()))
    } else {
        (JustifyContent::FlexEnd, Val::ZERO)
    };
    for mut node in &mut bottom {
        if node.justify_content != justify || node.padding.top != top {
            node.justify_content = justify;
            node.padding.top = top;
        }
    }
}

/// Shows the title and the section of the open chest, furnace or trade, above the backpack.
pub fn display_crafting_system(
    inventory: Res<Inventory>,
    trade: Option<Res<OpenTrade>>,
    world_map: Option<Res<ClientWorldMap>>,
    mut rows: Query<
        (
            &mut Node,
            Has<ChestGrid>,
            Has<FurnaceRow>,
            Has<TradeGrid>,
            Has<BackpackHeading>,
        ),
        Or<(
            With<ChestGrid>,
            With<FurnaceRow>,
            With<TradeGrid>,
            With<BackpackHeading>,
        )>,
    >,
    mut title: Query<&mut Text, With<InventoryTitle>>,
) {
    let chest_map = world_map
        .as_deref()
        .and_then(|map| inventory.chest_map(&map.blocks));
    // a bay of a hold is called as the hold is
    let opened_block = |at| {
        let map = chest_map?;
        shared::vehicles::cargo::hold_side(map, at)
            .map(|_| shared::world::BlockId::CargoHold)
            .or_else(|| map.get_block(at).map(|block| block.id))
    };
    let name = match (inventory.open_chest, inventory.open_furnace) {
        _ if inventory.open_pack == Some(shared::world::ENDER_CHEST_PACK) => {
            crate::i18n::tr(ENDER_CHEST_TITLE)
        }
        _ if inventory.open_pack.is_some() => crate::i18n::tr(PACK_TITLE),
        (Some(at), _) if opened_block(at) == Some(shared::world::BlockId::CargoHold) => {
            crate::i18n::tr(HOLD_TITLE)
        }
        (Some(at), _)
            if chest_map.is_some_and(|map| shared::world::large_chest(map, at).is_some()) =>
        {
            crate::i18n::tr(LARGE_CHEST_TITLE)
        }
        (Some(_), _) => crate::i18n::tr(CHEST_TITLE),
        (None, Some(at)) => crate::i18n::tr(super::furnace::FurnaceKind::of(chest_map, at).title()),
        (None, None) => crate::i18n::tr(INVENTORY_TITLE),
    };
    let customer_of = trade.as_ref().and_then(|trade| trade.0.as_ref());
    let trade_open = customer_of.is_some();
    let name = customer_of.map_or_else(|| name.to_string(), super::trade_title);
    if let Ok(mut title) = title.single_mut() {
        if title.0 != name {
            title.0 = name;
        }
    }
    let chest_open = inventory.has_chest_open();
    let furnace_open = inventory.open_furnace.is_some();
    let station_open = chest_open || furnace_open || trade_open;
    for (mut node, is_chest, is_furnace, is_trade, is_heading) in &mut rows {
        let shown = if is_heading {
            station_open
        } else if is_trade {
            trade_open
        } else if is_chest {
            chest_open && !trade_open
        } else {
            furnace_open && !trade_open
        };
        let display = match (shown, is_chest || is_trade) {
            (true, true) => Display::Grid,
            (true, false) => Display::Flex,
            (false, _) => Display::None,
        };
        if node.display != display {
            node.display = display;
        }
    }
}

/// The tooltip of a slot holding `stack`: nothing while the inventory is closed, while the cursor
/// holds a stack, or on an empty slot.
fn tooltip_of(
    stack: Option<ItemStack>,
    hint: &str,
    is_open: bool,
    inventory: &Inventory,
) -> Tooltip {
    match stack {
        Some(stack) if is_open && inventory.floating.is_none() => Tooltip {
            title: super::stack_name(&stack),
            about: item_summary(stack.item_id).unwrap_or_default().to_string(),
            detail: match (tool_wear(&stack), far_rules::charges(&stack)) {
                (Some((wear, durability)), _) => durability_detail(wear, durability),
                (None, Some(charges)) => charges_detail(charges),
                (None, None) => count_detail(stack.nb),
            },
            note: notes(&stack),
            hint: hint.to_string(),
        },
        _ => Tooltip::default(),
    }
}

/// What a weapon does, then a line per enchantment of the stack.
fn notes(stack: &ItemStack) -> String {
    let weapon = weapon_notes(stack.item_id);
    let enchantments = stack.enchantments().map(|(enchantment, level)| {
        format!(
            "{}: {}",
            crate::i18n::enchantment_title(enchantment, level),
            crate::i18n::enchantment_effect(enchantment, level)
        )
    });
    let lines: Vec<String> = weapon
        .into_iter()
        .chain(enchantments)
        .chain(potion_note(stack))
        .collect();
    lines.join("\n")
}

/// What a potion gives: its effect, its level and its time, and its modifiers (`shared::world::alchemy`).
fn potion_note(stack: &ItemStack) -> Option<String> {
    use shared::world::alchemy::{potion_effect, Brew};
    let (kind, level, ticks) = potion_effect(stack)?;
    let name = crate::ui::hud::effects::effect_name(kind, level);
    let effect = if kind.is_instant() {
        name
    } else {
        let seconds = ticks.div_ceil(shared::TICKS_PER_SECOND as u32);
        format!("{name} ({})", crate::ui::hud::effects::time_left(seconds))
    };
    let mut lines = vec![trf("inventory.potion", &[("effect", &effect)])];
    let brew = Brew::of(stack.item_type);
    if brew.longer {
        lines.push(tr("inventory.potion.longer").to_string());
    }
    if brew.stronger {
        lines.push(tr("inventory.potion.stronger").to_string());
    }
    Some(lines.join("\n"))
}

/// The blows of a weapon (`melee::WeaponClass`): their damage and their pace, and what the
/// weapon does besides. None for what is no weapon.
fn weapon_notes(item: shared::world::ItemId) -> Vec<String> {
    use shared::players::melee::{Pace, WeaponClass};
    use shared::world::ItemId;
    let class = WeaponClass::of(Some(item));
    // what these do is their summary (`item_summary`)
    let ranged = matches!(item, ItemId::Shield | ItemId::Crossbow | ItemId::Bolt);
    if ranged || !class.melee() {
        return Vec::new();
    }
    let pace = tr(match class.pace() {
        Pace::Quick => "inventory.pace.Quick",
        Pace::Steady => "inventory.pace.Steady",
        Pace::Slow => "inventory.pace.Slow",
    });
    let mut notes = vec![trf(
        "inventory.blow",
        &[("damage", &item.attack_damage()), ("pace", &pace)],
    )];
    if class.sweeps() {
        notes.push(tr("inventory.sweep").to_string());
    }
    if class == WeaponClass::Spear {
        notes.push(tr("inventory.long_reach").to_string());
    }
    if class.breaks_shields() {
        notes.push(tr("inventory.breaks_shields").to_string());
    }
    if class == WeaponClass::Mace {
        notes.push(tr("inventory.heavy_knock_back").to_string());
    }
    if item == ItemId::ThrowingAxe {
        notes.push(tr("inventory.thrown").to_string());
    }
    notes
}

/// The count of a stack in words.
fn count_detail(nb: u32) -> String {
    match nb {
        1 => tr("inventory.one_item").to_string(),
        nb => trf("inventory.items", &[("nb", &nb)]),
    }
}

/// The charges of a portal gun, in words.
fn charges_detail(charges: u32) -> String {
    trf(
        "inventory.charges",
        &[("charges", &charges), ("max", &far_rules::MAX_CHARGES)],
    )
}

/// What is left of a tool, in words.
fn durability_detail(wear: u32, durability: u32) -> String {
    trf(
        "inventory.durability",
        &[
            ("left", &durability.saturating_sub(wear)),
            ("durability", &durability),
        ],
    )
}

/// Shows `stack` with the count, in `count_color`, the icon and the durability bar found among
/// `children`, or hides them.
fn show_stack(
    stack: Option<ItemStack>,
    count_color: Color,
    children: &Children,
    counts: &mut SlotCounts,
    icons: &mut Query<(&mut ImageNode, &mut Visibility), (With<SlotIcon>, Without<InventoryRoot>)>,
    bars: &mut DurabilityBars,
    pictures: &SlotPictures,
) {
    let bar = stack.as_ref().and_then(durability_bar);
    let enchanted = stack.is_some_and(|stack| stack.is_enchanted());
    let count = stack.map(|stack| count_label(stack.nb)).unwrap_or_default();
    // A photo whose print came shows it, in place of its sprite
    let print = stack.and_then(|stack| pictures.print_icon(&stack));
    let sprite = stack
        .filter(|_| print.is_none())
        .and_then(|stack| pictures.sprite(stack.item_id));

    for child in children.iter() {
        if let Ok((mut text, color)) = counts.get_mut(child) {
            if text.0 != count {
                text.0.clone_from(&count);
            }
            if let Some(mut color) = color {
                color.set_if_neq(TextColor(count_color));
            }
        }
        if let Ok((mut image, mut visibility)) = icons.get_mut(child) {
            let shown = match (&sprite, &print) {
                (None, None) => Visibility::Hidden,
                _ => Visibility::Inherited,
            };
            visibility.set_if_neq(shown);
            let source = print.clone().or_else(|| pictures.sprites());
            if let Some(source) = source.filter(|source| image.image != *source) {
                image.image = source;
            }
            if print.is_some() && image.texture_atlas.is_some() {
                image.texture_atlas = None;
            }
            if sprite.is_some() && image.texture_atlas != sprite {
                image.texture_atlas.clone_from(&sprite);
            }
            let tint = if enchanted {
                ENCHANTED_TINT
            } else {
                Color::WHITE
            };
            if image.color != tint {
                image.color = tint;
            }
        }
        if let Ok((mut node, mut color, mut visibility, is_gem)) = bars.get_mut(child) {
            if is_gem {
                visibility.set_if_neq(match enchanted {
                    true => Visibility::Inherited,
                    false => Visibility::Hidden,
                });
                continue;
            }
            let Some((left, bar_color)) = bar else {
                visibility.set_if_neq(Visibility::Hidden);
                continue;
            };
            visibility.set_if_neq(Visibility::Inherited);
            color.set_if_neq(BackgroundColor(bar_color));
            let width = px(ICON_SIZE * left);
            if node.width != width {
                node.width = width;
            }
        }
    }
}
