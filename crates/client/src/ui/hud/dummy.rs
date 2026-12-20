//! The panel of a dummy block: right clicking a dummy opens it with the dummy's skin, its
//! animation and a textarea with one tab per language of the game. Saving sends them to the
//! server (`ClientToServerMessage::SaveDummy`), which locks the dummy; after that the same click
//! opens the panel read-only, showing the text of the current language. All its labels come from
//! the language files, so they change with the language of the game, and the panel is built
//! again when the language changes to keep the tab and the text in step.

use std::collections::BTreeMap;

use accesskit::Role;
use bevy::{
    a11y::AccessibilityNode,
    input::{
        keyboard::{Key, KeyboardInput},
        ButtonState,
    },
    input_focus::{tab_navigation::TabGroup, AutoFocus, FocusedInput, InputFocus},
    prelude::*,
    text::{EditableText, LineBreak},
    ui_widgets::Activate,
};
use bevy_renet::RenetClient;
use shared::messages::ClientToServerMessage;
use shared::players::skin::{PlayerSkin, BUILT_IN_SKINS};
use shared::world::{DummyAnimation, DummyData, DUMMY_TEXT_LENGTH};
use shared::GameFolderPaths;

use super::UiDialog;
use crate::i18n::{language, tr, Language};
use crate::network::SendGameMessageExtension;
use crate::player::skin::{custom_skins_folder, list_custom_skins};
use crate::state::GameState;
use crate::ui::assets::FONT_PATH;
use crate::ui::fonts::{label_font, text_font};
use crate::ui::theme;
use crate::ui::widgets::button::{button, ButtonVariant};
use crate::ui::widgets::dialog::DIALOG_Z;
use crate::ui::widgets::focus::keep_focus_inside;
use crate::ui::widgets::segmented::{spawn_segmented, SegmentChange, Segmented};
use crate::ui::widgets::tabs::{spawn_tabs, TabChange, Tabs};
use crate::ui::widgets::text_field::set_text;

/// The dummy the server asked to open, until the panel opens it.
#[derive(Resource, Default)]
pub struct DummyToOpen(pub Option<(IVec3, DummyData)>);

/// The open panel and what the player chose in it.
#[derive(Resource, Default)]
struct DummyPanel {
    state: Option<PanelState>,
    root: Option<Entity>,
}

/// What the panel shows while it is open. `language` is the code of the active tab (`en`, `fr`,
/// `pt`), which is the language of the game unless the player chose another tab.
struct PanelState {
    at: IVec3,
    skin: PlayerSkin,
    animation: DummyAnimation,
    texts: BTreeMap<String, String>,
    locked: bool,
    tab: usize,
    language: String,
    /// The code of the language of the game the panel was last built in.
    ui_language: String,
    rebuild: bool,
}

/// The root of the open panel.
#[derive(Component)]
struct DummyPanelRoot;

/// The textarea of the editable panel, holding the text of the active language.
#[derive(Component)]
struct DummyTextInput;

/// The placeholder shown in the textarea while it is empty.
#[derive(Component)]
struct DummyPlaceholder;

pub fn dummy_plugin(app: &mut App) {
    app.init_resource::<DummyToOpen>()
        .init_resource::<DummyPanel>()
        .add_systems(
            Update,
            (open_dummy_panel, manage_dummy_panel, update_placeholder)
                .chain()
                .run_if(in_state(GameState::Game)),
        )
        .add_systems(OnExit(GameState::Game), reset_dummy_panel);
}

fn reset_dummy_panel(mut panel: ResMut<DummyPanel>, mut to_open: ResMut<DummyToOpen>) {
    panel.state = None;
    panel.root = None;
    to_open.0 = None;
}

/// Takes the dummy the server sent and prepares the panel for it, editable unless it is locked.
fn open_dummy_panel(mut to_open: ResMut<DummyToOpen>, mut panel: ResMut<DummyPanel>) {
    let Some((at, dummy)) = to_open.0.take() else {
        return;
    };
    let dummy = dummy.sanitized();
    let code = language().code().to_string();
    let tab = Language::ALL
        .iter()
        .position(|lang| lang.code() == code)
        .unwrap_or(0);
    panel.state = Some(PanelState {
        at,
        skin: dummy.skin,
        animation: dummy.animation,
        texts: dummy.texts,
        locked: dummy.locked,
        tab,
        language: code.clone(),
        ui_language: code,
        rebuild: true,
    });
}

/// Rebuilds the panel when something it shows changed, including the language of the game.
fn manage_dummy_panel(
    mut panel: ResMut<DummyPanel>,
    mut commands: Commands,
    assets: Res<AssetServer>,
    paths: Res<GameFolderPaths>,
    inputs: Query<&EditableText, With<DummyTextInput>>,
    mut focus: ResMut<InputFocus>,
) {
    let Some(mut state) = panel.state.take() else {
        if let Some(root) = panel.root.take() {
            commands.entity(root).despawn();
        }
        return;
    };
    let code = language().code();
    if state.ui_language != code {
        capture_text(&mut state, inputs.single().ok());
        let following_game = state.tab == language_tab(&state.language);
        state.ui_language = code.to_string();
        if following_game {
            state.language = code.to_string();
            state.tab = language_tab(code);
        }
        state.rebuild = true;
    }
    if !state.rebuild {
        panel.state = Some(state);
        return;
    }
    state.rebuild = false;
    if let Some(root) = panel.root.take() {
        commands.entity(root).despawn();
    }
    let font: Handle<Font> = assets.load(FONT_PATH);
    let root = spawn_panel(&mut commands, &state, font, &paths);
    panel.root = Some(root);
    panel.state = Some(state);
    focus.clear();
}

fn language_tab(code: &str) -> usize {
    Language::ALL
        .iter()
        .position(|lang| lang.code() == code)
        .unwrap_or(0)
}

/// Keeps the text typed in the textarea in the state before the panel is changed.
fn capture_text(state: &mut PanelState, input: Option<&EditableText>) {
    if state.locked {
        return;
    }
    let Some(input) = input else {
        return;
    };
    let value = input.value().to_string();
    if value.trim().is_empty() {
        state.texts.remove(&state.language);
    } else {
        state.texts.insert(state.language.clone(), value);
    }
}

fn skin_name(skin: &PlayerSkin) -> String {
    match skin {
        PlayerSkin::BuiltIn(name) => name.clone(),
        PlayerSkin::Custom(_) => tr("dummy.custom").to_string(),
    }
}

/// The skins the player may choose from: the built-in ones, then the custom skins in the skins
/// folder, named after their file.
fn skin_choices(paths: &GameFolderPaths) -> Vec<(String, PlayerSkin)> {
    let mut choices: Vec<(String, PlayerSkin)> = BUILT_IN_SKINS
        .iter()
        .map(|name| (name.to_string(), PlayerSkin::BuiltIn(name.to_string())))
        .collect();
    for (file, pixels) in list_custom_skins(&custom_skins_folder(paths)) {
        let name = file
            .strip_suffix(".png")
            .or_else(|| file.strip_suffix(".PNG"))
            .unwrap_or(&file)
            .to_string();
        choices.push((name, PlayerSkin::Custom(pixels)));
    }
    choices
}

fn animation_key(animation: DummyAnimation) -> String {
    format!("dummy.animation.{}", animation.key())
}

/// Builds the panel over the window and returns its root.
fn spawn_panel(
    commands: &mut Commands,
    state: &PanelState,
    font: Handle<Font>,
    paths: &GameFolderPaths,
) -> Entity {
    let title = if state.locked {
        tr("dummy.read_title")
    } else {
        tr("dummy.title")
    };
    let root = commands
        .spawn((
            DummyPanelRoot,
            UiDialog,
            AccessibilityNode(accesskit::Node::new(Role::Dialog)),
            AccessibleLabel::new(title),
            TabGroup::modal(),
            GlobalZIndex(DIALOG_Z),
            Visibility::Visible,
            Node {
                position_type: PositionType::Absolute,
                width: percent(100),
                height: percent(100),
                justify_content: JustifyContent::Center,
                align_items: AlignItems::Center,
                ..default()
            },
            DespawnOnExit(GameState::Game),
        ))
        .observe(escape_closes_panel)
        .id();
    commands.spawn((
        Node {
            position_type: PositionType::Absolute,
            width: percent(100),
            height: percent(100),
            ..default()
        },
        BackgroundColor(theme::bevel_lo().with_alpha(0.6)),
        ChildOf(root),
    ));
    let panel = commands
        .spawn((
            Node {
                flex_direction: FlexDirection::Column,
                row_gap: px(theme::space_m()),
                padding: UiRect::all(px(theme::space_xl())),
                border: UiRect::all(px(theme::bevel_width())),
                width: px(640),
                max_width: percent(92),
                max_height: percent(92),
                overflow: Overflow::scroll_y(),
                ..default()
            },
            BackgroundColor(theme::panel()),
            theme::panel_border(),
            ChildOf(root),
        ))
        .id();
    commands.spawn((
        Text::new(title),
        text_font(theme::font_l()),
        TextColor(theme::text()),
        ChildOf(panel),
    ));

    if state.locked {
        spawn_read_only(commands, panel, state, &font, root);
    } else {
        spawn_editable(commands, panel, state, &font, paths, root);
    }
    root
}

/// The read-only panel of a locked dummy: the text of the active language, and Close.
fn spawn_read_only(
    commands: &mut Commands,
    panel: Entity,
    state: &PanelState,
    font: &Handle<Font>,
    root: Entity,
) {
    commands.spawn((
        Text::new(tr("dummy.text")),
        label_font(theme::font_s()),
        TextColor(theme::muted()),
        ChildOf(panel),
    ));
    let lookup = |code: &str| {
        state
            .texts
            .get(code)
            .map(String::as_str)
            .filter(|text| !text.trim().is_empty())
    };
    let text = lookup(&state.language)
        .or_else(|| lookup("en"))
        .unwrap_or("");
    let shown = if text.trim().is_empty() {
        tr("dummy.empty_text").to_string()
    } else {
        text.to_string()
    };
    commands.spawn((
        Node {
            width: percent(100),
            min_height: px(96),
            padding: UiRect::all(px(theme::space_s())),
            border: UiRect::all(px(theme::bevel_width())),
            ..default()
        },
        BackgroundColor(theme::slot()),
        BorderColor::all(theme::line_strong()),
        ChildOf(panel),
        children![(
            Text::new(shown),
            text_font(theme::font_m()),
            TextColor(theme::text()),
            TextLayout::linebreak(LineBreak::WordBoundary),
        )],
    ));
    commands.spawn((
        Text::new(tr("dummy.locked_note")),
        label_font(theme::font_s()),
        TextColor(theme::muted()),
        TextLayout::linebreak(LineBreak::WordBoundary),
        ChildOf(panel),
    ));
    let actions = action_row(commands, panel);
    let close = commands
        .spawn((
            button(tr("dummy.close"), ButtonVariant::Primary, font.clone()),
            ChildOf(actions),
        ))
        .observe(close_panel)
        .id();
    commands.entity(close).insert(AutoFocus);
    keep_focus_inside(commands, root, Some(close));
}

/// The editable panel: skins, animations, the per-language text tabs and textarea, Save and
/// Close.
fn spawn_editable(
    commands: &mut Commands,
    panel: Entity,
    state: &PanelState,
    font: &Handle<Font>,
    paths: &GameFolderPaths,
    root: Entity,
) {
    // skins: the built-in ones and the custom skins, in rows of six
    commands.spawn((
        Text::new(tr("dummy.skin")),
        label_font(theme::font_s()),
        TextColor(theme::muted()),
        ChildOf(panel),
    ));
    let mut choices = skin_choices(paths);
    if !choices.iter().any(|(_, skin)| *skin == state.skin) {
        choices.push((skin_name(&state.skin), state.skin.clone()));
    }
    let skin_column = commands
        .spawn((
            Node {
                flex_direction: FlexDirection::Column,
                row_gap: px(theme::space_xs()),
                ..default()
            },
            ChildOf(panel),
        ))
        .id();
    let choices: Vec<(String, PlayerSkin)> = choices;
    let mut row = 0;
    while row * 6 < choices.len() {
        let start = row * 6;
        let end = (start + 6).min(choices.len());
        let names: Vec<String> = choices[start..end]
            .iter()
            .map(|(name, _)| name.clone())
            .collect();
        let refs: Vec<&str> = names.iter().map(String::as_str).collect();
        let selected = choices[start..end]
            .iter()
            .position(|(_, skin)| *skin == state.skin)
            .unwrap_or(usize::MAX);
        let group = spawn_segmented(
            commands,
            &Segmented {
                label: tr("dummy.skin"),
                options: &refs,
                selected,
            },
            font.clone(),
        );
        commands.entity(group).insert(ChildOf(skin_column));
        let page: Vec<PlayerSkin> = choices[start..end]
            .iter()
            .map(|(_, skin)| skin.clone())
            .collect();
        commands.entity(group).observe(
            move |change: On<SegmentChange>,
                  mut panel: ResMut<DummyPanel>,
                  inputs: Query<&EditableText, With<DummyTextInput>>| {
                let Some(state) = panel.state.as_mut() else {
                    return;
                };
                capture_text(state, inputs.single().ok());
                if let Some(skin) = page.get(change.index) {
                    if state.skin != *skin {
                        state.skin = skin.clone();
                        state.rebuild = true;
                    }
                }
            },
        );
        row += 1;
    }
    drop(choices);

    // animations
    commands.spawn((
        Text::new(tr("dummy.animation")),
        label_font(theme::font_s()),
        TextColor(theme::muted()),
        ChildOf(panel),
    ));
    let animation_labels: Vec<String> = DummyAnimation::ALL
        .iter()
        .map(|animation| tr(&animation_key(*animation)).to_string())
        .collect();
    let animation_refs: Vec<&str> = animation_labels.iter().map(String::as_str).collect();
    let selected_animation = DummyAnimation::ALL
        .iter()
        .position(|animation| *animation == state.animation)
        .unwrap_or(0);
    let animations = spawn_segmented(
        commands,
        &Segmented {
            label: tr("dummy.animation"),
            options: &animation_refs,
            selected: selected_animation,
        },
        font.clone(),
    );
    commands.entity(animations).insert(ChildOf(panel));
    commands.entity(animations).observe(
        |change: On<SegmentChange>,
         mut panel: ResMut<DummyPanel>,
         inputs: Query<&EditableText, With<DummyTextInput>>| {
            let Some(state) = panel.state.as_mut() else {
                return;
            };
            capture_text(state, inputs.single().ok());
            if let Some(animation) = DummyAnimation::ALL.get(change.index) {
                if state.animation != *animation {
                    state.animation = *animation;
                    state.rebuild = true;
                }
            }
        },
    );

    // text: tabs by language, then the textarea of the chosen language
    commands.spawn((
        Text::new(tr("dummy.text")),
        label_font(theme::font_s()),
        TextColor(theme::muted()),
        ChildOf(panel),
    ));
    let native_names: Vec<&str> = Language::ALL
        .iter()
        .map(|lang| lang.native_name())
        .collect();
    let tab_bar = spawn_tabs(
        commands,
        &Tabs {
            label: tr("dummy.text"),
            tabs: &native_names,
            selected: state.tab.min(native_names.len().saturating_sub(1)),
        },
        font.clone(),
    );
    commands.entity(tab_bar).insert(ChildOf(panel));
    commands.entity(tab_bar).observe(
        |change: On<TabChange>,
         mut panel: ResMut<DummyPanel>,
         inputs: Query<&EditableText, With<DummyTextInput>>| {
            let Some(state) = panel.state.as_mut() else {
                return;
            };
            capture_text(state, inputs.single().ok());
            if let Some(lang) = Language::ALL.get(change.index) {
                if state.tab != change.index {
                    state.tab = change.index;
                    state.language = lang.code().to_string();
                    state.rebuild = true;
                }
            }
        },
    );
    let frame = commands
        .spawn((
            Node {
                width: percent(100),
                min_height: px(156),
                padding: UiRect::all(px(theme::space_s())),
                border: UiRect::all(px(theme::bevel_width())),
                ..default()
            },
            BackgroundColor(theme::slot()),
            BorderColor::all(theme::line_strong()),
            ChildOf(panel),
        ))
        .id();
    let initial = state
        .texts
        .get(&state.language)
        .cloned()
        .unwrap_or_default();
    let input = commands
        .spawn((
            DummyTextInput,
            EditableText {
                max_characters: Some(DUMMY_TEXT_LENGTH),
                ..default()
            },
            TextLayout::linebreak(LineBreak::WordBoundary),
            text_font(theme::font_m()),
            TextColor(theme::text()),
            Node {
                width: percent(100),
                min_height: px(124),
                ..default()
            },
            ChildOf(frame),
        ))
        .id();
    let seed = initial.clone();
    commands
        .entity(input)
        .entry::<EditableText>()
        .and_modify(move |mut text| set_text(&mut text, &seed));
    commands.spawn((
        DummyPlaceholder,
        Text::new(tr("dummy.placeholder")),
        label_font(theme::font_m()),
        TextColor(theme::muted()),
        TextLayout::linebreak(LineBreak::WordBoundary),
        Node {
            position_type: PositionType::Absolute,
            left: px(theme::space_s()),
            top: px(theme::space_s()),
            ..default()
        },
        Pickable::IGNORE,
        Visibility::Hidden,
        ChildOf(frame),
    ));

    let actions = action_row(commands, panel);
    let close = commands
        .spawn((
            button(tr("dummy.close"), ButtonVariant::Default, font.clone()),
            ChildOf(actions),
        ))
        .observe(close_panel)
        .id();
    let save_text = tr("dummy.save").to_string();
    let save = commands
        .spawn((
            button(&save_text, ButtonVariant::Primary, font.clone()),
            ChildOf(actions),
        ))
        .observe(
            move |_: On<Activate>,
                  mut panel: ResMut<DummyPanel>,
                  mut client: ResMut<RenetClient>,
                  inputs: Query<&EditableText, With<DummyTextInput>>,
                  mut focus: ResMut<InputFocus>,
                  mut commands: Commands| {
                let input = inputs.single().ok();
                let Some(state) = panel.state.as_mut() else {
                    return;
                };
                capture_text(state, input);
                client.send_game_message(ClientToServerMessage::SaveDummy {
                    at: state.at,
                    skin: state.skin.clone().validated(),
                    animation: state.animation,
                    texts: state.texts.clone(),
                });
                let root = panel.root.take();
                panel.state = None;
                focus.clear();
                if let Some(root) = root {
                    commands.entity(root).despawn();
                }
            },
        )
        .id();
    commands.entity(input).insert(AutoFocus);
    keep_focus_inside(commands, root, Some(input));
    let _ = (close, save);
}

fn action_row(commands: &mut Commands, panel: Entity) -> Entity {
    commands
        .spawn((
            Node {
                justify_content: JustifyContent::FlexEnd,
                column_gap: px(theme::space_s()),
                ..default()
            },
            ChildOf(panel),
        ))
        .id()
}

/// Closes the panel opened by the server without saving anything.
fn close_panel(
    _: On<Activate>,
    mut panel: ResMut<DummyPanel>,
    mut focus: ResMut<InputFocus>,
    mut commands: Commands,
) {
    close_panel_now(&mut commands, &mut panel, &mut focus);
}

fn escape_closes_panel(
    mut event: On<FocusedInput<KeyboardInput>>,
    mut panel: ResMut<DummyPanel>,
    mut focus: ResMut<InputFocus>,
    mut commands: Commands,
) {
    let key = &event.input;
    if key.state != ButtonState::Pressed || key.repeat || key.logical_key != Key::Escape {
        return;
    }
    event.propagate(false);
    close_panel_now(&mut commands, &mut panel, &mut focus);
}

fn close_panel_now(commands: &mut Commands, panel: &mut DummyPanel, focus: &mut InputFocus) {
    if let Some(root) = panel.root.take() {
        commands.entity(root).despawn();
    }
    panel.state = None;
    focus.clear();
}

/// Shows the placeholder of the textarea while it is empty.
fn update_placeholder(
    inputs: Query<&EditableText, With<DummyTextInput>>,
    mut placeholders: Query<&mut Visibility, With<DummyPlaceholder>>,
) {
    let empty = inputs
        .iter()
        .next()
        .is_none_or(|text| text.value().to_string().is_empty());
    for mut visibility in &mut placeholders {
        *visibility = if empty {
            Visibility::Inherited
        } else {
            Visibility::Hidden
        };
    }
}
