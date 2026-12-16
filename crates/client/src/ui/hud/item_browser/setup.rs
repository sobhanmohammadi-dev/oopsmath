use std::collections::HashSet;

use crate::i18n::tr;
use accesskit::Role;
use bevy::{
    a11y::AccessibilityNode, input_focus::tab_navigation::TabIndex, picking::hover::Hovered,
    prelude::*, text::EditableText, ui_widgets::Button as UiButton,
};
use shared::world::{ItemCategory, ItemId};

use super::catalog::{catalog, category_detail, CatalogItems, NO_MATCH_HINT};
use super::creative::{TRASH_HINT, TRASH_LABEL};
use super::display::browser_shown;
use super::layout::BrowserLayout;
use super::{
    choose_category, clear_or_leave_search, open_drawer, search_arrow_down, submit_search,
    BookmarkBar, BookmarkRow, BookmarkSlot, BrowserTitle, CatalogGrid, CatalogList, CatalogPart,
    CatalogSlot, CategoryChip, DrawerHandle, ItemBrowser, ItemBrowserState, ItemCount,
    ItemSearchField, ModeFooter, NoMatch, NoMatchHint, NoMatchMessage, TrashSlot,
    ITEM_BROWSER_TITLE, SEARCH_LABEL,
};
use crate::ui::assets::{load_font, MONO_FONT_PATH};
use crate::ui::hud::{item_name, HudBottom, InventoryRoot};
use crate::ui::theme;
use crate::ui::widgets::focus::{ArrowNav, FocusRing};
use crate::ui::widgets::hints::key_cap;
use crate::ui::widgets::list::{ring_room, spawn_scroll_list, ScrollListParts, WheelStep};
use crate::ui::widgets::safe_area::KeepClear;
use crate::ui::widgets::slot::{slot, SlotIcon, SLOT_SIZE};
use crate::ui::widgets::text_field::{set_text, spawn_text_field, TextField};
use crate::ui::widgets::tooltip::Tooltip;
use crate::world::{AtlasWrapper, MaterialResource};

/// The most characters the search field takes.
const SEARCH_MAX_CHARACTERS: usize = 32;
/// The room above and below the label of a chip.
const CHIP_PADDING_Y: f32 = 2.0;
/// The width of the handle of the drawer.
const HANDLE_WIDTH: f32 = 34.0;
/// The room the title takes on the handle, turned a quarter: its width, upright.
const HANDLE_TITLE_LENGTH: f32 = 48.0;

/// A text in the game font.
fn label(text: &str, font: &Handle<Font>, size: f32, color: Color) -> impl Bundle {
    (
        Text::new(text),
        TextFont {
            font: font.clone().into(),
            font_size: px(size).into(),
            ..default()
        },
        TextColor(color),
        Pickable::IGNORE,
    )
}

/// A text to read in the browser, in the text font.
fn prose(text: &str, font: &Handle<Font>, size: f32, color: Color) -> impl Bundle {
    (
        Text::new(text),
        crate::ui::fonts::reading_font(font, size),
        TextColor(color),
        Pickable::IGNORE,
    )
}

/// The icon of the catalog slot of `item`, on its sprite of the items atlas.
fn icon(atlas: &AtlasWrapper, item: ItemId) -> ImageNode {
    ImageNode::from_atlas_image(
        atlas.texture.clone(),
        atlas.sprite(&format!("{item:?}")).unwrap_or_default(),
    )
}

/// Builds the item browser, hidden, in `HudBottom` beside the inventory panel.
pub fn setup_item_browser(
    mut commands: Commands,
    materials: Res<MaterialResource>,
    asset_server: Res<AssetServer>,
    state: Res<ItemBrowserState>,
    bottom: Single<Entity, With<HudBottom>>,
) {
    let Some(atlas) = materials.items.as_ref() else {
        return;
    };
    let font = load_font(&asset_server);
    let glyph_font: Handle<Font> = asset_server.load(MONO_FONT_PATH);

    let panel = commands
        .spawn((
            ItemBrowser,
            KeepClear::Anchored,
            AccessibilityNode(accesskit::Node::new(Role::Group)),
            AccessibleLabel::new(tr(ITEM_BROWSER_TITLE)),
            Node {
                position_type: PositionType::Absolute,
                top: px(theme::space_l()),
                bottom: px(theme::space_l()),
                right: px(theme::space_l()),
                flex_direction: FlexDirection::Column,
                row_gap: px(theme::space_s()),
                padding: UiRect::all(px(theme::space_s())),
                border: UiRect::all(px(theme::bevel_width())),
                ..default()
            },
            BackgroundColor(theme::panel()),
            theme::panel_border(),
            Hovered::default(),
            ArrowNav,
            Visibility::Hidden,
            ChildOf(*bottom),
        ))
        .id();

    commands.spawn((
        Node {
            justify_content: JustifyContent::SpaceBetween,
            align_items: AlignItems::Baseline,
            column_gap: px(theme::space_s()),
            ..default()
        },
        ChildOf(panel),
        children![
            (
                BrowserTitle,
                label(
                    tr(ITEM_BROWSER_TITLE),
                    &font,
                    theme::font_l(),
                    theme::text()
                )
            ),
            (ItemCount, label("", &font, theme::font_s(), theme::muted())),
        ],
    ));

    spawn_handle(&mut commands, *bottom, &font, &glyph_font);
    spawn_search_field(&mut commands, panel, &state, &font, &glyph_font);
    spawn_chips(&mut commands, panel, &font);
    spawn_bookmark_bar(&mut commands, panel, &font);
    spawn_grid(&mut commands, panel, &font);
    spawn_footer(&mut commands, panel, &font, &glyph_font);
    let _ = atlas;
}

/// The footer: in Creative the trash, with its hint; in Survival just the bookmark key.
fn spawn_footer(
    commands: &mut Commands,
    panel: Entity,
    font: &Handle<Font>,
    glyph_font: &Handle<Font>,
) {
    let footer = commands
        .spawn((
            Node {
                flex_direction: FlexDirection::Column,
                padding: UiRect::top(px(theme::space_s())),
                border: UiRect::top(px(theme::bevel_width())),
                ..default()
            },
            BorderColor::all(theme::bevel_lo()),
            Pickable::IGNORE,
            ChildOf(panel),
        ))
        .id();
    let survival = commands
        .spawn((
            ModeFooter(true),
            Node {
                flex_wrap: FlexWrap::Wrap,
                align_items: AlignItems::Center,
                column_gap: px(theme::space_xs()),
                row_gap: px(theme::space_xs()),
                ..default()
            },
            Pickable::IGNORE,
            ChildOf(footer),
        ))
        .id();
    commands.spawn((
        key_cap("A", font.clone(), glyph_font.clone()),
        ChildOf(survival),
    ));
    commands.spawn((
        prose(
            tr("browser.footer.bookmark"),
            font,
            theme::font_s(),
            theme::muted(),
        ),
        ChildOf(survival),
    ));

    let creative = commands
        .spawn((
            ModeFooter(false),
            Node {
                display: Display::None,
                align_items: AlignItems::Center,
                column_gap: px(theme::space_s()),
                ..default()
            },
            Pickable::IGNORE,
            ChildOf(footer),
        ))
        .id();
    commands
        .spawn((
            TrashSlot,
            slot(tr(TRASH_LABEL), None, ImageNode::default(), font.clone()),
            ChildOf(creative),
        ))
        .with_child((
            label("X", font, theme::font_l(), theme::danger()),
            Node {
                position_type: PositionType::Absolute,
                ..default()
            },
        ));
    commands.spawn((
        prose(tr(TRASH_HINT), font, theme::font_s(), theme::muted()),
        ChildOf(creative),
    ));
}

/// The handle of the drawer, at mid-height of the right edge.
fn spawn_handle(
    commands: &mut Commands,
    bottom: Entity,
    font: &Handle<Font>,
    glyph_font: &Handle<Font>,
) {
    commands
        .spawn((
            DrawerHandle,
            UiButton,
            AccessibleLabel::new(tr(ITEM_BROWSER_TITLE)),
            TabIndex(-1),
            FocusRing,
            Hovered::default(),
            Node {
                position_type: PositionType::Absolute,
                right: px(0),
                top: percent(50),
                width: px(HANDLE_WIDTH),
                flex_direction: FlexDirection::Column,
                align_items: AlignItems::Center,
                row_gap: px(theme::space_s()),
                padding: UiRect::vertical(px(theme::space_s())),
                border: UiRect {
                    left: px(theme::bevel_width()),
                    right: px(0),
                    top: px(theme::bevel_width()),
                    bottom: px(theme::bevel_width()),
                },
                ..default()
            },
            UiTransform::from_translation(Val2::percent(0.0, -50.0)),
            BackgroundColor(theme::panel()),
            theme::panel_border(),
            Visibility::Hidden,
            ChildOf(bottom),
            children![
                key_cap("B", font.clone(), glyph_font.clone()),
                (
                    Node {
                        width: px(theme::font_s()),
                        height: px(HANDLE_TITLE_LENGTH),
                        ..default()
                    },
                    Pickable::IGNORE,
                    children![(
                        label(tr(ITEM_BROWSER_TITLE), font, theme::font_s(), theme::text()),
                        Node {
                            position_type: PositionType::Absolute,
                            left: percent(50),
                            top: percent(50),
                            ..default()
                        },
                        UiTransform {
                            translation: Val2::percent(-50.0, -50.0),
                            rotation: Rot2::degrees(90.0),
                            ..default()
                        },
                    )],
                ),
            ],
        ))
        .observe(open_drawer);
}

/// The search field, holding the search of the state, with a `/` key cap at its right end.
fn spawn_search_field(
    commands: &mut Commands,
    panel: Entity,
    state: &ItemBrowserState,
    font: &Handle<Font>,
    glyph_font: &Handle<Font>,
) {
    let field = spawn_text_field(
        commands,
        &TextField {
            label: tr(SEARCH_LABEL),
            placeholder: tr(SEARCH_LABEL),
            max_characters: Some(SEARCH_MAX_CHARACTERS),
            font: crate::ui::fonts::TEXT_FONT,
            font_size: theme::font_s(),
            reserve_error: false,
        },
    );
    commands
        .entity(field.root)
        .insert((CatalogPart, ChildOf(panel)));
    commands
        .entity(field.frame)
        .entry::<Node>()
        .and_modify(|mut node| node.align_items = AlignItems::Center);
    commands.spawn((
        key_cap("/", font.clone(), glyph_font.clone()),
        ChildOf(field.frame),
    ));
    let mut input = commands.entity(field.input);
    input
        .insert(ItemSearchField)
        .observe(submit_search)
        .observe(search_arrow_down)
        .observe(clear_or_leave_search);
    if !state.query.is_empty() {
        let query = state.query.clone();
        input
            .entry::<EditableText>()
            .and_modify(move |mut text| set_text(&mut text, &query));
    }
}

/// The label of the bookmarks, and of their row.
pub const BOOKMARKS_LABEL: &str = "browser.bookmarks";

/// The category chips, All first, then each category in order.
fn spawn_chips(commands: &mut Commands, panel: Entity, font: &Handle<Font>) {
    let row = commands
        .spawn((
            AccessibilityNode(accesskit::Node::new(Role::Toolbar)),
            AccessibleLabel::new(tr("browser.categories")),
            CatalogPart,
            Node {
                flex_shrink: 0.0,
                flex_wrap: FlexWrap::Wrap,
                column_gap: px(theme::space_xs()),
                row_gap: px(theme::space_xs()),
                ..default()
            },
            ChildOf(panel),
        ))
        .id();
    let chips = std::iter::once(None).chain(ItemCategory::ALL.map(Some));
    for category in chips {
        let name = category.map_or(tr("browser.all"), crate::i18n::category_name);
        commands
            .spawn((
                UiButton,
                AccessibleLabel::new(name),
                CategoryChip(category),
                TabIndex(0),
                FocusRing,
                Hovered::default(),
                Node {
                    flex_shrink: 0.0,
                    padding: UiRect::axes(px(theme::space_xs()), px(CHIP_PADDING_Y)),
                    border: UiRect::all(px(theme::bevel_width())),
                    ..default()
                },
                BackgroundColor(theme::raise()),
                theme::panel_border(),
                ChildOf(row),
                children![label(name, font, theme::font_s(), theme::muted())],
            ))
            .observe(choose_category);
    }
}

/// The slot of `item` in the catalog, in `parent`: the grid or the row of bookmarks.
pub(super) fn spawn_catalog_slot(
    commands: &mut Commands,
    parent: Entity,
    item: ItemId,
    atlas: &AtlasWrapper,
    font: &Handle<Font>,
) -> Entity {
    let name = item_name(item);
    commands
        .spawn((
            CatalogSlot(item),
            Tooltip {
                title: name.clone(),
                about: crate::i18n::item_summary(item)
                    .unwrap_or_default()
                    .to_string(),
                detail: category_detail(item),
                note: String::new(),
                hint: String::new(),
            },
            slot(&name, None, icon(atlas, item), font.clone()),
            ChildOf(parent),
        ))
        .id()
}

/// The most slots of the catalog made in a frame.
const SLOTS_PER_FRAME: usize = 48;

/// Gives the catalog a slot per item while the browser shows, and none while it is hidden.
#[allow(clippy::type_complexity, clippy::too_many_arguments)]
pub fn keep_catalog_slots(
    mut commands: Commands,
    materials: Res<MaterialResource>,
    asset_server: Res<AssetServer>,
    layout: Res<BrowserLayout>,
    state: Res<ItemBrowserState>,
    inventory_root: Query<&Visibility, With<InventoryRoot>>,
    mut done: Local<Option<bool>>,
    grid: Single<Entity, With<CatalogGrid>>,
    slots: Query<(Entity, &CatalogSlot), (Without<BookmarkSlot>,)>,
    fixed: Option<Res<CatalogItems>>,
) {
    let open = matches!(inventory_root.single(), Ok(&Visibility::Visible));
    let shown = browser_shown(open, &layout, &state);
    if *done == Some(shown) {
        return;
    }
    if !shown {
        for (slot, ..) in &slots {
            commands.entity(slot).despawn();
        }
        *done = Some(false);
        return;
    }
    let Some(atlas) = materials.items.as_ref() else {
        return;
    };
    let listed: HashSet<ItemId> = slots.iter().map(|(_, slot)| slot.0).collect();
    let font = load_font(&asset_server);
    let items = fixed.map_or_else(catalog, |fixed| fixed.0.clone());
    let missing: Vec<ItemId> = items
        .into_iter()
        .filter(|item| !listed.contains(item))
        .collect();
    for &item in missing.iter().take(SLOTS_PER_FRAME) {
        spawn_catalog_slot(&mut commands, *grid, item, atlas, &font);
    }
    *done = Some(missing.len() <= SLOTS_PER_FRAME);
}

/// The bookmarks, hidden until there is one.
fn spawn_bookmark_bar(commands: &mut Commands, panel: Entity, font: &Handle<Font>) {
    let name = tr(BOOKMARKS_LABEL);
    commands.spawn((
        BookmarkBar,
        Node {
            display: Display::None,
            flex_shrink: 0.0,
            flex_direction: FlexDirection::Column,
            row_gap: px(theme::space_xs()),
            ..default()
        },
        ChildOf(panel),
        children![
            prose(name, font, theme::font_s(), theme::muted()),
            (
                BookmarkRow,
                AccessibilityNode(accesskit::Node::new(Role::Grid)),
                AccessibleLabel::new(name),
                Node {
                    flex_wrap: FlexWrap::Wrap,
                    column_gap: px(theme::space_xs()),
                    row_gap: px(theme::space_xs()),
                    padding: UiRect::horizontal(px(ring_room())),
                    ..default()
                },
            ),
        ],
    ));
}

/// The scrolling grid of the catalog, and what it says when nothing matches.
fn spawn_grid(commands: &mut Commands, panel: Entity, font: &Handle<Font>) {
    let ScrollListParts { frame, well, list } =
        spawn_scroll_list(commands, WheelStep::Px(SLOT_SIZE + theme::space_xs()));
    commands
        .entity(frame)
        .insert((CatalogPart, CatalogList, Hovered::default(), ChildOf(panel)));
    commands
        .entity(well)
        .insert((BackgroundColor(Color::NONE), BorderColor::all(Color::NONE)));
    commands
        .entity(well)
        .entry::<Node>()
        .and_modify(|mut node| node.border = UiRect::ZERO);
    commands.spawn((
        CatalogGrid,
        AccessibilityNode(accesskit::Node::new(Role::Grid)),
        AccessibleLabel::new(tr(ITEM_BROWSER_TITLE)),
        Node {
            display: Display::Grid,
            grid_template_columns: RepeatedGridTrack::px(1, SLOT_SIZE),
            row_gap: px(theme::space_xs()),
            column_gap: px(theme::space_xs()),
            padding: UiRect::vertical(px(ring_room())),
            ..default()
        },
        ChildOf(list),
    ));
    commands.spawn((
        NoMatch,
        Node {
            display: Display::None,
            flex_direction: FlexDirection::Column,
            row_gap: px(theme::space_xs()),
            padding: UiRect::vertical(px(theme::space_s())),
            ..default()
        },
        ChildOf(list),
        children![
            (
                NoMatchMessage,
                prose("", font, theme::font_s(), theme::text())
            ),
            (
                NoMatchHint,
                prose(tr(NO_MATCH_HINT), font, theme::font_s(), theme::muted())
            ),
        ],
    ));
}
