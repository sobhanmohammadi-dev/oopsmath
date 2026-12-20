//! The pause menu, over the game, which goes on beneath it: one panel named after the world or
//! the server, with back to the game, the Journal, the settings and leaving, and for a world the
//! state of its save. The friends and, in a world of the player's own, Claude are buttons of the
//! top-right corner. Escape opens it during gameplay and closes it.

use crate::i18n::{tr, trf};
use web_time::{Duration, Instant};

use accesskit::Role;
use bevy::{
    a11y::AccessibilityNode,
    camera::visibility::VisibilitySystems,
    ecs::system::SystemParam,
    input_focus::{tab_navigation::TabGroup, AutoFocus, FocusCause, InputFocus, InputFocusVisible},
    prelude::*,
    ui::InteractionDisabled,
    ui_widgets::{observe, Activate},
};
use bevy_renet::RenetClient;
use shared::players::game_mode::GameMode;
use shared::players::Player;
use shared::SaveCounter;

use crate::input::data::GameAction;
use crate::input::keyboard::is_action_just_pressed;
use crate::network::leave::{leaving, LeaveGame, Leaving};
use crate::network::save::send_save_request_to_server;
use crate::network::session::SessionOrigin;
use crate::network::LocalSaves;
use crate::player::CurrentPlayerMarker;
use crate::state::{GameSet, GameState, KeyMap};
use crate::ui::assets::{load_font, FONT_PATH, MONO_FONT_PATH};
use crate::ui::hud::boss::BossBarRoot;
use crate::ui::hud::chat::fade_chat_messages_system;
use crate::ui::hud::claude::button::{spawn_claude_button, ClaudeButton};
use crate::ui::hud::item_browser::browser_takes_escape;
use crate::ui::hud::minimap::MinimapRoot;
use crate::ui::hud::reticle::show_reticle;
use crate::ui::hud::sidebar::SidebarRoot;
use crate::ui::hud::{HudBottom, InventoryRoot, UIMode, UiDialog};
use crate::ui::menus::death::DeathScreen;
use crate::ui::menus::journal::{JournalRoot, OpenJournal};
use crate::ui::menus::modal_open;
use crate::ui::menus::settings::controls::{key_label, KeyCapture};
use crate::ui::menus::settings::{close_settings, spawn_settings, SettingsContext, SettingsRoot};
use crate::ui::menus::worlds::day_of;
use crate::ui::quit::QuittingCard;
use crate::ui::theme;
use crate::ui::widgets::button::{button, set_label, ButtonVariant};
use crate::ui::widgets::corner_button::spawn_corner;
use crate::ui::widgets::focus::{keep_focus_inside, ArrowNav};
use crate::ui::widgets::hints::{hint_bar_of, HintBar, HINT_BAR_HEIGHT};
use crate::ui::widgets::text_field::{text_field_focused, TextFieldSystems};
use crate::ui::widgets::toast::{show_toast, ToastKind};
use crate::world::time::{local_clock, ClientTime, LocalHour};

/// What the pause menu is called to a screen reader, and its title when the session has no
/// name. Not "Paused": the server keeps ticking beneath it.
pub const PAUSE_TITLE: &str = "pause.title";

/// What Escape does in the pause menu, in its key hints.
const BACK_HINT: &str = "Back to game";
/// What the key of the Journal does, in the key hints.
const JOURNAL_HINT: &str = "Journal";
/// What the key of the threads of Claude does, in the key hints.
const CLAUDE_HINT: &str = "Claude";

/// The label of "Save now", and of "Save and quit to title", while the world is being saved; the
/// state of the save meanwhile.
pub const SAVING: &str = "pause.saving";

/// The toast once the world is saved.
pub const WORLD_SAVED: &str = "pause.saved";

/// The toast when the world was not saved, or not in time; the state of the save since.
pub const SAVE_FAILED: &str = "pause.save_failed";

/// The state of the save of a world that wrote none since it was entered.
pub const NOT_SAVED: &str = "pause.not_saved";

/// How long "Save now" waits for the world to be written before saying it could not be saved.
pub const SAVE_TIMEOUT: Duration = Duration::from_secs(10);

/// How long a save is "just now".
const JUST_NOW: Duration = Duration::from_secs(5);

/// The width of the panel of the pause menu.
const PANEL_WIDTH: f32 = 420.0;
/// The side of the dot of the state of the save.
const SAVE_DOT: f32 = 7.0;

/// The root of the pause menu, spawned when it opens and despawned when it closes.
#[derive(Component)]
pub struct PauseMenu;

/// A request to close the pause menu, on its root, applied in `PostUpdate`: the key or the click
/// that asked for it must not also act on the game.
#[derive(Component)]
struct ClosePause;

/// The buttons of the pause menu.
#[derive(Component, Clone, Copy, PartialEq, Eq, Debug)]
pub enum PauseButton {
    BackToGame,
    /// Opens the Journal on the tab seen last (`ui/menus/journal.rs`): the progress, the Codex,
    /// the map and the rules of the world.
    Journal,
    Settings,
    /// The button beside Save and quit, at the foot of the menu of a world.
    SaveNow,
    SaveAndQuit,
}

impl PauseButton {
    pub fn label(self) -> &'static str {
        match self {
            PauseButton::BackToGame => tr("pause.back"),
            PauseButton::Journal => tr("journal.title"),
            PauseButton::Settings => tr("settings.title"),
            PauseButton::SaveNow => tr("pause.save_now"),
            PauseButton::SaveAndQuit => tr("pause.save_quit"),
        }
    }

    /// Whether the button leaves the game: it sits apart from the others.
    pub fn leaves(self) -> bool {
        matches!(self, PauseButton::SaveAndQuit)
    }
}

/// A save asked by "Save now": the counts of saves written and failed when it was asked, and
/// when.
#[derive(Resource)]
pub struct SaveNow {
    pub from: u64,
    pub failures: u64,
    pub since: Instant,
}

/// The saves of the world played last, watched for a failing autosave: the counts last seen,
/// whether a failure was told since the last save written, when that save was seen, and whether
/// one failed since.
#[derive(Resource)]
struct AutosaveWatch {
    saves: SaveCounter,
    saved: u64,
    failed: u64,
    told: bool,
    last_saved: Option<Instant>,
    failing: bool,
}

/// `Some(true)` once the counter passed `from`, `Some(false)` once a save `failed` since, or
/// after SAVE_TIMEOUT, else `None`.
pub fn save_outcome(from: u64, now: u64, failed: bool, elapsed: Duration) -> Option<bool> {
    if now > from {
        Some(true)
    } else if failed || elapsed >= SAVE_TIMEOUT {
        Some(false)
    } else {
        None
    }
}

/// What the pause menu says of the save of the world.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum SaveState {
    /// A save was asked, or the world is left: it is being written.
    Saving,
    /// The last save failed.
    Failed,
    /// The last save was written that long ago.
    Saved(Duration),
    /// No save was written since the world was entered.
    NotYet,
}

/// The state of the save: `saving` while one is awaited, else `failing` when the last one
/// failed, else how long ago the last one was written, if one was.
pub fn save_state(saving: bool, failing: bool, since_saved: Option<Duration>) -> SaveState {
    match since_saved {
        _ if saving => SaveState::Saving,
        _ if failing => SaveState::Failed,
        Some(elapsed) => SaveState::Saved(elapsed),
        None => SaveState::NotYet,
    }
}

impl SaveState {
    /// The line of the pause menu: "Saved 12 s ago", in the largest whole unit.
    pub fn text(self) -> String {
        match self {
            SaveState::Saving => tr(SAVING).to_string(),
            SaveState::Failed => tr(SAVE_FAILED).to_string(),
            SaveState::NotYet => tr(NOT_SAVED).to_string(),
            SaveState::Saved(elapsed) if elapsed < JUST_NOW => tr("pause.saved_now").to_string(),
            SaveState::Saved(elapsed) => {
                let secs = elapsed.as_secs();
                let (n, key) = match secs {
                    0..60 => (secs, "pause.saved_seconds"),
                    60..3600 => (secs / 60, "pause.saved_minutes"),
                    _ => (secs / 3600, "pause.saved_hours"),
                };
                trf(key, &[("n", &n)])
            }
        }
    }

    /// The colour of the dot of the pill of the save.
    fn color(self) -> Color {
        match self {
            SaveState::Saving => theme::accent(),
            SaveState::Failed => theme::danger(),
            SaveState::Saved(_) => theme::ok(),
            SaveState::NotYet => theme::muted(),
        }
    }
}

/// The buttons of the panel of the pause menu, top to bottom: the "Save now" of a world stands
/// beside its way out, at the foot of the panel.
pub fn pause_buttons(_origin: Option<&SessionOrigin>) -> &'static [PauseButton] {
    &[
        PauseButton::BackToGame,
        PauseButton::Journal,
        PauseButton::Settings,
        PauseButton::SaveAndQuit,
    ]
}

/// The line under the name of the world: the game mode of the player and the day. Only what the
/// client knows: a part it does not know is left out.
pub fn pause_subtitle(mode: Option<GameMode>, day: Option<u64>) -> String {
    let parts: Vec<String> = [
        mode.map(|mode| {
            tr(match mode {
                GameMode::Survival => "worlds.mode.survival",
                GameMode::Creative => "worlds.mode.creative",
                GameMode::Adventure => "pause.mode.adventure",
                GameMode::Spectator => "pause.mode.spectator",
                GameMode::Practice => "pause.mode.practice",
            })
            .to_string()
        }),
        day.map(|day| trf("worlds.day", &[("day", &day)])),
    ]
    .into_iter()
    .flatten()
    .collect();
    parts.join(" · ")
}

/// The key hints of the pause menu, as their keys and their action: Escape, then the keys of the
/// Journal and of the threads of Claude, when the player has one for them.
pub fn pause_hints<'a>(
    journal_key: Option<&'a str>,
    claude_key: Option<&'a str>,
) -> Vec<(&'a str, &'static str)> {
    [
        Some(("Esc", BACK_HINT)),
        journal_key.map(|key| (key, JOURNAL_HINT)),
        claude_key.map(|key| (key, CLAUDE_HINT)),
    ]
    .into_iter()
    .flatten()
    .collect()
}

/// What the pause menu is made from: the session, what the client knows of it, and the settings
/// of the player.
#[derive(SystemParam)]
pub(crate) struct PauseContext<'w, 's> {
    origin: Option<Res<'w, SessionOrigin>>,
    key_map: Option<Res<'w, KeyMap>>,
    time: Option<Res<'w, ClientTime>>,
    local: Option<Res<'w, LocalHour>>,
    players: Query<'w, 's, &'static Player, With<CurrentPlayerMarker>>,
    assets: Res<'w, AssetServer>,
}

impl PauseContext<'_, '_> {
    /// The line under the name of the world (`pause_subtitle`).
    fn subtitle(&self) -> String {
        let mode = self.players.single().ok().map(|player| player.game_mode);
        let local = self.local.as_deref();
        let day = self
            .time
            .as_ref()
            .map(|time| day_of(local_clock(time.0, local)));
        pause_subtitle(mode, day)
    }

    /// The first key of `action`, as the screen writes it.
    fn key(&self, action: GameAction) -> Option<String> {
        let keys = self.key_map.as_ref()?.map.get(&action)?;
        keys.first().map(|&key| key_label(key))
    }
}

pub fn pause_plugin(app: &mut App) {
    app.add_message::<PauseAsked>();
    app.add_systems(
        Update,
        toggle_pause_menu
            .after(GameSet::UiMode)
            .run_if(in_state(GameState::Game))
            .run_if(not(modal_open))
            .run_if(not(text_field_focused))
            // the view of the item browser, then its open drawer, close first
            .run_if(not(browser_takes_escape))
            .run_if(not(leaving)),
    )
    // after the menu opens: a menu opened while saving never shows "Save now" enabled; never
    // while leaving, whose buttons stay disabled
    .add_systems(
        Update,
        watch_save_now
            .after(toggle_pause_menu)
            .run_if(in_state(GameState::Game))
            .run_if(resource_exists::<SaveNow>)
            .run_if(not(leaving)),
    )
    .add_systems(Update, show_leaving.run_if(leaving))
    .add_systems(
        Update,
        (
            show_save_state.after(watch_save_now),
            keep_the_focus_in_the_menu,
        )
            .after(toggle_pause_menu)
            .run_if(any_with_component::<PauseMenu>),
    )
    // a failure "Save now" waits for is its to tell; the last save of a world left, or of its
    // server finishing in the background, is still told in the menus
    .add_systems(
        Update,
        watch_autosaves
            .before(watch_save_now)
            .run_if(resource_exists::<AutosaveWatch>),
    )
    .add_systems(OnEnter(GameState::Game), watch_the_saves_of_the_world)
    .add_systems(OnExit(GameState::Game), |mut commands: Commands| {
        commands.remove_resource::<SaveNow>();
    })
    // the HUD hides in the frame the menus first show, and shows again in the frame they are
    // gone; the chat lines over the game too, also in the frame the chat closes
    .add_systems(
        PostUpdate,
        (
            close_pause_menu,
            (
                hide_hud_under_menus,
                show_reticle,
                fade_chat_messages_system.after(TextFieldSystems),
            )
                .after(close_pause_menu)
                .after(close_settings)
                .before(VisibilitySystems::VisibilityPropagate)
                .run_if(in_state(GameState::Game)),
        ),
    );
}

/// The overlays the game's HUD hides under: the pause menu, the in-game settings, the Journal
/// (the progress, the Codex, the world map and the rules), the card shown while quitting, the
/// death screen, the results of a round, the profile and the Workshop. An overlay over the game
/// joins them here, so that the hotbar, the reticle and the chat lines all hide under it.
pub type Overlays<'w, 's> = Query<
    'w,
    's,
    (),
    Or<(
        With<PauseMenu>,
        With<SettingsRoot>,
        With<JournalRoot>,
        With<QuittingCard>,
        With<DeathScreen>,
        With<crate::ui::widgets::drawer::Drawer>,
    )>,
>;

/// Whether an overlay is open over the game.
pub fn overlay_open(overlays: Overlays) -> bool {
    !overlays.is_empty()
}

/// The screens that open over the pause menu, and take Escape and the focus for themselves: the
/// settings, the Journal, the profile, the Workshop and the drawers (the friends, Claude).
type OverPause<'w, 's> = Query<
    'w,
    's,
    (),
    Or<(
        With<SettingsRoot>,
        With<JournalRoot>,
        With<crate::ui::widgets::drawer::Drawer>,
    )>,
>;

/// Asks for the pause menu during gameplay, as Escape does, but never closes it: in a page, the
/// browser takes Escape for itself to release the pointer lock, and only says the lock was lost
/// (`web::page`).
#[derive(Message, Debug, Clone, Copy)]
pub struct PauseAsked;

/// Escape opens the pause menu during gameplay, closes the inventory, or asks the pause menu to
/// close. The settings and the Journal, over the pause menu or over the game, and a key slot
/// waiting for a key, take Escape for themselves. A pause asked (`PauseAsked`) opens it the same
/// way, and leaves it open.
#[allow(clippy::too_many_arguments)]
pub(crate) fn toggle_pause_menu(
    keys: Res<ButtonInput<KeyCode>>,
    mut asked: MessageReader<PauseAsked>,
    key_map: Res<KeyMap>,
    ui_mode: Res<UIMode>,
    capture: Res<KeyCapture>,
    menus: Query<Entity, With<PauseMenu>>,
    over: OverPause,
    mut inventory: Query<&mut Visibility, With<InventoryRoot>>,
    context: PauseContext,
    mut focus_visible: ResMut<InputFocusVisible>,
    mut commands: Commands,
) {
    let escape = is_action_just_pressed(GameAction::Escape, &keys, &key_map);
    let asked = asked.read().count() > 0;
    if !escape && !asked {
        return;
    }
    if !over.is_empty() || capture.is_active() {
        return;
    }
    if let Ok(menu) = menus.single() {
        if escape {
            commands.entity(menu).insert(ClosePause);
        }
    } else if *ui_mode == UIMode::Closed {
        spawn_pause_menu(&mut commands, &context);
        // opened from the keyboard: the ring shows where Enter goes
        focus_visible.0 = true;
    } else if !escape {
        // a dialog is open: the game is not played
    } else if let Ok(mut inventory) = inventory.single_mut() {
        // the chat closes itself
        *inventory = Visibility::Hidden;
    }
}

/// The text of the state of the save of the world, in the pause menu.
#[derive(Component)]
pub struct SaveStateLine;

/// The dot of the pill of the state of the save, in the colour of the state.
#[derive(Component)]
struct SaveStateDot;

/// The pill of the state of the save: hidden while there is no state to say.
#[derive(Component)]
struct SaveStatePill;

/// Spawns the pause menu of the session of `context`, the focus on Back to game: the panel, the
/// key hints, the Friends and Claude buttons. In the waiting room of a mini-game, Ready and Back to
/// lobby follow Back to game.
pub(crate) fn spawn_pause_menu(commands: &mut Commands, context: &PauseContext) {
    let assets = &context.assets;
    let origin = context.origin.as_deref();
    let font: Handle<Font> = assets.load(FONT_PATH);
    let root = commands
        .spawn((
            PauseMenu,
            UiDialog,
            // the role before the label: the label's default node must not win
            AccessibilityNode(accesskit::Node::new(Role::Dialog)),
            AccessibleLabel::new(tr(PAUSE_TITLE)),
            TabGroup::modal(),
            // the arrows go from the panel to the buttons of the corners
            ArrowNav,
            Node {
                position_type: PositionType::Absolute,
                width: percent(100),
                height: percent(100),
                justify_content: JustifyContent::Center,
                align_items: AlignItems::Center,
                padding: UiRect::bottom(px(HINT_BAR_HEIGHT)),
                ..default()
            },
            BackgroundColor(theme::bevel_lo().with_alpha(0.6)),
            Visibility::Visible,
            GlobalZIndex(5),
            DespawnOnExit(GameState::Game),
        ))
        .id();
    let panel = commands
        .spawn((
            Node {
                flex_direction: FlexDirection::Column,
                row_gap: px(theme::space_l()),
                padding: UiRect::all(px(theme::space_xl())),
                border: UiRect::all(px(theme::bevel_width())),
                width: px(PANEL_WIDTH),
                max_width: percent(90),
                ..default()
            },
            BackgroundColor(theme::panel()),
            theme::panel_border(),
            ChildOf(root),
        ))
        .id();
    // the name and its line, centred over the buttons as in the mockup of Braise
    let header = commands
        .spawn((
            Node {
                flex_direction: FlexDirection::Column,
                align_items: AlignItems::Center,
                row_gap: px(theme::space_xs()),
                ..default()
            },
            ChildOf(panel),
        ))
        .id();
    // the name of the world or of the server stands for a title
    let title = origin.map_or(tr(PAUSE_TITLE), |origin| origin.name());
    commands.spawn((
        Text::new(title),
        TextFont {
            font: font.clone().into(),
            font_size: px(theme::font_xl()).into(),
            ..default()
        },
        TextColor(theme::strong()),
        // a long name without spaces breaks rather than leave the panel
        TextLayout::new(Justify::Center, LineBreak::WordOrCharacter),
        ChildOf(header),
    ));
    // the mode and the day, and the state of the save, in pills under the name, as in the mockup
    // of Braise
    let saves = true;
    let subtitle = context.subtitle();
    if !subtitle.is_empty() || saves {
        let pills = commands
            .spawn((
                Node {
                    flex_wrap: FlexWrap::Wrap,
                    justify_content: JustifyContent::Center,
                    column_gap: px(6.0),
                    row_gap: px(theme::space_xs()),
                    margin: UiRect::top(px(theme::space_xs())),
                    ..default()
                },
                ChildOf(header),
            ))
            .id();
        if !subtitle.is_empty() {
            // a world is played in its mode: green, as the states of Braise; a server, plain
            let (ground, ink, dot) = if origin.is_some_and(SessionOrigin::is_world) {
                (theme::state_ok_ground(), theme::ok_hover(), theme::ok())
            } else {
                (theme::raise(), theme::text_2(), theme::faint())
            };
            let (pill, _) = spawn_pill(commands, pills, ground, dot);
            commands.spawn((
                Text::new(subtitle),
                pill_font(),
                TextColor(ink),
                ChildOf(pill),
            ));
        }
        if saves {
            // its dot and its text are written by `show_save_state`
            let (pill, dot) = spawn_pill(commands, pills, theme::raise(), Color::NONE);
            commands.entity(dot).insert(SaveStateDot);
            commands.entity(pill).insert(SaveStatePill);
            commands.spawn((
                SaveStateLine,
                Text::default(),
                pill_font(),
                TextColor(theme::text_2()),
                ChildOf(pill),
            ));
        }
    }
    let column = commands
        .spawn((
            Node {
                flex_direction: FlexDirection::Column,
                row_gap: px(theme::space_s()),
                ..default()
            },
            ChildOf(panel),
        ))
        .id();
    let mut first = None;
    for &action in pause_buttons(origin) {
        // a world's way out stands beside Save now, at the foot of the panel
        if saves && action == PauseButton::SaveAndQuit {
            continue;
        }
        let label = action.label();
        // back to the game is the one primary action of the panel
        let variant = if action == PauseButton::BackToGame {
            ButtonVariant::Primary
        } else {
            ButtonVariant::Default
        };
        let mut entity = commands.spawn((
            button(label, variant, font.clone()),
            action,
            observe(act_on_pause_button),
            ChildOf(column),
        ));
        if first.is_none() {
            entity.insert(AutoFocus);
            first = Some(entity.id());
        }
        if action.leaves() {
            entity
                .entry::<Node>()
                .and_modify(|mut node| node.margin = UiRect::top(px(theme::space_l())));
        }
    }
    if saves {
        spawn_save_row(commands, column, &font);
    }
    let (journal_key, claude_key) = (
        context.key(GameAction::OpenCodex),
        context.key(GameAction::OpenThreads),
    );
    commands.spawn((
        hint_bar_of(
            &pause_hints(journal_key.as_deref(), claude_key.as_deref()),
            font.clone(),
            assets.load(MONO_FONT_PATH),
        ),
        ChildOf(root),
    ));
    let corner = spawn_corner(commands, root);
    spawn_claude_button(commands, corner, font.clone());
    keep_focus_inside(commands, root, first);
}

/// A pill of Braise in `parent`, on `ground`, with its square dot of `dot`; its text goes after
/// the dot. The dot is the `SaveStateDot` of the pill of the save.
fn spawn_pill(
    commands: &mut Commands,
    parent: Entity,
    ground: Color,
    dot: Color,
) -> (Entity, Entity) {
    let pill = commands
        .spawn((
            Node {
                align_items: AlignItems::Center,
                column_gap: px(6.0),
                padding: UiRect::axes(px(theme::space_s()), px(2.0)),
                ..default()
            },
            BackgroundColor(ground),
            ChildOf(parent),
        ))
        .id();
    let dot = commands
        .spawn((
            Node {
                width: px(SAVE_DOT),
                height: px(SAVE_DOT),
                flex_shrink: 0.0,
                ..default()
            },
            BackgroundColor(dot),
            ChildOf(pill),
        ))
        .id();
    (pill, dot)
}

/// The text of a pill: the label font, smaller than the lines.
fn pill_font() -> TextFont {
    crate::ui::fonts::label_font(theme::font_button_s())
}

/// Spawns, at the foot of the buttons in `column`, "Save now" and "Save and quit" side by side,
/// the way out the wider, as in the mockup of Braise.
fn spawn_save_row(commands: &mut Commands, column: Entity, font: &Handle<Font>) {
    let row = commands
        .spawn((
            Node {
                column_gap: px(theme::space_s()),
                margin: UiRect::top(px(theme::space_s())),
                ..default()
            },
            ChildOf(column),
        ))
        .id();
    for (action, grow) in [(PauseButton::SaveNow, 1.0), (PauseButton::SaveAndQuit, 2.0)] {
        commands
            .spawn((
                button(action.label(), ButtonVariant::Default, font.clone()),
                action,
                observe(act_on_pause_button),
                ChildOf(row),
            ))
            .entry::<Node>()
            .and_modify(move |mut node| {
                // the room their labels need, the rest shared out a third and two thirds: the
                // labels of the longest language hold on one line each
                node.flex_grow = grow;
                node.padding = UiRect::axes(px(theme::space_s()), px(theme::space_s()));
            });
    }
}

/// Gives the focus back to the pause menu when nothing has it and no screen is open over it: a
/// screen opened over the menu by its key (the Journal, the friends) had no button to give the
/// focus back to, and the keyboard would be left without a way in.
fn keep_the_focus_in_the_menu(
    buttons: Query<(Entity, &PauseButton)>,
    over: OverPause,
    mut focus: ResMut<InputFocus>,
) {
    if focus.get().is_some() || !over.is_empty() {
        return;
    }
    let back = buttons
        .iter()
        .find(|(_, action)| **action == PauseButton::BackToGame);
    if let Some((back, _)) = back {
        focus.set(back, FocusCause::Navigated);
    }
}

/// Writes the state of the save of the world in the pause menu: being saved, failed, or how
/// long ago it was saved, from what `watch_autosaves` saw. A world whose saves are not counted
/// shows no state.
fn show_save_state(
    watch: Option<Res<AutosaveWatch>>,
    save_now: Option<Res<SaveNow>>,
    leaving: Option<Res<Leaving>>,
    mut lines: Query<&mut Text, With<SaveStateLine>>,
    mut pills: Query<&mut Node, With<SaveStatePill>>,
    mut dots: Query<&mut BackgroundColor, With<SaveStateDot>>,
) {
    let state = watch.map(|watch| {
        save_state(
            save_now.is_some() || leaving.is_some(),
            watch.failing,
            watch.last_saved.map(|saved| saved.elapsed()),
        )
    });
    let (text, color) = state.map_or((String::new(), Color::NONE), |state| {
        (state.text(), state.color())
    });
    for mut pill in &mut pills {
        let display = if text.is_empty() {
            Display::None
        } else {
            Display::Flex
        };
        if pill.display != display {
            pill.display = display;
        }
    }
    // the text of the pill stays plain: its dot says the state
    for mut line in &mut lines {
        if line.0 != text {
            line.0.clone_from(&text);
        }
    }
    for mut dot in &mut dots {
        dot.set_if_neq(BackgroundColor(color));
    }
}

/// Carries out the button of the pause menu that was activated. The death screen has the
/// leaving one too.
#[allow(clippy::too_many_arguments)]
pub(crate) fn act_on_pause_button(
    event: On<Activate>,
    buttons: Query<&PauseButton>,
    menus: Query<Entity, With<PauseMenu>>,
    settings: Query<(), With<SettingsRoot>>,
    saves: Option<Res<LocalSaves>>,
    mut client: ResMut<RenetClient>,
    assets: Res<AssetServer>,
    mut commands: Commands,
) {
    let Ok(action) = buttons.get(event.entity) else {
        return;
    };
    match action {
        PauseButton::BackToGame => {
            for menu in &menus {
                commands.entity(menu).insert(ClosePause);
            }
        }
        PauseButton::Journal => {
            commands.queue(OpenJournal {
                tab: None,
                opener: Some(event.entity),
            });
        }
        PauseButton::Settings => {
            if settings.is_empty() {
                let opener = Some(event.entity);
                spawn_settings(&mut commands, &assets, SettingsContext::Game, opener);
            }
        }
        PauseButton::SaveNow => {
            send_save_request_to_server(&mut client);
            // the embedded server counts its saves: the button waits for this one
            if let Some(saves) = saves {
                commands.insert_resource(SaveNow {
                    from: saves.0.get(),
                    failures: saves.0.failures(),
                    since: Instant::now(),
                });
                commands
                    .entity(event.entity)
                    .queue(set_label(tr(SAVING)))
                    .insert(InteractionDisabled);
            }
        }
        PauseButton::SaveAndQuit => commands.trigger(LeaveGame),
    }
}

/// Says in a toast whether the save asked by "Save now" was written, and gives the button back.
/// A menu opened again while the world is being saved shows the button waiting. A failure it
/// told, even one it gave up waiting for, is told: the autosave watch does not tell it again.
fn watch_save_now(
    save: Res<SaveNow>,
    saves: Res<LocalSaves>,
    autosaves: Option<ResMut<AutosaveWatch>>,
    buttons: Query<(Entity, &PauseButton, Has<InteractionDisabled>)>,
    assets: Res<AssetServer>,
    mut commands: Commands,
) {
    let failed = saves.0.failures() > save.failures;
    let outcome = save_outcome(save.from, saves.0.get(), failed, save.since.elapsed());
    for (entity, &action, disabled) in &buttons {
        if action != PauseButton::SaveNow {
            continue;
        }
        let mut button = commands.entity(entity);
        match outcome {
            None if !disabled => {
                button
                    .queue(set_label(tr(SAVING)))
                    .insert(InteractionDisabled);
            }
            None => {}
            Some(_) => {
                button
                    .queue(set_label(action.label()))
                    .remove::<InteractionDisabled>();
            }
        }
    }
    let Some(saved) = outcome else {
        return;
    };
    let (text, kind) = if saved {
        (tr(WORLD_SAVED), ToastKind::Info)
    } else {
        if let Some(mut autosaves) = autosaves {
            autosaves.told = true;
            autosaves.failing = true;
            autosaves.failed = saves.0.failures();
        }
        (tr(SAVE_FAILED), ToastKind::Error)
    };
    show_toast(&mut commands, text, kind, load_font(&assets));
    commands.remove_resource::<SaveNow>();
}

/// While the game is left for the title, the pause menu waits: every button is disabled, the
/// Friends and Claude ones too, the leaving one reads "Saving...", and its hints, which no key follows any
/// more, are hidden.
fn show_leaving(
    buttons: Query<(Entity, &PauseButton), Without<InteractionDisabled>>,
    corner: Query<Entity, (Or<(With<ClaudeButton>,)>, Without<InteractionDisabled>)>,
    menus: Query<&Children, With<PauseMenu>>,
    mut hints: Query<&mut Visibility, With<HintBar>>,
    mut commands: Commands,
) {
    for (entity, &action) in &buttons {
        let mut button = commands.entity(entity);
        button.insert(InteractionDisabled);
        if action == PauseButton::SaveAndQuit {
            button.queue(set_label(tr(SAVING)));
        }
    }
    if !menus.is_empty() {
        for button in &corner {
            commands.entity(button).insert(InteractionDisabled);
        }
    }
    for children in &menus {
        let mut bars = hints.iter_many_mut(children);
        while let Some(mut visibility) = bars.fetch_next() {
            visibility.set_if_neq(Visibility::Hidden);
        }
    }
}

/// Watches the saves of the world entered, if the embedded server counts them. A server session
/// watches none: the saves left from a world played earlier are not its own.
fn watch_the_saves_of_the_world(
    saves: Option<Res<LocalSaves>>,
    origin: Option<Res<SessionOrigin>>,
    mut commands: Commands,
) {
    let Some(saves) = saves else {
        return;
    };
    commands.insert_resource(AutosaveWatch {
        saved: saves.0.get(),
        failed: saves.0.failures(),
        saves: saves.0.clone(),
        told: false,
        last_saved: None,
        failing: false,
    });
}

/// Says in an error toast that the world could not be saved, at the first failed save after one
/// written (or since the game began): a disk that keeps failing is told once, not at every
/// autosave. A failure while "Save now" waits is told by it, except while leaving, when "Save
/// now" says nothing any more. Once the saves are forgotten, their server joined, the watch reads
/// them a last time and goes.
fn watch_autosaves(
    mut watch: ResMut<AutosaveWatch>,
    local_saves: Option<Res<LocalSaves>>,
    save_now: Option<Res<SaveNow>>,
    leaving: Option<Res<Leaving>>,
    assets: Res<AssetServer>,
    mut commands: Commands,
) {
    let (saved, failed) = (watch.saves.get(), watch.saves.failures());
    if saved > watch.saved {
        watch.told = false;
        watch.last_saved = Some(Instant::now());
        watch.failing = false;
    }
    if failed > watch.failed {
        watch.failing = true;
    }
    if failed > watch.failed && !watch.told {
        watch.told = true;
        if save_now.is_none() || leaving.is_some() {
            show_toast(
                &mut commands,
                crate::i18n::tr(SAVE_FAILED),
                ToastKind::Error,
                load_font(&assets),
            );
        }
    }
    watch.saved = saved;
    watch.failed = failed;
    if local_saves.is_none() {
        commands.remove_resource::<AutosaveWatch>();
    }
}

/// Closes the pause menu asked to close; nothing has the focus in the game.
fn close_pause_menu(
    menus: Query<Entity, (With<PauseMenu>, With<ClosePause>)>,
    mut focus: ResMut<InputFocus>,
    mut commands: Commands,
) {
    for menu in &menus {
        commands.entity(menu).despawn();
        focus.clear();
    }
}

/// What the HUD tells of a round of a mini-game as it is now.
type OfTheRound = Or<(With<SidebarRoot>, With<BossBarRoot>)>;

/// Hides the hotbar, its item name and the minimap under the overlays: nothing there concerns
/// them, and the hint bar would cover the hotbar in part. Under a replay too, with the score, the
/// clock and the bars of the round: they tell of now, not of the moment shown.
fn hide_hud_under_menus(
    overlays: Overlays,
    replays: Option<Res<crate::replay::Replays>>,
    mut hud: Query<&mut Visibility, Or<(With<HudBottom>, With<MinimapRoot>)>>,
    mut round: Query<&mut Visibility, (OfTheRound, Without<HudBottom>, Without<MinimapRoot>)>,
) {
    let shown = |hidden| match hidden {
        true => Visibility::Hidden,
        false => Visibility::Inherited,
    };
    let replayed = replays.is_some_and(|replays| replays.plays());
    let of_the_player = shown(replayed || overlay_open(overlays));
    for mut visibility in &mut hud {
        visibility.set_if_neq(of_the_player);
    }
    for mut visibility in &mut round {
        visibility.set_if_neq(shown(replayed));
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::network::leave::Leaving;
    use crate::network::setup::LocalSaves;
    use bevy::state::app::StatesPlugin;
    use shared::SaveCounter;
    use std::collections::BTreeMap;

    fn app(ui_mode: UIMode) -> App {
        let mut app = App::new();
        app.add_plugins((MinimalPlugins, AssetPlugin::default(), StatesPlugin))
            .init_asset::<Font>()
            .init_state::<GameState>()
            .init_resource::<ButtonInput<KeyCode>>()
            .init_resource::<InputFocus>()
            .init_resource::<InputFocusVisible>()
            .init_resource::<KeyCapture>()
            .insert_resource(KeyMap {
                map: BTreeMap::from([(GameAction::Escape, vec![KeyCode::Escape])]),
            })
            .insert_resource(ui_mode)
            .add_message::<PauseAsked>()
            .add_systems(Update, toggle_pause_menu)
            .add_systems(PostUpdate, close_pause_menu);
        app.world_mut().spawn((InventoryRoot, Visibility::Visible));
        crate::i18n::on_the_test_thread(&mut app);
        app
    }

    /// Presses Escape anew: the input is not cleared between the updates of a bare app.
    fn press_escape(app: &mut App) {
        let mut keys = app.world_mut().resource_mut::<ButtonInput<KeyCode>>();
        keys.reset_all();
        keys.press(KeyCode::Escape);
    }

    fn menus(app: &mut App) -> usize {
        app.world_mut()
            .query_filtered::<(), With<PauseMenu>>()
            .iter(app.world())
            .count()
    }

    fn inventory(app: &mut App) -> Visibility {
        *app.world_mut()
            .query_filtered::<&Visibility, With<InventoryRoot>>()
            .single(app.world())
            .unwrap()
    }

    fn a_world() -> SessionOrigin {
        SessionOrigin::World {
            name: "Survie".to_string(),
        }
    }

    #[test]
    fn the_state_of_the_save_is_the_latest_news_of_it() {
        let s = Duration::from_secs;
        assert_eq!(save_state(false, false, None), SaveState::NotYet);
        assert_eq!(save_state(false, false, Some(s(3))), SaveState::Saved(s(3)));
        assert_eq!(save_state(false, true, Some(s(3))), SaveState::Failed);
        assert_eq!(save_state(true, true, Some(s(3))), SaveState::Saving);
        let lines = [
            SaveState::NotYet,
            SaveState::Saving,
            SaveState::Failed,
            SaveState::Saved(s(0)),
            SaveState::Saved(s(30)),
            SaveState::Saved(s(300)),
            SaveState::Saved(s(30_000)),
        ]
        .map(SaveState::text);
        for (at, line) in lines.iter().enumerate() {
            assert!(!line.is_empty());
            assert!(!lines[..at].contains(line), "{lines:?}");
        }
    }

    #[test]
    fn a_save_is_told_once_written_or_after_ten_seconds() {
        let s = Duration::from_secs;
        assert_eq!(save_outcome(5, 5, false, s(1)), None);
        assert_eq!(save_outcome(5, 6, false, s(1)), Some(true));
        assert_eq!(save_outcome(5, 5, false, s(10)), Some(false));
        assert_eq!(save_outcome(5, 6, false, s(11)), Some(true));
    }

    #[test]
    fn a_failed_save_is_told_at_once_unless_another_save_was_written() {
        let s = Duration::from_secs;
        assert_eq!(save_outcome(5, 5, true, s(1)), Some(false));
        assert_eq!(save_outcome(5, 6, true, s(1)), Some(true));
    }

    /// An app in the game with the systems of the pause menu, and a save asked by "Save now" that
    /// is not written yet.
    fn saving_app(saves: &SaveCounter) -> App {
        let mut app = App::new();
        app.add_plugins((MinimalPlugins, AssetPlugin::default(), StatesPlugin))
            .init_asset::<Font>()
            .insert_state(GameState::Game)
            .init_resource::<ButtonInput<KeyCode>>()
            .init_resource::<InputFocus>()
            .init_resource::<InputFocusVisible>()
            .init_resource::<KeyCapture>()
            .insert_resource(KeyMap {
                map: BTreeMap::from([(GameAction::Escape, vec![KeyCode::Escape])]),
            })
            .insert_resource(UIMode::Closed)
            .init_resource::<crate::camera::staging::CameraAway>()
            .insert_resource(LocalSaves(saves.clone()))
            .insert_resource(SaveNow {
                from: saves.get(),
                failures: saves.failures(),
                since: Instant::now(),
            })
            .add_plugins(pause_plugin);
        crate::i18n::on_the_test_thread(&mut app);
        app
    }

    /// Opens the pause menu with Escape, then lets go of the key.
    fn open_pause_menu(app: &mut App) {
        press_escape(app);
        app.update();
        app.world_mut()
            .resource_mut::<ButtonInput<KeyCode>>()
            .reset_all();
    }

    /// The label of "Save now", and whether it is disabled.
    fn save_now(app: &mut App) -> (String, bool) {
        let world = app.world_mut();
        let (label, disabled, children) = world
            .query::<(
                &PauseButton,
                &AccessibleLabel,
                Has<InteractionDisabled>,
                &Children,
            )>()
            .iter(world)
            .find(|(action, ..)| **action == PauseButton::SaveNow)
            .map(|(_, label, disabled, children)| (label.0.clone(), disabled, children[0]))
            .unwrap();
        assert_eq!(world.get::<Text>(children).unwrap().0, label);
        (label, disabled)
    }

    #[test]
    fn a_menu_opened_while_saving_shows_save_now_waiting_from_its_first_frame() {
        let mut app = saving_app(&SaveCounter::default());
        open_pause_menu(&mut app);
        assert_eq!(save_now(&mut app), (tr(SAVING).to_string(), true));
    }

    #[test]
    fn a_failed_save_says_so_at_once_and_gives_save_now_back() {
        let saves = SaveCounter::default();
        let mut app = saving_app(&saves);
        open_pause_menu(&mut app);
        saves.bump_failure();
        app.update();
        assert_eq!(
            save_now(&mut app),
            (tr("pause.save_now").to_string(), false)
        );
        assert!(!app.world().contains_resource::<SaveNow>());
        let world = app.world_mut();
        let alerts: Vec<Option<String>> = world
            .query::<&AccessibilityNode>()
            .iter(world)
            .filter(|node| node.role() == Role::Alert)
            .map(|node| node.label().map(str::to_string))
            .collect();
        assert_eq!(alerts, [Some(tr(SAVE_FAILED).to_string())]);
    }

    fn save_line(app: &mut App) -> String {
        let world = app.world_mut();
        let mut line = world.query_filtered::<&Text, With<SaveStateLine>>();
        line.single(world).unwrap().0.clone()
    }

    #[test]
    fn the_line_of_the_save_follows_the_saves() {
        let saves = SaveCounter::default();
        let mut app = saving_app(&saves);
        open_pause_menu(&mut app);
        app.update();
        assert_eq!(save_line(&mut app), SaveState::Saving.text());
        saves.bump();
        app.update();
        app.update();
        assert_eq!(save_line(&mut app), SaveState::Saved(Duration::ZERO).text());
        saves.bump_failure();
        app.update();
        app.update();
        assert_eq!(save_line(&mut app), SaveState::Failed.text());
        saves.bump();
        app.update();
        app.update();
        assert_eq!(save_line(&mut app), SaveState::Saved(Duration::ZERO).text());
    }

    #[test]
    fn a_world_not_saved_yet_says_so() {
        let mut app = saving_app(&SaveCounter::default());
        app.world_mut().remove_resource::<SaveNow>();
        open_pause_menu(&mut app);
        app.update();
        assert_eq!(save_line(&mut app), SaveState::NotYet.text());
    }

    #[test]
    fn escape_opens_the_pause_menu_during_gameplay() {
        let mut app = app(UIMode::Closed);
        press_escape(&mut app);
        app.update();
        assert_eq!(menus(&mut app), 1);
    }

    #[test]
    fn a_pause_asked_opens_the_pause_menu_and_never_closes_it() {
        let mut app = app(UIMode::Closed);
        app.world_mut().write_message(PauseAsked);
        app.update();
        assert_eq!(menus(&mut app), 1);
        *app.world_mut().resource_mut::<UIMode>() = UIMode::Opened;
        app.world_mut().write_message(PauseAsked);
        app.update();
        assert_eq!(menus(&mut app), 1);
    }

    #[test]
    fn a_pause_asked_leaves_the_inventory_open() {
        let mut app = app(UIMode::Opened);
        app.world_mut().write_message(PauseAsked);
        app.update();
        assert_eq!(menus(&mut app), 0);
        assert_eq!(inventory(&mut app), Visibility::Visible);
    }

    #[test]
    fn escape_closes_the_inventory_instead_of_opening_the_pause_menu() {
        let mut app = app(UIMode::Opened);
        press_escape(&mut app);
        app.update();
        assert_eq!(menus(&mut app), 0);
        assert_eq!(inventory(&mut app), Visibility::Hidden);
    }

    #[test]
    fn escape_while_typing_does_not_open_the_pause_menu() {
        let mut app = app(UIMode::Typing);
        press_escape(&mut app);
        app.update();
        assert_eq!(menus(&mut app), 0);
    }

    #[test]
    fn escape_with_the_settings_open_leaves_the_pause_menu_open() {
        let mut app = app(UIMode::Opened);
        app.world_mut().spawn(PauseMenu);
        app.world_mut().spawn(SettingsRoot {
            context: SettingsContext::Game,
            restore_focus: None,
        });
        press_escape(&mut app);
        app.update();
        assert_eq!(menus(&mut app), 1);
    }

    #[test]
    fn escape_closes_the_pause_menu_only_after_the_frame() {
        let mut app = app(UIMode::Closed);
        press_escape(&mut app);
        app.update();
        assert_eq!(menus(&mut app), 1);
        *app.world_mut().resource_mut::<UIMode>() = UIMode::Opened;
        press_escape(&mut app);
        app.world_mut().run_schedule(Update);
        assert_eq!(menus(&mut app), 1);
        app.world_mut().run_schedule(PostUpdate);
        assert_eq!(menus(&mut app), 0);
    }

    #[test]
    fn while_leaving_the_pause_menu_waits_and_escape_does_nothing() {
        let mut app = saving_app(&SaveCounter::default());
        app.world_mut().remove_resource::<SaveNow>();
        open_pause_menu(&mut app);
        app.world_mut().insert_resource(Leaving {
            since: Instant::now(),
        });
        app.update();
        let world = app.world_mut();
        let buttons: Vec<(PauseButton, bool)> = world
            .query::<(&PauseButton, Has<InteractionDisabled>)>()
            .iter(world)
            .map(|(&action, disabled)| (action, disabled))
            .collect();
        assert!(!buttons.is_empty());
        assert!(buttons.iter().all(|&(_, disabled)| disabled), "{buttons:?}");
        press_escape(&mut app);
        app.update();
        app.update();
        assert_eq!(menus(&mut app), 1);
    }
}
