//! The buttons of the touch controls, drawn over the game while the fingers play: the joystick
//! where the thumb lands, the two action buttons under the other one, named after what they do
//! with what is held (`gesture::strike_verb`, `use_verb`), Jump, Sneak and what is of use now
//! around them, the inventory beside the hotbar, the chat, the pause and a group of the less used
//! actions at the top, and a close button over the open inventory, which has none of its own.
//! Sized in units (`gesture::unit`), so that they keep the size of a thumb on any screen.

use std::f32::consts::TAU;

use accesskit::Role;
use bevy::{
    a11y::AccessibilityNode,
    camera::visibility::VisibilitySystems,
    ecs::system::SystemParam,
    prelude::*,
    ui::{UiGlobalTransform, UiSystems},
};

use super::controls::Fingers;
use super::gesture::{self, Verb, STICK_RADIUS};
use super::icons::{TouchIcon, TouchIcons};
use super::settings::TouchSettings;
use super::situation::{Seat, Situation};
use super::{ActiveInput, Mode};
use crate::i18n::tr;
use crate::input::data::GameAction;
use crate::network::session::SessionOrigin;
use crate::state::GameState;
use crate::ui::assets::FONT_PATH;
use crate::ui::hud::corner::{foot_of, TopLeftColumn, TopRightColumn};
use crate::ui::hud::hotbar::Hotbar;
use crate::ui::hud::minimap::MinimapDetail;
use crate::ui::hud::sidebar::SidebarRoot;
use crate::ui::hud::{setup_inventory, InventoryRoot, SpawnHud};
use crate::ui::settings::InterfaceSettings;
use crate::ui::theme;
use crate::ui::widgets::safe_area::SafeArea;
use crate::ui::widgets::slot::slot_node;

/// The side of the buttons at the top, in units, the room between two, and between them and the
/// edges of the window.
const SMALL: f32 = 12.0;
const GAP: f32 = 2.0;
/// The side of the button of the quick moves, in units.
const QUICK_MOVE: f32 = 16.0;
const EDGE: f32 = 4.0;
/// The size of a button of the group of More, in units, and how many stand in a row.
const MORE_SIZE: Vec2 = Vec2::new(27.0, 11.0);
const MORE_COLUMNS: usize = 3;
/// The side of the knob of the joystick, in units.
const KNOB: f32 = 10.0;
/// The share of a button its icon takes, with its name under it and alone.
const ICON_SHARE: f32 = 0.44;
const LONE_ICON_SHARE: f32 = 0.52;
/// The height of the names on the buttons, in units.
const NAME: f32 = 2.7;
/// The side of the ring of progress around a finger on the world, in units, and how thick the
/// ring is, in logical pixels.
const FINGER_RING: f32 = 30.0;
const RING: f32 = 5.0;
/// How much smaller a button pressed is drawn: it gives under the finger.
const PRESSED: f32 = 0.93;

/// A button of the touch controls, and what it does.
#[derive(Component, Clone, Copy, Debug, PartialEq, Eq)]
pub enum TouchButton {
    /// Holds the left button: breaks, strikes.
    Strike,
    /// Holds the right button: uses, places, guards, draws, eats.
    Use,
    /// Jumps, held; flies up in flight. Tapped twice, it flies, as the key does.
    Jump,
    /// Sneaks, a tap on and a tap off on foot, or while it is held; flies down while held in
    /// flight; gets off a seat.
    Sneak,
    /// Slides, rolls or dodges, while one of them can be.
    Slide,
    /// Sinks, held, at the helm of a vehicle.
    Sink,
    Inventory,
    Chat,
    Pause,
    /// Opens and closes the group of the less used actions (`MORE`).
    More,
    /// Holds the spell wheel open, while a staff is in hand: the finger goes on toward a glyph.
    SpellWheel,
    /// The active accessory, held: its slot beside the hotbar is the button.
    Accessory,
    /// Closes the open inventory, as Escape does.
    Close,
    /// While on, over the open inventory, a tap sends a stack to the other side, as Shift+click.
    QuickMove,
    /// An action by its name: those of the group of More, and those of a player who watches.
    Action(GameAction),
}

/// How a button presses the key of its action.
pub(super) enum Press {
    /// Down while the finger is.
    Held(GameAction),
    /// A mouse button, down while the finger is.
    Click(MouseButton),
    /// For a frame, when the finger lands.
    Tap(GameAction),
    /// Something of the touch controls themselves (`Fingers`).
    Own,
}

/// The actions of the group of More, in its order, those of use now only (`more_shows`).
pub(super) const MORE: [GameAction; 17] = [
    GameAction::Drop,
    GameAction::SwapHands,
    GameAction::ToggleViewMode,
    GameAction::OpenMap,
    GameAction::OpenCodex,
    GameAction::Zoom,
    GameAction::ToggleFlyMode,
    GameAction::ToggleDampeners,
    GameAction::RollLeft,
    GameAction::RollRight,
    GameAction::LockTarget,
    GameAction::FreeLook,
    GameAction::Stage,
    GameAction::Couple,
    GameAction::PowerView,
    GameAction::Mirror,
    GameAction::TalkToClaude,
];

/// Whether the group of More shows `action` now.
fn more_shows(action: GameAction, situation: &Situation, origin: Option<&SessionOrigin>) -> bool {
    let ship = situation.seat == Some(Seat::Ship);
    match action {
        GameAction::ToggleFlyMode => situation.can_fly && situation.seat.is_none(),
        GameAction::ToggleDampeners => ship || situation.jetpack,
        GameAction::RollLeft
        | GameAction::RollRight
        | GameAction::LockTarget
        | GameAction::FreeLook => ship,
        // on the pad a ship is at the helm of a vehicle still
        GameAction::Stage | GameAction::Couple => {
            situation.near_ship && (ship || situation.seat == Some(Seat::Helm))
        }
        GameAction::PowerView => situation.near_ship,
        GameAction::Mirror => situation.near_ship && situation.seat.is_none(),
        // its pilot's hands are on the controls
        GameAction::Drop | GameAction::SwapHands => !ship,
        // Claude plays in the worlds of this device only (`claude::ask`)
        GameAction::TalkToClaude => origin.is_some_and(SessionOrigin::is_world),
        _ => true,
    }
}

impl TouchButton {
    pub(super) fn press(self) -> Press {
        use GameAction as A;
        match self {
            Self::Strike => Press::Click(MouseButton::Left),
            Self::Use => Press::Click(MouseButton::Right),
            Self::Jump => Press::Held(A::Jump),
            Self::Slide => Press::Held(A::SlideOrRoll),
            Self::Sink => Press::Held(A::FlyDown),
            Self::SpellWheel => Press::Held(A::SpellWheel),
            Self::Accessory => Press::Held(A::UseAccessory),
            Self::Inventory => Press::Tap(A::ToggleInventory),
            Self::Chat => Press::Tap(A::OpenChat),
            Self::Pause | Self::Close => Press::Tap(A::Escape),
            // held or toggled in flight and at a helm, on foot, zooming; a drop takes its time
            Self::Sneak | Self::More | Self::QuickMove | Self::Action(A::Zoom | A::Drop) => {
                Press::Own
            }
            Self::Action(action @ (A::RollLeft | A::RollRight | A::FreeLook)) => {
                Press::Held(action)
            }
            Self::Action(action) => Press::Tap(action),
        }
    }

    /// Whether it stands in the group of More.
    fn in_more(self) -> bool {
        matches!(self, Self::Action(action) if MORE.contains(&action))
    }

    /// Whether a finger that goes on from the button turns the view: one thumb strikes, or
    /// jumps, and aims.
    pub(super) fn turns_the_view(self) -> bool {
        matches!(
            self,
            Self::Strike | Self::Use | Self::Jump | Self::SpellWheel | Self::Accessory
        )
    }

    /// What it does and its icon, in `situation`.
    fn verb(self, situation: &Situation) -> Verb {
        let verb = |label, icon| Verb { label, icon };
        let seated = situation.seat.is_some();
        match self {
            Self::Strike => gesture::strike_verb(situation),
            Self::Use => gesture::use_verb(situation),
            Self::Jump
                if situation.flying || matches!(situation.seat, Some(Seat::Helm | Seat::Ship)) =>
            {
                verb("touch.up", TouchIcon::Jump)
            }
            Self::Jump => verb("touch.jump", TouchIcon::Jump),
            Self::Sneak if seated => verb("touch.get_off", TouchIcon::GetOff),
            Self::Sneak if situation.flying => verb("touch.down", TouchIcon::Sneak),
            Self::Sneak => verb("touch.sneak", TouchIcon::Sneak),
            Self::Sink => verb("touch.down", TouchIcon::Sneak),
            Self::Slide => verb("touch.slide", TouchIcon::Slide),
            Self::SpellWheel => verb("touch.spell_wheel", TouchIcon::Spark),
            Self::Accessory => verb("touch.accessory", TouchIcon::Spark),
            Self::Inventory => verb("touch.inventory", TouchIcon::Bag),
            Self::Chat => verb("touch.chat", TouchIcon::Chat),
            Self::Pause => verb("touch.pause", TouchIcon::Pause),
            Self::More => verb("touch.more", TouchIcon::More),
            Self::Close => verb("touch.close", TouchIcon::Close),
            Self::QuickMove => verb("touch.quick_move", TouchIcon::Next),
            Self::Action(action) => match action {
                GameAction::Drop => verb("touch.drop", TouchIcon::More),
                GameAction::SwapHands => verb("touch.swap_hands", TouchIcon::More),
                GameAction::ToggleViewMode => verb("touch.view", TouchIcon::More),
                GameAction::OpenMap => verb("touch.map", TouchIcon::More),
                GameAction::OpenCodex => verb("touch.journal", TouchIcon::More),
                GameAction::Zoom => verb("touch.zoom", TouchIcon::More),
                GameAction::ToggleFlyMode => verb("touch.fly", TouchIcon::More),
                GameAction::ToggleDampeners => verb("touch.dampeners", TouchIcon::More),
                GameAction::RollLeft => verb("touch.roll_left", TouchIcon::More),
                GameAction::RollRight => verb("touch.roll_right", TouchIcon::More),
                GameAction::LockTarget => verb("touch.lock", TouchIcon::More),
                GameAction::FreeLook => verb("touch.free_look", TouchIcon::More),
                GameAction::Stage => verb("touch.stage", TouchIcon::More),
                GameAction::Couple => verb("touch.couple", TouchIcon::More),
                GameAction::PowerView => verb("touch.power_view", TouchIcon::More),
                GameAction::Mirror => verb("touch.mirror", TouchIcon::More),
                GameAction::TalkToClaude => verb("touch.claude", TouchIcon::More),
                GameAction::SpectatePrevious => {
                    verb("touch.spectate_previous", TouchIcon::Previous)
                }
                _ => verb("touch.spectate_next", TouchIcon::Next),
            },
        }
    }

    /// Where the button stands in `situation`, if it is of use: from the bottom corner of the
    /// side of the thumb that acts, in units, and its side; `None` for those placed elsewhere.
    fn spot(self, situation: &Situation) -> Option<Option<Spot>> {
        let at = |x, y, side| Some(Spot { x, y, side });
        const FIRST: Option<Spot> = Some(Spot {
            x: 8.0,
            y: 31.0,
            side: 18.5,
        });
        const SECOND: Option<Spot> = Some(Spot {
            x: 29.0,
            y: 21.0,
            side: 15.5,
        });
        let low = at(27.0, 4.0, 14.0);
        let aside = at(47.0, 18.0, 14.0);
        let helm = matches!(situation.seat, Some(Seat::Helm | Seat::Ship));
        let use_first = gesture::use_comes_first(situation);
        Some(match self {
            Self::Jump => at(5.0, 7.0, 19.0),
            Self::Strike | Self::Use if situation.watching => None,
            Self::Strike if use_first => SECOND,
            Self::Use if use_first => FIRST,
            Self::Strike => FIRST,
            Self::Use => SECOND,
            Self::Action(GameAction::SpectateNext) if situation.watching => FIRST,
            Self::Action(GameAction::SpectatePrevious) if situation.watching => SECOND,
            Self::Action(GameAction::SpectateNext | GameAction::SpectatePrevious) => None,
            Self::Sneak if helm => aside,
            Self::Sneak => low,
            Self::Sink => low.filter(|_| helm),
            Self::Slide => aside.filter(|_| situation.slides),
            Self::SpellWheel => at(28.5, 38.5, 14.0).filter(|_| {
                situation
                    .main
                    .is_some_and(shared::players::spells::is_staff)
            }),
            _ => return None,
        })
    }

    /// The buttons placed by `spot`.
    const PLACED: [Self; 9] = [
        Self::Jump,
        Self::Sneak,
        Self::Sink,
        Self::Strike,
        Self::Use,
        Self::Slide,
        Self::SpellWheel,
        Self::Action(GameAction::SpectateNext),
        Self::Action(GameAction::SpectatePrevious),
    ];
}

/// Where a button stands (`TouchButton::spot`).
#[derive(Clone, Copy, Debug, PartialEq)]
struct Spot {
    x: f32,
    y: f32,
    side: f32,
}

/// The icon and the name drawn on a button, its children.
#[derive(Component, Clone, Copy)]
struct Face {
    icon: Option<Entity>,
    name: Option<Entity>,
}

/// The ring of the joystick, and its knob.
#[derive(Component)]
pub struct StickRing;
#[derive(Component)]
struct StickKnob;

/// The ring that fills around the finger, or the button, held to break, eat, draw or charge.
#[derive(Component)]
struct ProgressRing;

/// The row of the buttons at the top, beside the minimap.
#[derive(Component)]
struct TopRow;

/// The group of More, a grid of named buttons under the row.
#[derive(Component)]
struct MoreGroup;

pub(super) fn plugin(app: &mut App) {
    app.init_resource::<TouchIcons>()
        .add_systems(SpawnHud, spawn_touch_overlay.after(setup_inventory))
        .add_systems(
            PostUpdate,
            (
                (show_touch_buttons, name_the_buttons).chain(),
                place_the_stick,
                fill_the_ring.after(show_touch_buttons),
                make_room,
                place_the_top_row,
            )
                .before(UiSystems::Layout)
                .before(VisibilitySystems::VisibilityPropagate)
                .run_if(in_state(GameState::Game)),
        );
}

/// The look of a round button: translucent, with a light rim. Its size is `show_touch_buttons`'.
fn round() -> Node {
    Node {
        position_type: PositionType::Absolute,
        flex_direction: FlexDirection::Column,
        justify_content: JustifyContent::Center,
        align_items: AlignItems::Center,
        border: UiRect::all(px(theme::bevel_width())),
        border_radius: BorderRadius::MAX,
        ..default()
    }
}

/// What a button shows on it.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Shows {
    Icon,
    Name,
    Both,
}

/// Spawns a button of the touch controls under `parent`: hidden until `show_touch_buttons` shows
/// it, and not pickable, the fingers being followed by `controls`.
fn spawn_button(
    commands: &mut Commands,
    parent: Entity,
    kind: TouchButton,
    node: Node,
    shows: Shows,
    font: &Handle<Font>,
) -> Entity {
    let verb = kind.verb(&Situation::default());
    let name = match kind {
        TouchButton::Action(action) => format!("Touch {action:?}"),
        kind => format!("Touch {kind:?}"),
    };
    let button = commands
        .spawn((
            kind,
            Name::new(name),
            AccessibilityNode(accesskit::Node::new(Role::Button)),
            AccessibleLabel::new(tr(verb.label)),
            node,
            BackgroundColor(theme::panel()),
            BorderColor::all(theme::bevel_hi()),
            UiTransform::default(),
            Pickable::IGNORE,
            Visibility::Hidden,
            ChildOf(parent),
        ))
        .id();
    let icon = (shows != Shows::Name).then(|| {
        let share = if shows == Shows::Both {
            ICON_SHARE
        } else {
            LONE_ICON_SHARE
        };
        commands
            .spawn((
                ImageNode::default(),
                Node {
                    width: percent(share * 100.0),
                    ..default()
                },
                Pickable::IGNORE,
                ChildOf(button),
            ))
            .id()
    });
    let name = (shows != Shows::Icon).then(|| {
        commands
            .spawn((
                Text::new(tr(verb.label)),
                TextFont {
                    font: font.clone().into(),
                    ..default()
                },
                TextColor(theme::text()),
                TextShadow {
                    offset: Vec2::splat(1.0),
                    color: theme::bevel_lo(),
                },
                TextLayout::no_wrap(),
                Pickable::IGNORE,
                ChildOf(button),
            ))
            .id()
    });
    commands.entity(button).insert(Face { icon, name });
    button
}

/// Spawns the buttons of the touch controls, hidden, with the HUD: the inventory's at the left
/// of the hotbar, the others over the whole window.
pub fn spawn_touch_overlay(
    mut commands: Commands,
    assets: Res<AssetServer>,
    hotbar: Query<Entity, With<Hotbar>>,
) {
    let font: Handle<Font> = assets.load(FONT_PATH);
    let root = commands
        .spawn((
            Name::new("Touch controls"),
            Node {
                position_type: PositionType::Absolute,
                width: percent(100),
                height: percent(100),
                ..default()
            },
            // over the HUD, under the dialogs, which hide it
            GlobalZIndex(1),
            Pickable::IGNORE,
            DespawnOnExit(GameState::Game),
        ))
        .id();

    commands.spawn((
        StickRing,
        Name::new("Touch joystick"),
        round(),
        BackgroundColor(theme::panel()),
        BorderColor::all(theme::bevel_hi()),
        Pickable::IGNORE,
        Visibility::Hidden,
        ChildOf(root),
        children![(
            StickKnob,
            Node {
                position_type: PositionType::Absolute,
                border_radius: BorderRadius::MAX,
                ..default()
            },
            BackgroundColor(theme::text()),
            Pickable::IGNORE,
        )],
    ));
    commands.spawn((
        ProgressRing,
        Name::new("Touch progress"),
        Node {
            border: UiRect::all(px(RING)),
            ..round()
        },
        BorderGradient(Vec::new()),
        Pickable::IGNORE,
        Visibility::Hidden,
        // over the buttons
        ZIndex(1),
        ChildOf(root),
    ));
    for kind in TouchButton::PLACED {
        spawn_button(&mut commands, root, kind, round(), Shows::Both, &font);
    }
    for (kind, shows) in [
        (TouchButton::Close, Shows::Icon),
        (TouchButton::QuickMove, Shows::Both),
    ] {
        let button = spawn_button(&mut commands, root, kind, round(), shows, &font);
        // over the open inventory
        commands.entity(button).insert(GlobalZIndex(10));
    }

    // The row at the top: More, Chat, Pause, its right end placed by `place_the_top_row`
    let row = commands
        .spawn((
            TopRow,
            Node {
                position_type: PositionType::Absolute,
                ..default()
            },
            Pickable::IGNORE,
            ChildOf(root),
        ))
        .id();
    for kind in [TouchButton::More, TouchButton::Chat, TouchButton::Pause] {
        let node = Node {
            position_type: PositionType::Relative,
            ..round()
        };
        spawn_button(&mut commands, row, kind, node, Shows::Icon, &font);
    }
    let group = commands
        .spawn((
            MoreGroup,
            Node {
                position_type: PositionType::Absolute,
                flex_wrap: FlexWrap::Wrap,
                right: px(0.0),
                justify_content: JustifyContent::FlexEnd,
                ..default()
            },
            Pickable::IGNORE,
            ChildOf(row),
        ))
        .id();
    for action in MORE {
        let node = Node {
            position_type: PositionType::Relative,
            border_radius: BorderRadius::all(px(theme::space_s())),
            ..round()
        };
        let kind = TouchButton::Action(action);
        spawn_button(&mut commands, group, kind, node, Shows::Name, &font);
    }

    // The inventory at the left end of the hotbar, as the active accessory is at its right
    if let Ok(hotbar) = hotbar.single() {
        let node = Node {
            position_type: PositionType::Absolute,
            right: percent(100.),
            bottom: px(0.),
            margin: UiRect::right(px(theme::space_m())),
            justify_content: JustifyContent::Center,
            align_items: AlignItems::Center,
            border: UiRect::all(px(theme::bevel_width())),
            border_radius: BorderRadius::all(px(theme::space_s())),
            ..slot_node()
        };
        let kind = TouchButton::Inventory;
        spawn_button(&mut commands, hotbar, kind, node, Shows::Icon, &font);
    }
}

/// What the touch controls look like, from the settings, the window and its notch.
#[derive(SystemParam)]
struct Look<'w, 's> {
    window: Query<'w, 's, &'static Window, With<bevy::window::PrimaryWindow>>,
    ui_scale: Res<'w, UiScale>,
    settings: Option<Res<'w, InterfaceSettings>>,
    safe: Res<'w, SafeArea>,
}

impl Look<'_, '_> {
    fn settings(&self) -> TouchSettings {
        self.settings
            .as_ref()
            .map_or_else(TouchSettings::default, |settings| settings.touch)
            .bounded()
    }

    /// The UI scale, a logical pixel of the window being that many of the UI's.
    fn scale(&self) -> f32 {
        self.ui_scale.0.max(0.01)
    }

    /// A unit of the buttons, in pixels of the UI.
    fn unit(&self) -> Option<f32> {
        let window = self.window.single().ok()?;
        Some(gesture::unit(window) * self.settings().button_size / self.scale())
    }

    /// The insets of the notch, left, top, right and bottom, in pixels of the UI.
    fn insets(&self) -> [f32; 4] {
        let scale = self.window.single().map_or(1.0, Window::scale_factor) * self.scale();
        let SafeArea {
            left,
            top,
            right,
            bottom,
        } = *self.safe;
        [left, top, right, bottom].map(|inset| inset / scale.max(0.01))
    }
}

/// Shows the buttons of the touch controls that are of use now, where they stand, and lights
/// those a finger holds and those that are on.
#[allow(clippy::type_complexity, clippy::too_many_arguments)]
fn show_touch_buttons(
    (fingers, situation): (Res<Fingers>, Res<Situation>),
    look: Look,
    origin: Option<Res<SessionOrigin>>,
    inventory: Query<&Visibility, (With<InventoryRoot>, Without<TouchButton>)>,
    mut buttons: Query<
        (
            &TouchButton,
            &mut Visibility,
            &mut Node,
            &mut BorderColor,
            &mut BackgroundColor,
            &mut UiTransform,
        ),
        Without<InventoryRoot>,
    >,
) {
    let Some(unit) = look.unit() else {
        return;
    };
    let settings = look.settings();
    let [left, top, right, bottom] = look.insets();
    let playing = fingers.mode() == Mode::Play;
    let inventory_open = inventory
        .single()
        .is_ok_and(|visibility| *visibility == Visibility::Visible);
    for (kind, mut visibility, mut node, mut border, mut background, mut transform) in &mut buttons
    {
        let mut wanted = node.clone();
        let held = fingers.holds(*kind);
        let shown = if let Some(spot) = kind.spot(&situation) {
            if let Some(spot) = spot {
                let side = px(spot.side * unit);
                (wanted.width, wanted.height) = (side, side);
                wanted.bottom = px(spot.y * unit + bottom);
                let edge = if settings.left_handed { left } else { right };
                let across = px(spot.x * unit + edge);
                (wanted.left, wanted.right) = if settings.left_handed {
                    (across, Val::Auto)
                } else {
                    (Val::Auto, across)
                };
            }
            // a button held stays until it is let go, whatever comes of it
            playing && (spot.is_some() || held)
        } else {
            match kind {
                TouchButton::Close => {
                    wanted.left = px(EDGE * unit + left);
                    wanted.top = px(EDGE * unit + top);
                    (wanted.width, wanted.height) = (px(SMALL * unit), px(SMALL * unit));
                    fingers.mode() == Mode::Dialog && inventory_open
                }
                TouchButton::QuickMove => {
                    let side = px(QUICK_MOVE * unit);
                    wanted.left = px(EDGE * unit + left);
                    wanted.top = px((EDGE + SMALL + 2.0 * GAP) * unit + top);
                    (wanted.width, wanted.height) = (side, side);
                    fingers.mode() == Mode::Dialog && inventory_open
                }
                TouchButton::Action(action) => {
                    wanted.width = px(MORE_SIZE.x * unit);
                    wanted.height = px(MORE_SIZE.y * unit);
                    let shown = more_shows(*action, &situation, origin.as_deref());
                    wanted.display = if shown { Display::Flex } else { Display::None };
                    playing && shown && fingers.more_open()
                }
                TouchButton::Inventory => playing,
                _ => {
                    (wanted.width, wanted.height) = (px(SMALL * unit), px(SMALL * unit));
                    playing
                }
            }
        };
        node.set_if_neq(wanted);
        visibility.set_if_neq(if shown {
            Visibility::Inherited
        } else {
            Visibility::Hidden
        });
        let on = match kind {
            TouchButton::Sneak => fingers.sneaking(),
            TouchButton::More => fingers.more_open(),
            TouchButton::QuickMove => fingers.quick_moves(),
            TouchButton::Action(GameAction::Zoom) => fingers.zooming(),
            _ => false,
        };
        // the names of the group of More alone say what its buttons do: read over any sky
        let opacity = if kind.in_more() {
            1.0
        } else {
            settings.opacity
        };
        let rim = if held || on {
            theme::accent()
        } else {
            theme::bevel_hi().with_alpha(opacity)
        };
        let fill = if on || held {
            theme::accent_lo().with_alpha(opacity)
        } else {
            theme::panel().with_alpha(opacity * 0.75)
        };
        if border.top != rim {
            *border = BorderColor::all(rim);
        }
        background.set_if_neq(BackgroundColor(fill));
        let scale = Vec2::splat(if held { PRESSED } else { 1.0 });
        if transform.scale != scale {
            transform.scale = scale;
        }
    }
}

/// Names the buttons after what they do now, and sizes their names.
#[allow(clippy::too_many_arguments)]
fn name_the_buttons(
    mut commands: Commands,
    situation: Res<Situation>,
    look: Look,
    icons: Res<TouchIcons>,
    buttons: Query<(Entity, &TouchButton, &Face)>,
    mut images: Query<&mut ImageNode>,
    mut names: Query<(&mut Text, &mut TextFont)>,
    mut shown: Local<Vec<(TouchButton, Verb)>>,
    added: Query<(), Added<Face>>,
) {
    let Some(unit) = look.unit() else {
        return;
    };
    if !added.is_empty() {
        shown.clear();
    }
    let size: bevy::text::FontSize = px(NAME * unit).into();
    for (button, kind, face) in &buttons {
        if let Some((_, mut font)) = face.name.and_then(|name| names.get_mut(name).ok()) {
            if font.font_size != size {
                font.font_size = size;
            }
        }
        let verb = kind.verb(&situation);
        match shown.iter_mut().find(|(known, _)| known == kind) {
            Some((_, last)) if *last == verb => continue,
            Some((_, last)) => *last = verb,
            None => shown.push((*kind, verb)),
        }
        commands
            .entity(button)
            .insert(AccessibleLabel::new(tr(verb.label)));
        if let Some(mut image) = face.icon.and_then(|icon| images.get_mut(icon).ok()) {
            image.image = icons.of(verb.icon);
        }
        if let Some((mut text, _)) = face.name.and_then(|name| names.get_mut(name).ok()) {
            text.0 = tr(verb.label).to_string();
        }
    }
}

/// Places the joystick under the thumb that holds it, its knob where the thumb is, or faintly at
/// the bottom of its side, where it waits for the thumb. Its ring lights while the player sprints.
#[allow(clippy::type_complexity)]
fn place_the_stick(
    fingers: Res<Fingers>,
    look: Look,
    mut ring: Query<
        (
            &mut Node,
            &mut Visibility,
            &mut BackgroundColor,
            &mut BorderColor,
        ),
        With<StickRing>,
    >,
    mut knob: Query<(&mut Node, &mut BackgroundColor), (With<StickKnob>, Without<StickRing>)>,
) {
    let (
        Ok(window),
        Ok((mut node, mut visibility, mut background, mut border)),
        Ok((mut knob, mut knob_color)),
    ) = (look.window.single(), ring.single_mut(), knob.single_mut())
    else {
        return;
    };
    let shown = fingers.mode() == Mode::Play;
    visibility.set_if_neq(if shown {
        Visibility::Inherited
    } else {
        Visibility::Hidden
    });
    if !shown {
        return;
    }
    let settings = look.settings();
    let scale = look.scale();
    let [left, _, right, bottom] = look.insets();
    // in logical pixels of the window, as the fingers
    let unit = gesture::unit(window);
    let radius = STICK_RADIUS * unit;
    let edge = EDGE * 2.0 * unit + radius;
    let rest = Vec2::new(
        if settings.left_handed {
            window.width() - edge - right * scale
        } else {
            edge + left * scale
        },
        window.height() - edge - bottom * scale,
    );
    let (centre, thumb, alpha) = match fingers.stick() {
        Some((centre, thumb)) => (centre, thumb, settings.opacity * 0.75),
        None => (rest, rest, settings.opacity * 0.35),
    };
    let offset = (thumb - centre).clamp_length_max(radius * 1.1);
    let mut wanted = node.clone();
    wanted.left = px((centre.x - radius) / scale);
    wanted.top = px((centre.y - radius) / scale);
    (wanted.width, wanted.height) = (px(2.0 * radius / scale), px(2.0 * radius / scale));
    node.set_if_neq(wanted);
    let knob_side = KNOB * unit;
    let mut wanted = knob.clone();
    let place = Vec2::splat(radius - knob_side / 2.0) + offset;
    // the knob is placed within the border of the ring
    let border_width = theme::bevel_width();
    wanted.left = px(place.x / scale - border_width);
    wanted.top = px(place.y / scale - border_width);
    (wanted.width, wanted.height) = (px(knob_side / scale), px(knob_side / scale));
    knob.set_if_neq(wanted);
    background.set_if_neq(BackgroundColor(theme::panel().with_alpha(alpha)));
    knob_color.set_if_neq(BackgroundColor(theme::text().with_alpha(alpha)));
    let rim = if fingers.sprinting() {
        theme::accent()
    } else {
        theme::bevel_hi().with_alpha(alpha)
    };
    if border.top != rim {
        *border = BorderColor::all(rim);
    }
}

/// Fills the ring of what the player holds a button for: around the button of it, or around the
/// finger on the world, which hides the block.
#[allow(clippy::type_complexity)]
fn fill_the_ring(
    (fingers, situation): (Res<Fingers>, Res<Situation>),
    look: Look,
    buttons: Query<(&TouchButton, &Node), Without<ProgressRing>>,
    mut ring: Query<(&mut Node, &mut Visibility, &mut BorderGradient), With<ProgressRing>>,
) {
    let (Ok(window), Ok((mut node, mut visibility, mut border))) =
        (look.window.single(), ring.single_mut())
    else {
        return;
    };
    let held = buttons.iter().find(|(kind, _)| {
        matches!(kind, TouchButton::Strike | TouchButton::Use) && fingers.holds(**kind)
    });
    let mut wanted = node.clone();
    let placed = if let Some((_, button)) = held {
        (wanted.left, wanted.right) = (button.left, button.right);
        (wanted.top, wanted.bottom) = (Val::Auto, button.bottom);
        (wanted.width, wanted.height) = (button.width, button.height);
        true
    } else if let Some(at) = fingers.pressing() {
        let scale = look.scale();
        let side = FINGER_RING * gesture::unit(window) / scale;
        (wanted.left, wanted.right) = (px(at.x / scale - side / 2.0), Val::Auto);
        (wanted.top, wanted.bottom) = (px(at.y / scale - side / 2.0), Val::Auto);
        (wanted.width, wanted.height) = (px(side), px(side));
        true
    } else {
        false
    };
    let Some(progress) = situation.progress.filter(|_| placed) else {
        visibility.set_if_neq(Visibility::Hidden);
        return;
    };
    node.set_if_neq(wanted);
    visibility.set_if_neq(Visibility::Inherited);
    let end = progress.clamp(0.0, 1.0) * TAU;
    let (done, left) = (theme::accent(), theme::panel().with_alpha(0.5));
    let stops = vec![
        AngularColorStop::new(done, 0.0),
        AngularColorStop::new(done, end),
        AngularColorStop::new(left, end),
        AngularColorStop::new(left, TAU),
    ];
    let gradient = BorderGradient::from(ConicGradient::new(UiPosition::CENTER, stops));
    border.set_if_neq(gradient);
}

/// While the fingers play, the panels of the right side stand at the top on the left, where no
/// button is, and the minimap shows its map alone.
#[allow(clippy::type_complexity)]
fn make_room(
    active: Res<ActiveInput>,
    corner: Query<(&ComputedNode, &UiGlobalTransform, &InheritedVisibility), With<TopLeftColumn>>,
    mut panels: Query<&mut Node, (With<SidebarRoot>, Without<MinimapDetail>)>,
    mut details: Query<(&mut Node, &MinimapDetail)>,
) {
    let touch = active.is_touch();
    for mut node in &mut panels {
        let mut wanted = node.clone();
        if touch {
            (wanted.left, wanted.right) = (percent(1.0), Val::Auto);
            // under the effects and the hints
            let foot = foot_of(corner.iter().next());
            wanted.top = if foot > 0.0 { px(foot) } else { percent(1.0) };
            wanted.bottom = Val::Auto;
        } else {
            (wanted.left, wanted.right) = (Val::Auto, percent(1.0));
            // the panel's own system keeps it under the minimap (`sidebar`)
            wanted.bottom = px(0.0);
        }
        node.set_if_neq(wanted);
    }
    for (mut node, MinimapDetail(shown)) in &mut details {
        let display = if touch { Display::None } else { *shown };
        if node.display != display {
            node.display = display;
        }
    }
}

/// Puts the row at the top at the left of the column of the minimap, whatever its width, and the
/// group of More under it.
#[allow(clippy::type_complexity)]
fn place_the_top_row(
    column: Query<&ComputedNode, With<TopRightColumn>>,
    look: Look,
    mut row: Query<&mut Node, (With<TopRow>, Without<MoreGroup>)>,
    mut group: Query<&mut Node, (With<MoreGroup>, Without<TopRow>)>,
) {
    let (Ok(window), Some(unit), Ok(mut row), Ok(mut group)) = (
        look.window.single(),
        look.unit(),
        row.single_mut(),
        group.single_mut(),
    ) else {
        return;
    };
    let [_, top, right, _] = look.insets();
    // the column stands 1 % of the width from the right edge
    let column = column.single().map_or(0.0, |column| {
        column.size().x * column.inverse_scale_factor()
    });
    let mut wanted = row.clone();
    wanted.top = px(EDGE * unit + top);
    wanted.column_gap = px(GAP * unit);
    wanted.right = px(window.width() * 0.01 / look.scale() + column + EDGE * unit + right);
    row.set_if_neq(wanted);
    let mut wanted = group.clone();
    wanted.top = px((SMALL + GAP) * unit);
    wanted.column_gap = px(GAP * unit);
    wanted.row_gap = px(GAP * unit);
    wanted.width = px((MORE_SIZE.x + GAP) * unit * MORE_COLUMNS as f32);
    group.set_if_neq(wanted);
}

#[cfg(test)]
mod tests {
    use super::*;

    fn overlap(a: Spot, b: Spot) -> bool {
        // round buttons: their middles further apart than their radii
        let middle = |spot: Spot| Vec2::new(spot.x, spot.y) + spot.side / 2.0;
        middle(a).distance(middle(b)) < (a.side + b.side) / 2.0
    }

    /// How the fingers do an action.
    #[derive(Debug)]
    enum Path {
        Button(TouchButton),
        /// The joystick, past its ring for the sprint.
        Stick,
        /// A tap on a widget of a screen: its name.
        Screen(&'static str),
        /// For a keyboard only: why.
        Keyboard(&'static str),
    }

    /// Exhaustive, so that a new action does not compile without its way for the fingers.
    fn path(action: GameAction) -> Path {
        use GameAction as A;
        match action {
            A::MoveForward | A::MoveBackward | A::MoveLeft | A::MoveRight | A::Sprint => {
                Path::Stick
            }
            A::Jump | A::FlyUp => Path::Button(TouchButton::Jump),
            A::FlyDown | A::LeaveHelm => Path::Button(TouchButton::Sneak),
            A::SlideOrRoll => Path::Button(TouchButton::Slide),
            A::UseAccessory => Path::Button(TouchButton::Accessory),
            A::SpellWheel => Path::Button(TouchButton::SpellWheel),
            A::ToggleInventory => Path::Button(TouchButton::Inventory),
            A::OpenChat => Path::Button(TouchButton::Chat),
            A::Escape => Path::Button(TouchButton::Pause),
            A::SpectateNext
            | A::SpectatePrevious
            | A::Drop
            | A::SwapHands
            | A::ToggleViewMode
            | A::OpenMap
            | A::OpenCodex
            | A::Zoom
            | A::ToggleFlyMode
            | A::ToggleDampeners
            | A::RollLeft
            | A::RollRight
            | A::LockTarget
            | A::FreeLook
            | A::Stage
            | A::Couple
            | A::PowerView
            | A::Mirror
            | A::TalkToClaude => Path::Button(TouchButton::Action(action)),
            A::ToggleReady | A::BackToLobby => Path::Screen("their buttons, and the pause menu"),
            A::RoomOption1 | A::RoomOption2 | A::RoomOption3 | A::RoomOption4 | A::RoomOption5 => {
                Path::Screen("the waiting room")
            }
            A::OpenThreads => Path::Screen("the pause menu"),
            A::MinimapZoomIn | A::MinimapZoomOut => Path::Screen("the map, pinched"),
            A::RenderDistanceMinus | A::RenderDistancePlus | A::CycleFpsCounter => {
                Path::Screen("the settings")
            }
            A::ToggleFullscreen => Path::Keyboard("the game fills a phone"),
            A::ArchitectMode => Path::Keyboard("the mode works by its letters"),
            A::TalkToClaudeByVoice => Path::Keyboard("a phone has its own dictation"),
            A::FlightDetails => Path::Keyboard("the ribbon tells a pilot on a phone its flight"),
            A::ToggleFps
            | A::ToggleChunkDebugMode
            | A::ToggleBlockWireframeDebugMode
            | A::ToggleRaycastDebugMode
            | A::ReloadChunks => Path::Keyboard("a tool to debug the game"),
        }
    }

    /// A button said to do an action is on the screen and presses its key.
    #[test]
    fn every_action_has_a_way_for_the_fingers() {
        for action in GameAction::LISTED.into_iter().chain([GameAction::Escape]) {
            match path(action) {
                Path::Button(button) => {
                    let shown = match button {
                        TouchButton::Action(action) => {
                            MORE.contains(&action) || TouchButton::PLACED.contains(&button)
                        }
                        TouchButton::Accessory
                        | TouchButton::Inventory
                        | TouchButton::Chat
                        | TouchButton::Pause => true,
                        _ => TouchButton::PLACED.contains(&button),
                    };
                    assert!(shown, "{button:?} of {action:?} is on no screen");
                    if let Press::Held(pressed) | Press::Tap(pressed) = button.press() {
                        // Jump flies up by the key of both
                        let same = pressed == action || action == GameAction::FlyUp;
                        assert!(same, "{button:?} presses {pressed:?}, not {action:?}");
                    }
                }
                Path::Stick => {}
                Path::Screen(why) | Path::Keyboard(why) => assert!(!why.is_empty()),
            }
        }
    }

    /// The thumb presses one button at a time, whatever shows.
    #[test]
    fn no_two_buttons_shown_together_overlap() {
        use shared::world::ItemId;
        let mut situations = Vec::new();
        for main in [None, Some(ItemId::Bow), Some(ItemId::WizardStaff)] {
            for seat in [
                None,
                Some(Seat::Passenger),
                Some(Seat::Helm),
                Some(Seat::Ship),
            ] {
                for (slides, watching) in [(false, false), (true, false), (false, true)] {
                    situations.push(Situation {
                        main,
                        seat,
                        slides: slides && seat.is_none(),
                        watching,
                        ..default()
                    });
                }
            }
        }
        for situation in situations {
            let spots: Vec<(TouchButton, Spot)> = TouchButton::PLACED
                .into_iter()
                .filter_map(|kind| Some((kind, kind.spot(&situation)??)))
                .collect();
            assert!(spots.len() > 2, "{situation:?}");
            for (i, (a, at)) in spots.iter().enumerate() {
                for (b, other) in &spots[i + 1..] {
                    assert!(!overlap(*at, *other), "{a:?} and {b:?} in {situation:?}");
                }
            }
        }
    }
}
