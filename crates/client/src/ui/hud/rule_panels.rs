//! The panels a Rasa rule opens (`RulePanelKind`): a small hint at the top left for a few
//! seconds, or a large modal panel with a scrollable text and a button, with a text input the
//! player fills, or with a chooser of the blocks of the game. The answers go to the server with
//! `ClientToServerMessage::RespondRulePanel`, which compares them with what the rule expects.

use accesskit::Role;
use bevy::{
    a11y::AccessibilityNode,
    input_focus::{tab_navigation::TabGroup, AutoFocus, InputFocus},
    prelude::*,
    text::{EditableText, LineBreak},
    ui_widgets::Activate,
};
use bevy_renet::RenetClient;
use shared::content::content;
use shared::messages::ClientToServerMessage;
use shared::world::{localized, PanelTexts, RulePanelKind, RulePanelResponse, RulePanelSpec};

use super::UiDialog;
use crate::i18n::{language, tr};
use crate::network::SendGameMessageExtension;
use crate::state::GameState;
use crate::ui::assets::FONT_PATH;
use crate::ui::block_text::{icon_sprite, pieces, Piece};
use crate::ui::fonts::{label_font, text_font};
use crate::ui::theme;
use crate::ui::widgets::button::{button, ButtonVariant};
use crate::ui::widgets::dialog::DIALOG_Z;
use crate::ui::widgets::focus::keep_focus_inside;
use crate::ui::widgets::list::spawn_scroll_page;
use crate::ui::widgets::text_field::set_text;
use crate::world::MaterialResource;

/// The panels on screen: the small hints and the one large panel waiting for an answer.
#[derive(Resource, Default)]
pub struct RulePanels {
    small: Vec<SmallPanel>,
    modal: Option<ModalPanel>,
    small_dirty: bool,
    modal_dirty: bool,
}

struct SmallPanel {
    spec: RulePanelSpec,
    remaining: f32,
}

struct ModalPanel {
    spec: RulePanelSpec,
    /// What the player typed in the filter of a block chooser, kept when the list is built again.
    filter: String,
}

#[derive(Component)]
struct RulePanelInput;

#[derive(Component)]
struct RulePanelFilter;

impl RulePanels {
    /// Puts a panel from the server on screen. A small panel stays for its seconds; a large one
    /// replaces the large panel open before it.
    pub fn show(&mut self, spec: RulePanelSpec) {
        self.close(spec.id);
        let kind = spec.kind.clone();
        match kind {
            RulePanelKind::Small { seconds, .. } => {
                self.small.push(SmallPanel {
                    spec,
                    remaining: seconds.max(0.1),
                });
                self.small_dirty = true;
            }
            _ => {
                self.modal = Some(ModalPanel {
                    spec,
                    filter: String::new(),
                });
                self.modal_dirty = true;
            }
        }
    }

    /// Closes the panel `id`, answered or taken away by the server.
    pub fn close(&mut self, id: u64) {
        let before = self.small.len();
        self.small.retain(|panel| panel.spec.id != id);
        if before != self.small.len() {
            self.small_dirty = true;
        }
        if self.modal.as_ref().is_some_and(|modal| modal.spec.id == id) {
            self.modal = None;
            self.modal_dirty = true;
        }
    }

    pub fn clear(&mut self) {
        if !self.small.is_empty() {
            self.small.clear();
            self.small_dirty = true;
        }
        if self.modal.take().is_some() {
            self.modal_dirty = true;
        }
    }
}

pub fn rule_panels_plugin(app: &mut App) {
    app.init_resource::<RulePanels>()
        .add_systems(
            Update,
            (tick_rule_panels, render_rule_panels)
                .chain()
                .run_if(in_state(GameState::Game)),
        )
        .add_systems(OnExit(GameState::Game), |mut panels: ResMut<RulePanels>| {
            panels.clear();
            panels.small_dirty = true;
            panels.modal_dirty = true;
        });
}

fn tick_rule_panels(time: Res<Time>, mut panels: ResMut<RulePanels>) {
    if panels.small.is_empty() {
        return;
    }
    let delta = time.delta_secs();
    let before = panels.small.len();
    for panel in &mut panels.small {
        panel.remaining -= delta;
    }
    panels.small.retain(|panel| panel.remaining > 0.0);
    if before != panels.small.len() {
        panels.small_dirty = true;
    }
}

#[allow(clippy::too_many_arguments)]
fn render_rule_panels(
    mut commands: Commands,
    assets: Res<AssetServer>,
    materials: Res<MaterialResource>,
    mut panels: ResMut<RulePanels>,
    mut focus: ResMut<InputFocus>,
    filter_inputs: Query<&EditableText, With<RulePanelFilter>>,
    mut small_root: Local<Option<Entity>>,
    mut modal_root: Local<Option<Entity>>,
    mut last_small: Local<Vec<u64>>,
    mut last_modal: Local<Option<u64>>,
    mut last_language: Local<String>,
) {
    let code = language().code().to_string();
    let language_changed = *last_language != code;
    if language_changed {
        panels.small_dirty = true;
        panels.modal_dirty = true;
        *last_language = code.clone();
    }
    let small_ids: Vec<u64> = panels.small.iter().map(|panel| panel.spec.id).collect();
    if panels.small_dirty || *last_small != small_ids {
        if let Some(root) = small_root.take() {
            commands.entity(root).despawn();
        }
        if !panels.small.is_empty() {
            let root = commands
                .spawn((
                    Node {
                        position_type: PositionType::Absolute,
                        left: px(16),
                        top: px(16),
                        flex_direction: FlexDirection::Column,
                        row_gap: px(8),
                        width: px(340),
                        ..default()
                    },
                    DespawnOnExit(GameState::Game),
                ))
                .id();
            for panel in &panels.small {
                let RulePanelKind::Small { texts, .. } = &panel.spec.kind else {
                    continue;
                };
                let content = localized(texts, &code);
                if content.is_empty() {
                    continue;
                }
                let card = commands
                    .spawn((
                        Node {
                            padding: UiRect::all(px(theme::space_s())),
                            border: UiRect::all(px(theme::bevel_width())),
                            max_width: percent(100),
                            ..default()
                        },
                        BackgroundColor(theme::bevel_lo().with_alpha(0.8)),
                        BorderColor::all(theme::line_strong()),
                        ChildOf(root),
                    ))
                    .id();
                spawn_rich_text(
                    &mut commands,
                    card,
                    content,
                    text_font(theme::font_m()),
                    theme::text(),
                    theme::font_m(),
                    &materials,
                );
            }
            *small_root = Some(root);
        }
        *last_small = small_ids;
        panels.small_dirty = false;
    }

    let modal_id = panels.modal.as_ref().map(|modal| modal.spec.id);
    if modal_id.is_none() {
        if let Some(root) = modal_root.take() {
            commands.entity(root).despawn();
        }
        *last_modal = None;
        panels.modal_dirty = false;
    } else if panels.modal_dirty || *last_modal != modal_id {
        if let Ok(input) = filter_inputs.single() {
            let typed = input.value().to_string();
            if let Some(modal) = panels.modal.as_mut() {
                modal.filter = typed;
            }
        }
        if let Some(root) = modal_root.take() {
            commands.entity(root).despawn();
        }
        if let Some(modal) = panels.modal.as_ref() {
            let root = spawn_modal(&mut commands, modal, &assets, &materials);
            *modal_root = Some(root);
        }
        *last_modal = modal_id;
        panels.modal_dirty = false;
        focus.clear();
    }
}

fn localized_or(texts: &PanelTexts, code: &str, fallback: &str) -> String {
    let text = localized(texts, code);
    if text.is_empty() {
        fallback.to_string()
    } else {
        text.to_string()
    }
}

/// Spawns `content` under `parent` as a wrapping row of words, with the icon of a block in
/// the place of each block name (`spawn_rich_text`). `font` gives the font of the words, their
/// `size` the size of the words and of the icons, and `color` their colour.
fn spawn_rich_text(
    commands: &mut Commands,
    parent: Entity,
    content: &str,
    mut font: TextFont,
    color: Color,
    size: f32,
    materials: &MaterialResource,
) {
    if content.trim().is_empty() {
        return;
    }
    font.font_size = px(size).into();
    let rtl = language().is_rtl();
    let container = commands
        .spawn((
            Node {
                width: percent(100),
                flex_direction: if rtl {
                    FlexDirection::RowReverse
                } else {
                    FlexDirection::Row
                },
                flex_wrap: FlexWrap::Wrap,
                align_items: AlignItems::Center,
                column_gap: px(size * 0.28),
                row_gap: px(size * 0.2),
                ..default()
            },
            ChildOf(parent),
        ))
        .id();
    let atlas = materials.items.as_ref();
    for part in pieces(content) {
        match part {
            Piece::Text(text) => spawn_words(commands, container, &text, &font, color),
            Piece::Block { block, name } => {
                let icon = atlas.and_then(|atlas| {
                    let sprite = icon_sprite(atlas, block)?;
                    Some((atlas.texture.clone(), sprite))
                });
                if let Some((texture, sprite)) = icon {
                    commands.spawn((
                        ImageNode::from_atlas_image(texture, sprite),
                        Node {
                            width: px(size * 1.15),
                            height: px(size * 1.15),
                            ..default()
                        },
                        ChildOf(container),
                    ));
                } else {
                    spawn_words(commands, container, &name, &font, color);
                }
            }
        }
    }
}

/// Spawns the words of `text` under `parent`, one node each, so that the row of their parent
/// wraps them between words.
fn spawn_words(commands: &mut Commands, parent: Entity, text: &str, font: &TextFont, color: Color) {
    for word in text.split_whitespace() {
        commands.spawn((
            Text::new(word.to_string()),
            font.clone(),
            TextColor(color),
            ChildOf(parent),
        ));
    }
}

fn spawn_heading(
    commands: &mut Commands,
    parent: Entity,
    text: String,
    font: &Handle<Font>,
    large: bool,
    materials: &MaterialResource,
) {
    if text.trim().is_empty() {
        return;
    }
    if large {
        spawn_rich_text(
            commands,
            parent,
            &text,
            text_font(theme::font_l()),
            theme::text(),
            theme::font_l(),
            materials,
        );
    } else {
        spawn_rich_text(
            commands,
            parent,
            &text,
            label_font(theme::font_s()),
            theme::muted(),
            theme::font_s(),
            materials,
        );
    }
    let _ = font;
}

/// A scrolling well of `height` pixels holding `content`, as children of `parent`.
fn spawn_scrolling_body(
    commands: &mut Commands,
    parent: Entity,
    content: &str,
    height: f32,
    font: &Handle<Font>,
    materials: &MaterialResource,
) {
    if content.trim().is_empty() {
        return;
    }
    let holder = commands
        .spawn((
            Node {
                width: percent(100),
                height: px(height),
                flex_direction: FlexDirection::Column,
                ..default()
            },
            ChildOf(parent),
        ))
        .id();
    let (frame, page) = spawn_scroll_page(commands, theme::space_xs());
    commands.entity(frame).insert(ChildOf(holder));
    spawn_rich_text(
        commands,
        page,
        content,
        text_font(theme::font_m()),
        theme::text(),
        theme::font_m(),
        materials,
    );
    let _ = font;
}

fn spawn_modal(
    commands: &mut Commands,
    modal: &ModalPanel,
    assets: &AssetServer,
    materials: &MaterialResource,
) -> Entity {
    let id = modal.spec.id;
    let code = language().code().to_string();
    let font: Handle<Font> = assets.load(FONT_PATH);
    let root = commands
        .spawn((
            UiDialog,
            AccessibilityNode(accesskit::Node::new(Role::Dialog)),
            AccessibleLabel::new(tr("rulepanel.title")),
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
                width: px(720),
                max_width: percent(94),
                max_height: percent(90),
                overflow: Overflow::scroll_y(),
                ..default()
            },
            BackgroundColor(theme::panel()),
            theme::panel_border(),
            ChildOf(root),
        ))
        .id();

    match &modal.spec.kind {
        RulePanelKind::Small { .. } => {}
        RulePanelKind::Big {
            title,
            body,
            button: button_texts,
        } => {
            spawn_heading(
                commands,
                panel,
                localized_or(title, &code, ""),
                &font,
                true,
                materials,
            );
            let body = localized(body, &code).to_string();
            spawn_scrolling_body(commands, panel, &body, 340.0, &font, materials);
            let label = localized_or(button_texts, &code, tr("rulepanel.continue"));
            let row = action_row(commands, panel);
            let action = commands
                .spawn((
                    button(&label, ButtonVariant::Primary, font.clone()),
                    ChildOf(row),
                ))
                .observe(
                    move |_: On<Activate>,
                          mut panels: ResMut<RulePanels>,
                          mut client: ResMut<RenetClient>| {
                        client.send_game_message(ClientToServerMessage::RespondRulePanel {
                            panel: id,
                            response: RulePanelResponse::Continue,
                        });
                        panels.close(id);
                    },
                )
                .id();
            commands.entity(action).insert(AutoFocus);
            keep_focus_inside(commands, root, Some(action));
        }
        RulePanelKind::AskText {
            title,
            body,
            submit,
        } => {
            spawn_heading(
                commands,
                panel,
                localized_or(title, &code, tr("rulepanel.ask")),
                &font,
                true,
                materials,
            );
            let body = localized(body, &code).to_string();
            spawn_scrolling_body(commands, panel, &body, 220.0, &font, materials);
            let holder = commands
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
                .id();
            let input = commands
                .spawn((
                    RulePanelInput,
                    EditableText {
                        max_characters: Some(256),
                        ..default()
                    },
                    TextLayout::linebreak(LineBreak::NoWrap),
                    text_font(theme::font_m()),
                    TextColor(theme::text()),
                    Node {
                        width: percent(100),
                        ..default()
                    },
                    ChildOf(holder),
                ))
                .id();
            let label = localized_or(submit, &code, tr("rulepanel.submit"));
            let row = action_row(commands, panel);
            let button_entity = commands
                .spawn((
                    button(&label, ButtonVariant::Primary, font.clone()),
                    ChildOf(row),
                ))
                .observe(
                    move |_: On<Activate>,
                          mut panels: ResMut<RulePanels>,
                          mut client: ResMut<RenetClient>,
                          inputs: Query<&EditableText, With<RulePanelInput>>| {
                        let answer = inputs
                            .single()
                            .map(|input| input.value().to_string())
                            .unwrap_or_default();
                        client.send_game_message(ClientToServerMessage::RespondRulePanel {
                            panel: id,
                            response: RulePanelResponse::Text(answer),
                        });
                        panels.close(id);
                    },
                )
                .id();
            commands.entity(input).insert(AutoFocus);
            keep_focus_inside(commands, root, Some(button_entity));
        }
        RulePanelKind::ChooseBlock {
            title,
            body,
            blocks,
        } => {
            spawn_heading(
                commands,
                panel,
                localized_or(title, &code, tr("rulepanel.choose_block")),
                &font,
                true,
                materials,
            );
            let body = localized(body, &code).to_string();
            spawn_scrolling_body(commands, panel, &body, 120.0, &font, materials);
            let search_row = commands
                .spawn((
                    Node {
                        width: percent(100),
                        flex_direction: FlexDirection::Row,
                        align_items: AlignItems::Center,
                        column_gap: px(theme::space_s()),
                        ..default()
                    },
                    ChildOf(panel),
                ))
                .id();
            let filter_holder = commands
                .spawn((
                    Node {
                        flex_grow: 1.0,
                        padding: UiRect::all(px(theme::space_s())),
                        border: UiRect::all(px(theme::bevel_width())),
                        ..default()
                    },
                    BackgroundColor(theme::slot()),
                    BorderColor::all(theme::line_strong()),
                    ChildOf(search_row),
                ))
                .id();
            let filter_input = commands
                .spawn((
                    RulePanelFilter,
                    EditableText {
                        max_characters: Some(64),
                        ..default()
                    },
                    TextLayout::linebreak(LineBreak::NoWrap),
                    text_font(theme::font_m()),
                    TextColor(theme::text()),
                    Node {
                        width: percent(100),
                        ..default()
                    },
                    ChildOf(filter_holder),
                ))
                .id();
            let seed = modal.filter.clone();
            commands
                .entity(filter_input)
                .entry::<EditableText>()
                .and_modify(move |mut text| set_text(&mut text, &seed));
            let search = commands
                .spawn((
                    button(tr("rulepanel.search"), ButtonVariant::Default, font.clone()),
                    ChildOf(search_row),
                ))
                .observe(
                    move |_: On<Activate>,
                          mut panels: ResMut<RulePanels>,
                          inputs: Query<&EditableText, With<RulePanelFilter>>| {
                        let typed = inputs
                            .single()
                            .map(|input| input.value().to_string())
                            .unwrap_or_default();
                        if let Some(modal) = panels.modal.as_mut() {
                            if modal.spec.id == id {
                                modal.filter = typed;
                                panels.modal_dirty = true;
                            }
                        }
                    },
                )
                .id();
            // the blocks to choose from: those the rule allows, or all the blocks of the game
            let mut names: Vec<String> = if blocks.is_empty() {
                content()
                    .block_names
                    .iter()
                    .filter(|name| name.as_str() != "air")
                    .cloned()
                    .collect()
            } else {
                blocks
                    .iter()
                    .filter(|name| content().block_named(name).is_some())
                    .cloned()
                    .collect()
            };
            names.sort();
            names.dedup();
            let needle = modal.filter.trim().to_lowercase();
            if !needle.is_empty() {
                names.retain(|name| name.contains(&needle));
            }
            let holder = commands
                .spawn((
                    Node {
                        width: percent(100),
                        height: px(360),
                        flex_direction: FlexDirection::Column,
                        ..default()
                    },
                    ChildOf(panel),
                ))
                .id();
            if names.is_empty() {
                commands.spawn((
                    Text::new(tr("rulepanel.no_blocks")),
                    label_font(theme::font_m()),
                    TextColor(theme::muted()),
                    ChildOf(holder),
                ));
            } else {
                let (frame, page) = spawn_scroll_page(commands, theme::space_xs());
                commands.entity(frame).insert(ChildOf(holder));
                for name in names {
                    let label = name.clone();
                    commands
                        .spawn((
                            button(&label, ButtonVariant::Default, font.clone()),
                            ChildOf(page),
                        ))
                        .observe(
                            move |_: On<Activate>,
                                  mut panels: ResMut<RulePanels>,
                                  mut client: ResMut<RenetClient>| {
                                client.send_game_message(ClientToServerMessage::RespondRulePanel {
                                    panel: id,
                                    response: RulePanelResponse::Block(name.clone()),
                                });
                                panels.close(id);
                            },
                        );
                }
            }
            commands.entity(filter_input).insert(AutoFocus);
            keep_focus_inside(commands, root, Some(search));
        }
    }
    root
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
