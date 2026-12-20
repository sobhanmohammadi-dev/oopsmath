//! The rulebook editor: right clicking with the Rulebook opens it with the rules of the world.
//! The list shows each rule with Edit and Delete; Add rule opens the form of a new rule, where
//! the Rasa source is checked with the `rasa` crate before it is kept. Every change sends the
//! whole list to the server (`ClientToServerMessage::SaveRules`), which saves it in
//! `places.ron` and in an exported world template, and starts the rules afresh.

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
use shared::world::{parse, sanitize_rules, Rule, MAX_NAME_LENGTH, MAX_RULES, MAX_SOURCE_LENGTH};

use super::UiDialog;
use crate::i18n::{language, tr};
use crate::network::SendGameMessageExtension;
use crate::state::GameState;
use crate::ui::assets::FONT_PATH;
use crate::ui::fonts::{label_font, text_font};
use crate::ui::theme;
use crate::ui::widgets::button::{button, ButtonVariant};
use crate::ui::widgets::dialog::DIALOG_Z;
use crate::ui::widgets::focus::keep_focus_inside;
use crate::ui::widgets::text_field::set_text;

/// The rules the server sent when the player used the Rulebook, until the editor opens them.
#[derive(Resource, Default)]
pub struct RulebookToOpen(pub Option<Vec<Rule>>);

/// The rule being written or edited in the form above the list.
struct Draft {
    /// The index in the list of the rule edited, or `None` for a new one.
    editing: Option<usize>,
    name: String,
    source: String,
}

struct EditorState {
    rules: Vec<Rule>,
    draft: Option<Draft>,
    language: String,
    error: Option<String>,
    notice: Option<String>,
    rebuild: bool,
}

/// The open editor and its root entity.
#[derive(Resource, Default)]
struct RulebookPanel {
    state: Option<EditorState>,
    root: Option<Entity>,
}

#[derive(Component)]
struct RuleNameInput;

#[derive(Component)]
struct RuleSourceInput;

#[derive(Component)]
struct RulebookRoot;

pub fn rulebook_plugin(app: &mut App) {
    app.init_resource::<RulebookToOpen>()
        .init_resource::<RulebookPanel>()
        .add_systems(
            Update,
            (open_rulebook, manage_rulebook)
                .chain()
                .run_if(in_state(GameState::Game)),
        )
        .add_systems(OnExit(GameState::Game), reset_rulebook);
}

fn reset_rulebook(mut panel: ResMut<RulebookPanel>, mut to_open: ResMut<RulebookToOpen>) {
    panel.state = None;
    panel.root = None;
    to_open.0 = None;
}

fn open_rulebook(mut to_open: ResMut<RulebookToOpen>, mut panel: ResMut<RulebookPanel>) {
    let Some(rules) = to_open.0.take() else {
        return;
    };
    panel.state = Some(EditorState {
        rules,
        draft: None,
        language: language().code().to_string(),
        error: None,
        notice: None,
        rebuild: true,
    });
}

fn capture_draft(
    state: &mut EditorState,
    name: Option<&EditableText>,
    source: Option<&EditableText>,
) {
    let Some(draft) = state.draft.as_mut() else {
        return;
    };
    if let Some(name) = name {
        draft.name = name.value().to_string();
    }
    if let Some(source) = source {
        draft.source = source.value().to_string();
    }
}

fn manage_rulebook(
    mut panel: ResMut<RulebookPanel>,
    mut commands: Commands,
    assets: Res<AssetServer>,
    name_inputs: Query<&EditableText, With<RuleNameInput>>,
    source_inputs: Query<&EditableText, With<RuleSourceInput>>,
    mut focus: ResMut<InputFocus>,
) {
    let Some(mut state) = panel.state.take() else {
        if let Some(root) = panel.root.take() {
            commands.entity(root).despawn();
        }
        return;
    };
    let code = language().code();
    if state.language != code {
        capture_draft(
            &mut state,
            name_inputs.single().ok(),
            source_inputs.single().ok(),
        );
        state.language = code.to_string();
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
    let root = spawn_editor(&mut commands, &state, &font);
    panel.root = Some(root);
    panel.state = Some(state);
    focus.clear();
}

fn new_rule_id(rules: &[Rule]) -> String {
    let mut number = rules.len() + 1;
    loop {
        let id = format!("rule-{number}");
        if !rules.iter().any(|rule| rule.id == id) {
            return id;
        }
        number += 1;
    }
}

fn truncate(text: &str, limit: usize) -> String {
    let single_line: String = text
        .chars()
        .map(|c| if c == '\n' || c == '\t' { ' ' } else { c })
        .collect();
    let mut cut: String = single_line.chars().take(limit).collect();
    if single_line.chars().count() > limit {
        cut.push('…');
    }
    cut
}

fn spawn_editor(commands: &mut Commands, state: &EditorState, font: &Handle<Font>) -> Entity {
    let root = commands
        .spawn((
            RulebookRoot,
            UiDialog,
            AccessibilityNode(accesskit::Node::new(Role::Dialog)),
            AccessibleLabel::new(tr("rulebook.title")),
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
        .observe(escape_closes_rulebook)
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
                row_gap: px(theme::space_s()),
                padding: UiRect::all(px(theme::space_xl())),
                border: UiRect::all(px(theme::bevel_width())),
                width: px(760),
                max_width: percent(94),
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
        Text::new(tr("rulebook.title")),
        text_font(theme::font_l()),
        TextColor(theme::text()),
        ChildOf(panel),
    ));
    commands.spawn((
        Text::new(tr("rulebook.help")),
        label_font(theme::font_s()),
        TextColor(theme::muted()),
        TextLayout::linebreak(LineBreak::WordBoundary),
        ChildOf(panel),
    ));
    if let Some(error) = &state.error {
        commands.spawn((
            Text::new(error),
            label_font(theme::font_s()),
            TextColor(Color::srgb(0.98, 0.45, 0.4)),
            TextLayout::linebreak(LineBreak::WordBoundary),
            ChildOf(panel),
        ));
    }
    if let Some(notice) = &state.notice {
        commands.spawn((
            Text::new(notice),
            label_font(theme::font_s()),
            TextColor(theme::muted()),
            ChildOf(panel),
        ));
    }
    if let Some(draft) = &state.draft {
        spawn_form(commands, panel, root, draft, font);
    } else {
        spawn_list(commands, panel, root, &state.rules, font);
    }
    root
}

fn spawn_form(
    commands: &mut Commands,
    panel: Entity,
    root: Entity,
    draft: &Draft,
    font: &Handle<Font>,
) {
    commands.spawn((
        Text::new(tr("rulebook.name")),
        label_font(theme::font_s()),
        TextColor(theme::muted()),
        ChildOf(panel),
    ));
    let name_frame = spawn_field_frame(commands, panel);
    let name_input = commands
        .spawn((
            RuleNameInput,
            EditableText {
                max_characters: Some(MAX_NAME_LENGTH),
                ..default()
            },
            TextLayout::linebreak(LineBreak::NoWrap),
            text_font(theme::font_m()),
            TextColor(theme::text()),
            Node {
                width: percent(100),
                ..default()
            },
            ChildOf(name_frame),
        ))
        .id();
    let name_seed = draft.name.clone();
    commands
        .entity(name_input)
        .entry::<EditableText>()
        .and_modify(move |mut text| set_text(&mut text, &name_seed));

    commands.spawn((
        Text::new(tr("rulebook.source")),
        label_font(theme::font_s()),
        TextColor(theme::muted()),
        ChildOf(panel),
    ));
    let source_frame = spawn_field_frame(commands, panel);
    let source_input = commands
        .spawn((
            RuleSourceInput,
            EditableText {
                max_characters: Some(MAX_SOURCE_LENGTH),
                ..default()
            },
            TextLayout::linebreak(LineBreak::WordBoundary),
            text_font(theme::font_m()),
            TextColor(theme::text()),
            Node {
                width: percent(100),
                min_height: px(150),
                ..default()
            },
            ChildOf(source_frame),
        ))
        .id();
    let source_seed = draft.source.clone();
    commands
        .entity(source_input)
        .entry::<EditableText>()
        .and_modify(move |mut text| set_text(&mut text, &source_seed));

    let actions = action_row(commands, panel);
    commands
        .spawn((
            button(tr("rulebook.cancel"), ButtonVariant::Default, font.clone()),
            ChildOf(actions),
        ))
        .observe(|_: On<Activate>, mut panel: ResMut<RulebookPanel>| {
            let Some(state) = panel.state.as_mut() else {
                return;
            };
            state.draft = None;
            state.error = None;
            state.rebuild = true;
        });
    let save = commands
        .spawn((
            button(
                tr("rulebook.save_rule"),
                ButtonVariant::Primary,
                font.clone(),
            ),
            ChildOf(actions),
        ))
        .observe(
            |_: On<Activate>,
             mut panel: ResMut<RulebookPanel>,
             mut client: ResMut<RenetClient>,
             name_inputs: Query<&EditableText, With<RuleNameInput>>,
             source_inputs: Query<&EditableText, With<RuleSourceInput>>| {
                let Some(state) = panel.state.as_mut() else {
                    return;
                };
                capture_draft(
                    state,
                    name_inputs.single().ok(),
                    source_inputs.single().ok(),
                );
                let Some(draft) = state.draft.as_ref() else {
                    return;
                };
                if let Err(error) = parse(&draft.source) {
                    state.error = Some(format!("{}: {error}", tr("rulebook.error")));
                    state.notice = None;
                    state.rebuild = true;
                    return;
                }
                let default_name = format!("{} {}", tr("rulebook.rule"), state.rules.len() + 1);
                let name = if draft.name.trim().is_empty() {
                    default_name
                } else {
                    draft.name.clone()
                };
                let rule = match draft.editing {
                    Some(index) => {
                        let mut rule = state.rules[index].clone();
                        rule.name = name;
                        rule.source = draft.source.clone();
                        rule
                    }
                    None => Rule::new(new_rule_id(&state.rules), name, draft.source.clone()),
                };
                match draft.editing {
                    Some(index) if index < state.rules.len() => state.rules[index] = rule,
                    Some(_) => {}
                    None => {
                        if state.rules.len() < MAX_RULES {
                            state.rules.push(rule);
                        }
                    }
                }
                state.rules = sanitize_rules(std::mem::take(&mut state.rules));
                state.draft = None;
                state.error = None;
                state.notice = Some(tr("rulebook.saved").to_string());
                state.rebuild = true;
                client.send_game_message(ClientToServerMessage::SaveRules {
                    rules: state.rules.clone(),
                });
            },
        )
        .id();
    commands.entity(source_input).insert(AutoFocus);
    keep_focus_inside(commands, root, Some(save));
    let _ = name_input;
}

fn spawn_field_frame(commands: &mut Commands, panel: Entity) -> Entity {
    commands
        .spawn((
            Node {
                width: percent(100),
                padding: UiRect::all(px(theme::space_s())),
                border: UiRect::all(px(theme::bevel_width())),
                ..default()
            },
            BackgroundColor(theme::slot()),
            BorderColor::all(theme::line_strong()),
            ChildOf(panel),
        ))
        .id()
}

fn spawn_list(
    commands: &mut Commands,
    panel: Entity,
    root: Entity,
    rules: &[Rule],
    font: &Handle<Font>,
) {
    if rules.is_empty() {
        commands.spawn((
            Text::new(tr("rulebook.empty")),
            label_font(theme::font_m()),
            TextColor(theme::muted()),
            TextLayout::linebreak(LineBreak::WordBoundary),
            ChildOf(panel),
        ));
    }
    for (index, rule) in rules.iter().enumerate() {
        let row = commands
            .spawn((
                Node {
                    width: percent(100),
                    flex_direction: FlexDirection::Row,
                    align_items: AlignItems::Center,
                    column_gap: px(theme::space_s()),
                    padding: UiRect::all(px(theme::space_s())),
                    border: UiRect::all(px(theme::bevel_width())),
                    ..default()
                },
                BackgroundColor(theme::slot()),
                BorderColor::all(theme::line_strong()),
                ChildOf(panel),
            ))
            .id();
        let text_column = commands
            .spawn((
                Node {
                    flex_grow: 1.0,
                    flex_direction: FlexDirection::Column,
                    row_gap: px(theme::space_xs()),
                    ..default()
                },
                ChildOf(row),
            ))
            .id();
        commands.spawn((
            Text::new(truncate(&rule.name, 60)),
            text_font(theme::font_m()),
            TextColor(theme::text()),
            ChildOf(text_column),
        ));
        commands.spawn((
            Text::new(truncate(&rule.source, 120)),
            label_font(theme::font_s()),
            TextColor(theme::muted()),
            TextLayout::linebreak(LineBreak::NoWrap),
            ChildOf(text_column),
        ));
        commands
            .spawn((
                button(tr("rulebook.edit"), ButtonVariant::Default, font.clone()),
                ChildOf(row),
            ))
            .observe(move |_: On<Activate>, mut panel: ResMut<RulebookPanel>| {
                let Some(state) = panel.state.as_mut() else {
                    return;
                };
                let Some(rule) = state.rules.get(index) else {
                    return;
                };
                state.draft = Some(Draft {
                    editing: Some(index),
                    name: rule.name.clone(),
                    source: rule.source.clone(),
                });
                state.error = None;
                state.notice = None;
                state.rebuild = true;
            });
        commands
            .spawn((
                button(tr("rulebook.delete"), ButtonVariant::Danger, font.clone()),
                ChildOf(row),
            ))
            .observe(
                move |_: On<Activate>,
                      mut panel: ResMut<RulebookPanel>,
                      mut client: ResMut<RenetClient>| {
                    let Some(state) = panel.state.as_mut() else {
                        return;
                    };
                    if index < state.rules.len() {
                        state.rules.remove(index);
                    }
                    state.draft = None;
                    state.error = None;
                    state.notice = Some(tr("rulebook.saved").to_string());
                    state.rebuild = true;
                    client.send_game_message(ClientToServerMessage::SaveRules {
                        rules: state.rules.clone(),
                    });
                },
            );
    }
    let actions = action_row(commands, panel);
    let close = commands
        .spawn((
            button(tr("rulebook.close"), ButtonVariant::Default, font.clone()),
            ChildOf(actions),
        ))
        .observe(close_rulebook)
        .id();
    let add = commands
        .spawn((
            button(tr("rulebook.add"), ButtonVariant::Primary, font.clone()),
            ChildOf(actions),
        ))
        .observe(|_: On<Activate>, mut panel: ResMut<RulebookPanel>| {
            let Some(state) = panel.state.as_mut() else {
                return;
            };
            if state.rules.len() >= MAX_RULES {
                return;
            }
            state.draft = Some(Draft {
                editing: None,
                name: String::new(),
                source: String::new(),
            });
            state.error = None;
            state.notice = None;
            state.rebuild = true;
        })
        .id();
    commands.entity(add).insert(AutoFocus);
    keep_focus_inside(commands, root, Some(close));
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

fn close_rulebook(
    _: On<Activate>,
    mut panel: ResMut<RulebookPanel>,
    mut focus: ResMut<InputFocus>,
    mut commands: Commands,
) {
    if let Some(root) = panel.root.take() {
        commands.entity(root).despawn();
    }
    panel.state = None;
    focus.clear();
}

fn escape_closes_rulebook(
    mut event: On<FocusedInput<KeyboardInput>>,
    mut panel: ResMut<RulebookPanel>,
    mut focus: ResMut<InputFocus>,
    mut commands: Commands,
) {
    let key = &event.input;
    if key.state != ButtonState::Pressed || key.repeat || key.logical_key != Key::Escape {
        return;
    }
    event.propagate(false);
    if panel
        .state
        .as_ref()
        .is_some_and(|state| state.draft.is_some())
    {
        if let Some(state) = panel.state.as_mut() {
            state.draft = None;
            state.error = None;
            state.rebuild = true;
        }
        return;
    }
    if let Some(root) = panel.root.take() {
        commands.entity(root).despawn();
    }
    panel.state = None;
    focus.clear();
}
