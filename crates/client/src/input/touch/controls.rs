//! The fingers on the screen and what each one does: in the game, the joystick, the look with
//! its taps and long presses, and the buttons; in a dialog, the mouse; over a list, its scroll.
//!
//! A finger presses the keys the `KeyMap` binds to its actions and the mouse buttons, in
//! `ButtonInput`, turns the camera by `MouseMotion`, and moves the mouse of picking by
//! `PointerInput`: the game reads it as it reads a keyboard and a mouse. It never writes the
//! messages of a key or a button, which picking would read too: a finger already presses what it
//! touches through picking. What a finger held is let go when it lifts, when a dialog opens or
//! closes, when the game is left and when the keyboard and the mouse take over.

use bevy::{
    camera::RenderTarget,
    ecs::system::SystemParam,
    input::{
        mouse::MouseMotion,
        touch::{TouchInput, TouchPhase},
    },
    picking::pointer::{Location, PointerAction, PointerId, PointerInput},
    prelude::*,
    ui_widgets::{Button as UiButton, ScrollArea, Scrollbar, Slider},
    window::{PrimaryWindow, WindowRef},
};
use shared::messages::Stick;
use web_time::Duration;

use super::gesture::{self, Press, SLOP, STICK_RADIUS};
use super::haptics::{Haptic, Haptics};
use super::overlay::{Press as ButtonPress, TouchButton};
use super::settings::{TouchScheme, TouchSettings};
use super::situation::{Seat, Situation};
use super::{ActiveInput, Mode, TouchCursor};
use crate::camera::{CameraController, ViewSettings};
use crate::constants::MAX_HOTBAR_SLOTS;
use crate::input::data::GameAction;
use crate::state::{GameState, KeyMap};
use crate::ui::hud::hotbar::HOTBAR_KEYS;
use crate::ui::hud::minimap::MinimapRoot;
use crate::ui::hud::{InventoryCell, UIMode};
use crate::ui::settings::InterfaceSettings;

/// How far the camera turns for a finger dragged over the look side: pixels of the motion of a
/// mouse of sensitivity 1 for a logical pixel of the window.
const LOOK_SCALE: f32 = 1.6;
/// The share of it that stays while the crosshair is on a creature, with the help of the aim on.
const ON_CREATURE: f32 = 0.6;
/// The share of the window's width, from the edge of the thumb that walks, where a finger that
/// lands holds the joystick; elsewhere a finger looks.
const STICK_ZONE: f32 = 0.4;
/// How much further apart than they landed two fingers on the look side zoom.
const PINCH: f32 = 1.2;
/// The same for a step of the zoom of the map.
const MAP_PINCH: f32 = 1.35;

/// How long after a tap where it pointed still counts: past the next step of the simulation.
const TAP_POINTS: Duration = Duration::from_millis(60);

/// The fingers on the screen, what each does, and what they hold down.
#[derive(Resource, Default)]
pub struct Fingers {
    fingers: Vec<Finger>,
    mode: Mode,
    /// Whether the player sneaks, Sneak tapped once on foot.
    sneaking: bool,
    /// Whether the joystick sprints.
    sprinting: bool,
    /// Whether the view is zoomed, Zoom tapped once.
    zoomed: bool,
    /// Whether the group of More shows.
    more_open: bool,
    /// Whether a tap over the open inventory sends the stack to the other side.
    quick_moves: bool,
    /// Whether the Drop of this frame throws the whole stack, its button pressed long.
    drops_stack: bool,
    /// How far the joystick leads the player.
    lead: Option<Stick>,
    /// Where the finger that presses the world points, in the Finger scheme, in the frame of the
    /// camera, and until when: a tap is played by the next step of the simulation, the finger
    /// gone.
    pointed: Option<(Vec3, Duration)>,
    /// The keys and the buttons the fingers held down in the last frame.
    keys: Vec<KeyCode>,
    buttons: Vec<MouseButton>,
    /// Where the finger that plays the mouse in a dialog put it last.
    pointer: Option<Vec2>,
}

impl Fingers {
    /// Where the fingers play, as of this frame.
    pub fn mode(&self) -> Mode {
        self.mode
    }

    /// Whether Sneak is on.
    pub fn sneaking(&self) -> bool {
        self.sneaking
    }

    /// Whether the joystick sprints.
    pub fn sprinting(&self) -> bool {
        self.sprinting
    }

    /// How far the joystick leads the player, if a thumb pushes it.
    pub fn lead(&self) -> Option<Stick> {
        self.lead
    }

    /// Where the finger that presses the world points, in the frame of the camera, in the Finger
    /// scheme (`TouchScheme`); none while the crosshair aims.
    pub fn pointed(&self) -> Option<Vec3> {
        self.pointed.map(|(pointed, _)| pointed)
    }

    /// Whether the Zoom of the group of More is on.
    pub fn zooming(&self) -> bool {
        self.zoomed
    }

    /// Whether a tap over the open inventory sends the stack to the other side.
    pub fn quick_moves(&self) -> bool {
        self.quick_moves
    }

    /// Whether the Drop pressed in this frame throws the whole stack.
    pub fn drops_stack(&self) -> bool {
        self.drops_stack
    }

    /// Whether the group of More shows.
    pub fn more_open(&self) -> bool {
        self.more_open
    }

    /// The middle of the joystick, where the thumb landed or pulled it, and where the thumb is
    /// now, in logical pixels of the window.
    pub fn stick(&self) -> Option<(Vec2, Vec2)> {
        self.fingers
            .iter()
            .find(|finger| finger.role == Role::Stick)
            .map(|finger| (finger.centre, finger.position))
    }

    /// Where the finger that holds a mouse button down on the world is, in logical pixels of the
    /// window.
    pub fn pressing(&self) -> Option<Vec2> {
        self.fingers.iter().find_map(|finger| match finger.role {
            Role::Look { held: Some(_), .. } => Some(finger.position),
            _ => None,
        })
    }

    /// Whether a finger holds `button`.
    pub fn holds(&self, button: TouchButton) -> bool {
        self.fingers
            .iter()
            .any(|finger| finger.role == Role::Button(button))
    }

    /// How far apart two fingers on the look side, or in a dialog, went, as a share of how far they landed.
    fn pinch(&self) -> Option<f32> {
        let at = |wanted: fn(&Role) -> bool| {
            let finger = self.fingers.iter().find(|finger| wanted(&finger.role))?;
            Some((finger.centre, finger.position))
        };
        let (look_from, look) =
            at(|role| matches!(role, Role::Look { .. } | Role::Pointer { .. }))?;
        let (pinch_from, pinch) = at(|role| *role == Role::Pinch)?;
        Some(look.distance(pinch) / look_from.distance(pinch_from).max(1.0))
    }

    fn has(&self, wanted: impl Fn(&Role) -> bool) -> bool {
        self.fingers.iter().any(|finger| wanted(&finger.role))
    }
}

/// A finger on the screen.
struct Finger {
    id: u64,
    /// Where it landed, and where it is, in logical pixels of the window.
    start: Vec2,
    position: Vec2,
    /// When it landed, on the real clock, and the frames it was seen down in.
    landed: Duration,
    frames: u32,
    /// How far from where it landed it went at most.
    travel: f32,
    role: Role,
    /// The middle of the joystick it holds; where it was as the second finger of a pinch landed.
    centre: Vec2,
    /// Whether what its long press does on its button was done.
    fired: bool,
    /// Whether it pressed a mouse button in this frame: the mouse stays where it landed for it.
    pressed_now: bool,
}

#[derive(Clone, Copy, Debug, PartialEq)]
enum Role {
    /// Does nothing until let go: it landed before the mode changed, on a widget that picking
    /// presses, on the hotbar, or beyond the fingers its mode takes.
    Idle,
    /// The joystick, its middle where the thumb landed, then pulled along by it.
    Stick,
    /// The look: a drag turns the camera, a tap clicks, a long press holds a button.
    Look {
        press: Press,
        held: Option<MouseButton>,
        /// Whether the long press points at the blocks (`Context::points`), as it was when it
        /// began: what comes under the crosshair meanwhile is not struck.
        points: bool,
    },
    /// The second finger on the look side, or on the map, which spreads from the first to zoom.
    Pinch,
    /// A button; a drag from some of them turns the camera (`TouchButton::turns_the_view`).
    Button(TouchButton),
    /// The mouse, in a dialog: a tap is a left click, a long press holds the right button, a
    /// drag holds the left one, or scrolls the list it landed on, `scroll`, when along it.
    Pointer {
        press: Press,
        held: Option<MouseButton>,
        scroll: Option<Entity>,
        scrolling: bool,
    },
    /// Out of the game: a drag along the list it landed on scrolls it.
    Scroll {
        area: Option<Entity>,
        scrolling: bool,
    },
}

/// What a finger needs to know of the game to decide what it does.
#[derive(SystemParam)]
pub(super) struct Context<'w, 's> {
    active: Res<'w, ActiveInput>,
    state: Option<Res<'w, State<GameState>>>,
    ui_mode: Option<Res<'w, UIMode>>,
    time: Res<'w, Time<Real>>,
    window: Query<'w, 's, (Entity, &'static Window), With<PrimaryWindow>>,
    ui_scale: Res<'w, UiScale>,
    key_map: Option<Res<'w, KeyMap>>,
    situation: Res<'w, Situation>,
    settings: Option<Res<'w, InterfaceSettings>>,
    view: Option<Res<'w, ViewSettings>>,
    projection: Query<'w, 's, &'static Projection, With<CameraController>>,
}

impl Context<'_, '_> {
    /// The key of `action`: the first the player bound it to.
    fn key(&self, action: GameAction) -> Option<KeyCode> {
        self.key_map.as_ref()?.map.get(&action)?.first().copied()
    }

    fn touch(&self) -> TouchSettings {
        self.settings
            .as_ref()
            .map_or_else(TouchSettings::default, |settings| settings.touch)
            .bounded()
    }

    /// Whether a finger that presses the world points at the block under it: in the Finger scheme,
    /// in first person, with what `gesture::points`, unless the crosshair is on a creature or a
    /// player, which a press strikes or uses, or the rules forbid it.
    fn points(&self) -> bool {
        let situation = &*self.situation;
        self.touch().scheme == TouchScheme::Finger
            && situation.first_person
            && !situation.watching
            && !situation.viewfinder
            && situation.target.is_none()
            && !situation.crosshair_only
            && gesture::points(situation.main)
    }

    /// Where a finger at `at` on `window` points (`gesture::pointed`).
    fn pointed(&self, at: Vec2, window: &Window) -> Vec3 {
        let fov = match self.projection.single() {
            Ok(Projection::Perspective(lens)) => lens.fov,
            _ => self.view.as_ref().map_or_else(
                || ViewSettings::default().fov_radians(),
                |view| view.fov_radians(),
            ),
        };
        gesture::pointed(at, window.size(), fov)
    }

    /// The motion of the mouse that turns the view as a finger dragged by `drag` in this frame
    /// does, `unit` being that of the touch controls. The sensitivity of the mouse is undone: the
    /// fingers have their own.
    fn look(&self, drag: Vec2, unit: f32) -> Vec2 {
        let settings = self.touch();
        let mouse = self
            .view
            .as_ref()
            .map_or(1.0, |view| view.mouse_sensitivity);
        let help = if settings.aim_help && self.situation.on_creature {
            ON_CREATURE
        } else {
            1.0
        };
        let boost = gesture::look_boost(drag.length() / unit, self.time.delta_secs());
        drag * LOOK_SCALE * settings.sensitivity * help * boost / mouse.max(0.01)
    }
}

/// What a finger lands on, in physical pixels of the window.
#[derive(SystemParam)]
pub(super) struct Targets<'w, 's> {
    buttons: Query<
        'w,
        's,
        (
            &'static TouchButton,
            &'static ComputedNode,
            &'static UiGlobalTransform,
            &'static InheritedVisibility,
        ),
    >,
    minimap: Query<
        'w,
        's,
        (
            &'static ComputedNode,
            &'static UiGlobalTransform,
            &'static InheritedVisibility,
        ),
        With<MinimapRoot>,
    >,
    cells: Query<
        'w,
        's,
        (
            &'static InventoryCell,
            &'static ComputedNode,
            &'static UiGlobalTransform,
            &'static InheritedVisibility,
        ),
    >,
    widgets: Query<
        'w,
        's,
        (
            &'static ComputedNode,
            &'static UiGlobalTransform,
            &'static InheritedVisibility,
        ),
        With<UiButton>,
    >,
    areas: Query<
        'w,
        's,
        (
            Entity,
            &'static Node,
            &'static ComputedNode,
            &'static UiGlobalTransform,
            &'static InheritedVisibility,
        ),
        With<ScrollArea>,
    >,
    grips: Query<
        'w,
        's,
        (
            &'static ComputedNode,
            &'static UiGlobalTransform,
            &'static InheritedVisibility,
        ),
        Or<(With<Slider>, With<Scrollbar>)>,
    >,
}

/// Whether the shown node holds `point`.
fn holds(
    (node, transform, visible): (&ComputedNode, &UiGlobalTransform, &InheritedVisibility),
    point: Vec2,
) -> bool {
    visible.get() && node.contains_point(*transform, point)
}

impl Targets<'_, '_> {
    /// The button of the touch controls shown at `point`, the slot of the active accessory being
    /// its button, and the minimap that of the map.
    fn button(&self, point: Vec2) -> Option<TouchButton> {
        self.buttons
            .iter()
            .find(|(_, node, transform, visible)| holds((node, transform, visible), point))
            .map(|(kind, ..)| *kind)
            .or_else(|| {
                self.minimap
                    .iter()
                    .any(|node| holds(node, point))
                    .then_some(TouchButton::Action(GameAction::OpenMap))
            })
    }

    /// The slot of the hotbar at `point`.
    fn hotbar_slot(&self, point: Vec2) -> Option<u32> {
        self.cells
            .iter()
            .find(|(cell, node, transform, visible)| {
                cell.id < MAX_HOTBAR_SLOTS && holds((node, transform, visible), point)
            })
            .map(|(cell, ..)| cell.id)
    }

    /// Whether a widget that picking presses is at `point`: a button of a panel over the game.
    fn widget(&self, point: Vec2) -> bool {
        self.widgets.iter().any(|node| holds(node, point))
    }

    /// The innermost list that scrolls up and down at `point`; none on a slider or a scrollbar,
    /// which a drag moves.
    fn scroll_area(&self, point: Vec2) -> Option<Entity> {
        if self.grips.iter().any(|node| holds(node, point)) {
            return None;
        }
        self.areas
            .iter()
            .filter(|(_, style, node, transform, visible)| {
                style.overflow.y == OverflowAxis::Scroll && holds((node, transform, visible), point)
            })
            .min_by(|a, b| {
                let area = |node: &ComputedNode| node.size().x * node.size().y;
                area(a.2).total_cmp(&area(b.2))
            })
            .map(|(entity, ..)| entity)
    }
}

/// What the game reads of the fingers.
#[derive(SystemParam)]
pub(super) struct Outputs<'w> {
    keys: ResMut<'w, ButtonInput<KeyCode>>,
    mouse: ResMut<'w, ButtonInput<MouseButton>>,
    motion: MessageWriter<'w, MouseMotion>,
    pointer: MessageWriter<'w, PointerInput>,
    cursor: ResMut<'w, TouchCursor>,
    haptics: ResMut<'w, Haptics>,
}

/// What the fingers press for this frame only, then let go.
#[derive(Default)]
struct Taps {
    keys: Vec<KeyCode>,
    buttons: Vec<MouseButton>,
    /// Where the mouse goes for a tap in a dialog, its finger lifted.
    pointer: Option<Vec2>,
}

/// Follows the fingers: gives each one landing its role, moves them, lets them go, and presses
/// what they hold. Runs after Bevy read the inputs of the frame, and before picking reads the
/// mouse a finger moved in a dialog.
pub(super) fn drive_fingers(
    mut touches: MessageReader<TouchInput>,
    mut fingers: ResMut<Fingers>,
    context: Context,
    targets: Targets,
    mut scrolls: Query<(&Node, &ComputedNode, &mut ScrollPosition), With<ScrollArea>>,
    mut out: Outputs,
) {
    let fingers = &mut *fingers;
    let situation = *context.situation;
    let mode = Mode::of(
        *context.active,
        context.state.as_deref(),
        context.ui_mode.as_deref(),
    );
    if mode != fingers.mode {
        // what the fingers did belongs to the mode they landed in
        for finger in &mut fingers.fingers {
            finger.role = Role::Idle;
        }
        fingers.mode = mode;
        fingers.pointer = None;
        fingers.quick_moves = false;
        if mode != Mode::Play {
            fingers.more_open = false;
            fingers.zoomed = false;
        }
        if matches!(mode, Mode::Off | Mode::Menu) {
            fingers.sneaking = false;
        }
        // what follows the cursor follows the mouse again, or nothing
        if mode != Mode::Dialog && out.cursor.0.is_some() {
            out.cursor.0 = None;
        }
    }
    let Ok((window_entity, window)) = context.window.single() else {
        touches.clear();
        return;
    };
    let unit = gesture::unit(window);
    let slop = SLOP * unit;
    let ui_scale = context.ui_scale.0.max(0.01);
    let now = context.time.elapsed();
    let mut taps = Taps::default();
    let mut look = Vec2::ZERO;
    let points = mode == Mode::Play && context.points();
    fingers.drops_stack = false;
    // the fingers that began to scroll a list in this frame: picking forgets their press
    let mut scrolled: Vec<(u64, Vec2)> = Vec::new();
    let mut scroll = |area: Option<Entity>, by: Vec2| {
        if let Some(Ok((node, computed, mut position))) = area.map(|area| scrolls.get_mut(area)) {
            let visible = computed.size() * computed.inverse_scale_factor();
            let content = computed.content_size() * computed.inverse_scale_factor();
            let max = (content - visible).max(Vec2::ZERO);
            if node.overflow.y == OverflowAxis::Scroll {
                let y = (position.y - by.y / ui_scale).clamp(0.0, max.y);
                if position.y != y {
                    position.y = y;
                }
            }
        }
    };

    for finger in &mut fingers.fingers {
        finger.pressed_now = false;
    }
    for touch in touches.read() {
        let index = fingers
            .fingers
            .iter()
            .position(|finger| finger.id == touch.id);
        if touch.phase == TouchPhase::Started {
            if let Some(index) = index {
                fingers.fingers.remove(index);
            }
            let role = land(
                fingers,
                mode,
                touch.position,
                window,
                &targets,
                &context,
                &mut taps,
            );
            if matches!(role, Role::Button(_)) {
                out.haptics.play(Haptic::Tick);
            }
            if role == Role::Pinch {
                // the first finger neither taps nor holds any more
                for finger in &mut fingers.fingers {
                    if let Role::Look { press, .. } | Role::Pointer { press, .. } = &mut finger.role
                    {
                        if *press == Press::Pending {
                            *press = Press::Dragged;
                        }
                        finger.centre = finger.position;
                    }
                }
            }
            fingers.fingers.push(Finger {
                id: touch.id,
                start: touch.position,
                position: touch.position,
                landed: now,
                frames: 0,
                travel: 0.0,
                role,
                centre: touch.position,
                fired: false,
                pressed_now: false,
            });
            continue;
        }
        let Some(index) = index else {
            continue;
        };
        // two fingers that spread turn nothing: each turns the view by half
        let share = if fingers.has(|role| *role == Role::Pinch) {
            0.5
        } else {
            1.0
        };
        let finger = &mut fingers.fingers[index];
        let out_of_slop = finger.travel > slop;
        let before = finger.position - finger.start;
        let delta = touch.position - finger.position;
        finger.position = touch.position;
        finger.travel = finger.travel.max(finger.position.distance(finger.start));
        let along = finger.position - finger.start;
        match &mut finger.role {
            Role::Look { press, points, .. } => {
                // a long press turns at once: it aims at the next block, which a finger that
                // points slides to instead
                let drags = out_of_slop || *press == Press::Long;
                if *press != Press::Long || !*points {
                    look += gesture::look_of_drag(before, along, slop, drags) * share;
                }
                *press = press.advance(Duration::ZERO, 0, finger.travel, slop);
            }
            Role::Pinch if mode == Mode::Play => look += delta * share,
            Role::Button(kind) if kind.turns_the_view() => {
                // the wheel of the spells reads the finger from where it landed
                let drags = out_of_slop || *kind == TouchButton::SpellWheel;
                look += gesture::look_of_drag(before, along, slop, drags);
            }
            Role::Stick => {
                finger.centre =
                    gesture::stick_centre(finger.centre, finger.position, STICK_RADIUS * unit);
            }
            Role::Pointer {
                press,
                held,
                scroll: area,
                scrolling,
            } => {
                if *scrolling {
                    scroll(*area, delta);
                } else if *press == Press::Pending && finger.travel > slop {
                    *press = Press::Dragged;
                    if area.is_some() && along.y.abs() >= along.x.abs() {
                        // the list follows the finger from where it landed
                        *scrolling = true;
                        scroll(*area, along);
                        scrolled.push((touch.id, touch.position));
                    } else {
                        *held = Some(MouseButton::Left);
                        finger.pressed_now = true;
                    }
                }
            }
            Role::Scroll { area, scrolling } => {
                if *scrolling {
                    scroll(*area, delta);
                } else if finger.travel > slop && along.y.abs() >= along.x.abs() {
                    *scrolling = true;
                    scroll(*area, along);
                    scrolled.push((touch.id, touch.position));
                }
            }
            _ => {}
        }
        if matches!(touch.phase, TouchPhase::Ended | TouchPhase::Canceled) {
            let finger = fingers.fingers.remove(index);
            if touch.phase == TouchPhase::Ended {
                if points && matches!(finger.role, Role::Look { press, .. } if press.taps()) {
                    let at = context.pointed(finger.start, window);
                    fingers.pointed = Some((at, now + TAP_POINTS));
                }
                lift(&finger, &context, &mut taps);
            }
        }
    }

    // A finger held still long enough holds a button
    for finger in &mut fingers.fingers {
        finger.frames += 1;
        let held_for = now.saturating_sub(finger.landed);
        match &mut finger.role {
            Role::Look {
                press,
                held,
                points: pointing,
            } => {
                let was = *press;
                *press = press.advance(held_for, finger.frames, finger.travel, slop);
                if was != Press::Long && *press == Press::Long {
                    *held = Some(gesture::long_press_button(&situation));
                    *pointing = points;
                    out.haptics.play(Haptic::Click);
                }
            }
            Role::Pointer {
                press,
                held,
                scrolling: false,
                ..
            } => {
                let was = *press;
                *press = press.advance(held_for, finger.frames, finger.travel, slop);
                if was != Press::Long && *press == Press::Long {
                    *held = Some(MouseButton::Right);
                    finger.pressed_now = true;
                    out.haptics.play(Haptic::Click);
                }
            }
            // a long press of Drop throws the whole stack
            Role::Button(TouchButton::Action(GameAction::Drop)) if !finger.fired => {
                let press = Press::Pending.advance(held_for, finger.frames, 0.0, slop);
                if press == Press::Long {
                    finger.fired = true;
                    fingers.drops_stack = true;
                    taps.keys.extend(context.key(GameAction::Drop));
                    out.haptics.play(Haptic::Click);
                }
            }
            _ => {}
        }
    }

    // What the fingers hold down
    let flying = situation.flying;
    if flying || situation.seat.is_some() {
        fingers.sneaking = false;
    }
    let helm = matches!(situation.seat, Some(Seat::Helm | Seat::Ship));
    let radius = STICK_RADIUS * unit;
    let sprinted = std::mem::take(&mut fingers.sprinting);
    let pinched = fingers.pinch().is_some_and(|spread| spread > PINCH);
    fingers.lead = None;
    let mut clicks = false;
    let mut keys: Vec<GameAction> = Vec::new();
    let mut buttons: Vec<MouseButton> = Vec::new();
    for finger in &fingers.fingers {
        match finger.role {
            Role::Stick => {
                let offset = finger.position - finger.centre;
                keys.extend(gesture::stick_actions(offset, radius));
                fingers.lead = gesture::stick_lead(offset, radius);
                // nobody sprints at a helm
                if !helm && gesture::stick_sprints(offset, radius, sprinted) {
                    keys.push(GameAction::Sprint);
                    fingers.sprinting = true;
                    if !sprinted {
                        out.haptics.play(Haptic::Tick);
                    }
                }
            }
            Role::Look {
                held: Some(button), ..
            }
            | Role::Pointer {
                held: Some(button), ..
            } => buttons.push(button),
            Role::Button(kind) => match kind.press() {
                ButtonPress::Held(action) => keys.push(action),
                ButtonPress::Click(button) => {
                    buttons.push(button);
                    clicks = true;
                }
                // in flight, Sneak is held to fly down
                ButtonPress::Own if kind == TouchButton::Sneak && flying => {
                    keys.push(GameAction::FlyDown);
                }
                _ => {}
            },
            _ => {}
        }
    }
    // the finger that breaks points; the buttons click on what the crosshair is on
    let pointing = fingers.fingers.iter().find_map(|finger| match finger.role {
        Role::Look {
            held: Some(_),
            points: true,
            ..
        } => Some(finger.position),
        _ => None,
    });
    fingers.pointed = match pointing {
        _ if clicks || mode != Mode::Play => None,
        Some(at) => Some((context.pointed(at, window), now)),
        None => fingers.pointed.filter(|&(_, until)| now <= until),
    };
    if mode == Mode::Play && fingers.sneaking {
        keys.push(GameAction::FlyDown);
    }
    if mode == Mode::Play && (fingers.zoomed || pinched) {
        keys.push(GameAction::Zoom);
    }
    // two fingers on the map zoom it, a step each time they went far enough
    if mode == Mode::Dialog {
        let zoom = match fingers.pinch() {
            Some(spread) if spread > MAP_PINCH => Some(GameAction::MinimapZoomIn),
            Some(spread) if spread < 1.0 / MAP_PINCH => Some(GameAction::MinimapZoomOut),
            _ => None,
        };
        if let Some(zoom) = zoom {
            taps.keys.extend(context.key(zoom));
            for finger in &mut fingers.fingers {
                finger.centre = finger.position;
            }
        }
    }
    let mut keys: Vec<KeyCode> = keys
        .into_iter()
        .filter_map(|action| context.key(action))
        .collect();
    if fingers.quick_moves {
        keys.push(KeyCode::ShiftLeft);
    }
    press(&mut fingers.keys, keys, &taps.keys, &mut out.keys);
    press(&mut fingers.buttons, buttons, &taps.buttons, &mut out.mouse);

    if look != Vec2::ZERO {
        out.motion.write(MouseMotion {
            delta: context.look(look, unit),
        });
    }

    let target =
        RenderTarget::Window(WindowRef::Entity(window_entity)).normalize(Some(window_entity));
    // A finger that scrolls a list clicks nothing: picking would click the button it landed on
    // when it lifts over it, the list having followed it
    for (id, position) in scrolled {
        if let Some(target) = target.clone() {
            out.pointer.write(PointerInput::new(
                PointerId::Touch(id),
                Location { target, position },
                PointerAction::Cancel,
            ));
        }
    }

    // The mouse of a dialog, where its finger is; where it landed while it may still tap, and
    // in the frame it presses
    let pointer = taps.pointer.or_else(|| {
        fingers.fingers.iter().find_map(|finger| match finger.role {
            Role::Pointer {
                press, scrolling, ..
            } => Some(
                if press == Press::Pending || scrolling || finger.pressed_now {
                    finger.start
                } else {
                    finger.position
                },
            ),
            _ => None,
        })
    });
    if let Some(at) = pointer.filter(|_| mode == Mode::Dialog) {
        if fingers.pointer != Some(at) {
            if let Some(target) = target {
                let delta = fingers.pointer.map_or(Vec2::ZERO, |last| at - last);
                out.pointer.write(PointerInput::new(
                    PointerId::Mouse,
                    Location {
                        target,
                        position: at,
                    },
                    PointerAction::Move { delta },
                ));
            }
            fingers.pointer = Some(at);
        }
        if out.cursor.0 != Some(at) {
            out.cursor.0 = Some(at);
        }
    }
}

/// The role of a finger landing at `position`, in logical pixels of the window, in `mode`, and
/// what its landing presses at once.
#[allow(clippy::too_many_arguments)]
fn land(
    fingers: &mut Fingers,
    mode: Mode,
    position: Vec2,
    window: &Window,
    targets: &Targets,
    context: &Context,
    taps: &mut Taps,
) -> Role {
    let point = position * window.scale_factor();
    if mode == Mode::Off {
        return Role::Idle;
    }
    if mode == Mode::Menu {
        return Role::Scroll {
            area: targets.scroll_area(point),
            scrolling: false,
        };
    }
    // the buttons over the game are hidden in a dialog, but Close; the minimap under it is not
    if let Some(kind) = targets.button(point).filter(|&kind| {
        mode == Mode::Play || matches!(kind, TouchButton::Close | TouchButton::QuickMove)
    }) {
        match kind.press() {
            ButtonPress::Tap(action) => taps.keys.extend(context.key(action)),
            ButtonPress::Held(_) | ButtonPress::Click(_) => {}
            ButtonPress::Own => match kind {
                TouchButton::More => fingers.more_open = !fingers.more_open,
                TouchButton::QuickMove => fingers.quick_moves = !fingers.quick_moves,
                // gets off the seat
                TouchButton::Sneak if context.situation.seat.is_some() => {
                    let leaves = match context.situation.seat {
                        Some(Seat::Helm | Seat::Ship) => GameAction::LeaveHelm,
                        _ => GameAction::FlyDown,
                    };
                    taps.keys.extend(context.key(leaves));
                }
                TouchButton::Sneak if !context.situation.flying => {
                    fingers.sneaking = !fingers.sneaking;
                }
                TouchButton::Action(GameAction::Zoom) => fingers.zoomed = !fingers.zoomed,
                _ => {}
            },
        }
        return Role::Button(kind);
    }
    if mode == Mode::Dialog {
        if fingers.has(|role| matches!(role, Role::Pointer { .. })) {
            return if fingers.has(|role| *role == Role::Pinch) {
                Role::Idle
            } else {
                Role::Pinch
            };
        }
        return Role::Pointer {
            press: Press::Pending,
            held: None,
            scroll: targets.scroll_area(point),
            scrolling: false,
        };
    }
    if let Some(slot) = targets.hotbar_slot(point) {
        taps.keys.extend(HOTBAR_KEYS.get(slot as usize).copied());
        return Role::Idle;
    }
    if targets.widget(point) {
        return Role::Idle;
    }
    let across = if context.touch().left_handed {
        window.width() - position.x
    } else {
        position.x
    };
    let walks = across < window.width() * STICK_ZONE;
    if walks && !fingers.has(|role| *role == Role::Stick) {
        return Role::Stick;
    }
    if !fingers.has(|role| matches!(role, Role::Look { .. })) {
        return Role::Look {
            press: Press::Pending,
            held: None,
            points: false,
        };
    }
    if !walks && !fingers.has(|role| *role == Role::Pinch) {
        return Role::Pinch;
    }
    Role::Idle
}

/// What a finger lifted from the screen does: a tap on the look side clicks the button of
/// `gesture::tap_button`, a tap in a dialog clicks the left button where it landed, and Drop lets
/// go of one item.
fn lift(finger: &Finger, context: &Context, taps: &mut Taps) {
    match finger.role {
        Role::Look { press, .. } if press.taps() => {
            taps.buttons.push(gesture::tap_button(&context.situation));
        }
        Role::Button(TouchButton::Action(GameAction::Drop)) if !finger.fired => {
            taps.keys.extend(context.key(GameAction::Drop));
        }
        Role::Pointer {
            press,
            scrolling: false,
            ..
        } if press.taps() => {
            taps.buttons.push(MouseButton::Left);
            taps.pointer = Some(finger.start);
        }
        _ => {}
    }
}

/// Presses in `input` what the fingers hold, `held`, and for this frame only `taps`; lets go of
/// what they held in the last frame, `last`, and hold no more. A tap of what is down already is
/// let go and pressed again, so that it is pressed in this frame.
fn press<T>(last: &mut Vec<T>, held: Vec<T>, taps: &[T], input: &mut ButtonInput<T>)
where
    T: Copy + Eq + std::hash::Hash + Send + Sync + 'static,
{
    for &key in last.iter() {
        if !held.contains(&key) && !taps.contains(&key) {
            input.release(key);
        }
    }
    for &key in taps {
        if input.pressed(key) {
            input.release(key);
        }
        input.press(key);
    }
    for &key in &held {
        if !input.pressed(key) {
            input.press(key);
        }
    }
    last.clear();
    for key in held.into_iter().chain(taps.iter().copied()) {
        if !last.contains(&key) {
            last.push(key);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A frame of `ButtonInput`: what was just pressed or released in the last one is cleared.
    fn next_frame(input: &mut ButtonInput<KeyCode>) {
        input.clear();
    }

    #[test]
    fn a_key_no_finger_holds_any_more_is_released() {
        let (mut last, mut input) = (Vec::new(), ButtonInput::default());
        press(
            &mut last,
            vec![KeyCode::KeyW, KeyCode::KeyA],
            &[],
            &mut input,
        );
        assert!(input.pressed(KeyCode::KeyW) && input.pressed(KeyCode::KeyA));
        next_frame(&mut input);
        press(&mut last, vec![KeyCode::KeyW], &[], &mut input);
        assert!(input.pressed(KeyCode::KeyW) && !input.just_pressed(KeyCode::KeyW));
        assert!(input.just_released(KeyCode::KeyA));
        next_frame(&mut input);
        press(&mut last, Vec::new(), &[], &mut input);
        assert_eq!(input.get_pressed().count(), 0);
    }

    #[test]
    fn a_tap_presses_for_one_frame_even_a_key_already_held() {
        let (mut last, mut input) = (Vec::new(), ButtonInput::default());
        press(&mut last, vec![KeyCode::Space], &[], &mut input);
        next_frame(&mut input);
        press(
            &mut last,
            vec![KeyCode::Space],
            &[KeyCode::Space],
            &mut input,
        );
        assert!(input.just_pressed(KeyCode::Space), "pressed again");
        next_frame(&mut input);
        press(&mut last, Vec::new(), &[KeyCode::KeyE], &mut input);
        assert!(input.just_pressed(KeyCode::KeyE) && !input.pressed(KeyCode::Space));
        next_frame(&mut input);
        press(&mut last, Vec::new(), &[], &mut input);
        assert!(input.just_released(KeyCode::KeyE), "a tap lasts a frame");
    }

    #[test]
    fn the_fingers_never_release_a_key_the_keyboard_holds() {
        let (mut last, mut input) = (Vec::new(), ButtonInput::default());
        input.press(KeyCode::KeyD);
        press(&mut last, vec![KeyCode::KeyW], &[], &mut input);
        next_frame(&mut input);
        press(&mut last, Vec::new(), &[], &mut input);
        assert!(input.pressed(KeyCode::KeyD) && !input.pressed(KeyCode::KeyW));
    }

    #[test]
    fn the_fingers_play_the_game_only_in_it_and_are_the_mouse_in_its_dialogs() {
        let game = State::new(GameState::Game);
        let menu = State::new(GameState::Menu);
        let of = |active, state, ui| Mode::of(active, Some(state), Some(&ui));
        assert_eq!(of(ActiveInput::Touch, &game, UIMode::Closed), Mode::Play);
        assert_eq!(of(ActiveInput::Touch, &game, UIMode::Opened), Mode::Dialog);
        assert_eq!(of(ActiveInput::Touch, &game, UIMode::Typing), Mode::Dialog);
        assert_eq!(of(ActiveInput::Touch, &menu, UIMode::Closed), Mode::Menu);
        assert_eq!(
            of(ActiveInput::KeyboardMouse, &game, UIMode::Closed),
            Mode::Off
        );
    }
}
