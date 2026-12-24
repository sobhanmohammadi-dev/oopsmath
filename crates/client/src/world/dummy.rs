//! The dummy block in the world: a player-like figure in the skin and animation the server
//! sent with the decorations (`Decorations::dummies`), with a board over its head showing its
//! text in the language of the game. The board faces the camera, and both are rebuilt when the
//! dummy changes, the language changes, or its block leaves or enters the loaded chunks.

use std::borrow::Cow;
use std::collections::{BTreeMap, HashMap};
use std::sync::LazyLock;

use ab_glyph::{point, Font, FontRef, PxScale};
use bevy::asset::RenderAssetUsages;
use bevy::camera::visibility::RenderLayers;
use bevy::image::ImageSampler;
use bevy::prelude::*;
use bevy::render::render_resource::{Extent3d, TextureDimension, TextureFormat};
use bevy::text::{FontCx, LayoutCx, TextBrush};
use parley::style::{FontFamilyName, StyleProperty};
use parley::{Alignment, AlignmentOptions, Layout, PositionedLayoutItem};
use serde::Deserialize;
use shared::players::skin::PlayerSkin;
use shared::players::PLAYER_HEIGHT;
use shared::world::{BlockId, DummyAnimation, DummyData};

use crate::camera::CameraController;
use crate::i18n::{language, Language};
use crate::player::model::{
    apply_pose, skin_material, spawn_player_model, BodyPart, PlayerModelRoot, Pose,
};
use crate::player::skin::skin_texture;
use crate::player::{body_transform, CurrentPlayerMarker};
use crate::state::GameState;
use crate::world::decor::ClientDecorations;
use crate::world::{BlockChanged, ChunkLoadEvent, ClientWorldMap};

/// Where the pedestal of a dummy block ends, in the cell: the model stands on it.
const PEDESTAL_TOP: f32 = 0.25;

/// The width and height of the board texture over the head, in pixels.
const BOARD_WIDTH: u32 = 512;
const BOARD_HEIGHT: u32 = 192;
/// The size of the board in blocks, keeping the ratio of its texture.
const BOARD_SIZE: Vec2 = Vec2::new(1.6, 0.6);
/// How far over the top of the head the middle of the board is.
const BOARD_ABOVE_HEAD: f32 = 0.42;

/// The keyframes of `assets/graphics/dummy/animations.ron`, drawn by the Python generator.
#[derive(Deserialize, Clone, Debug)]
struct AnimationFile {
    animations: BTreeMap<String, AnimationClip>,
}

#[derive(Deserialize, Clone, Debug)]
struct AnimationClip {
    duration: f32,
    keys: Vec<AnimationKey>,
}

#[derive(Deserialize, Clone, Copy, Debug)]
struct AnimationKey {
    t: f32,
    head: (f32, f32, f32),
    torso: (f32, f32, f32),
    right_arm: (f32, f32, f32),
    left_arm: (f32, f32, f32),
    right_leg: (f32, f32, f32),
    left_leg: (f32, f32, f32),
    body_yaw: f32,
    body_pitch: f32,
}

impl AnimationKey {
    fn mix(&self, to: &Self, t: f32) -> Self {
        Self {
            t: self.t + (to.t - self.t) * t,
            head: lerp3(self.head, to.head, t),
            torso: lerp3(self.torso, to.torso, t),
            right_arm: lerp3(self.right_arm, to.right_arm, t),
            left_arm: lerp3(self.left_arm, to.left_arm, t),
            right_leg: lerp3(self.right_leg, to.right_leg, t),
            left_leg: lerp3(self.left_leg, to.left_leg, t),
            body_yaw: self.body_yaw + (to.body_yaw - self.body_yaw) * t,
            body_pitch: self.body_pitch + (to.body_pitch - self.body_pitch) * t,
        }
    }
}

fn lerp3(a: (f32, f32, f32), b: (f32, f32, f32), t: f32) -> (f32, f32, f32) {
    (
        a.0 + (b.0 - a.0) * t,
        a.1 + (b.1 - a.1) * t,
        a.2 + (b.2 - a.2) * t,
    )
}

impl AnimationClip {
    /// The pose at `time`, looping over `duration`, interpolated between the keys around it.
    fn pose(&self, time: f32) -> Pose {
        let pose_of = |key: &AnimationKey| Pose {
            head: Vec3::from_array([key.head.0, key.head.1, key.head.2]),
            torso: Vec3::from_array([key.torso.0, key.torso.1, key.torso.2]),
            right_arm: Vec3::from_array([key.right_arm.0, key.right_arm.1, key.right_arm.2]),
            left_arm: Vec3::from_array([key.left_arm.0, key.left_arm.1, key.left_arm.2]),
            right_leg: Vec3::from_array([key.right_leg.0, key.right_leg.1, key.right_leg.2]),
            left_leg: Vec3::from_array([key.left_leg.0, key.left_leg.1, key.left_leg.2]),
            body_yaw: key.body_yaw,
            body_pitch: key.body_pitch,
            feet: None,
            tumble: 0.0,
        };
        if self.keys.is_empty() {
            return Pose::default();
        }
        let t = if self.duration > 0.0 {
            time.rem_euclid(self.duration)
        } else {
            0.0
        };
        let mut left = &self.keys[0];
        for pair in self.keys.windows(2) {
            if t >= pair[0].t && t <= pair[1].t {
                let span = (pair[1].t - pair[0].t).max(1e-5);
                let a = ((t - pair[0].t) / span).clamp(0.0, 1.0);
                return pose_of(&pair[0].mix(&pair[1], a));
            }
            left = &pair[1];
        }
        pose_of(left)
    }
}

static ANIMATIONS: LazyLock<AnimationFile> = LazyLock::new(|| {
    ron::from_str(include_str!(
        "../../../../assets/graphics/dummy/animations.ron"
    ))
    .unwrap_or_else(|err| panic!("the dummy animations cannot be read: {err}"))
});

fn pose_for(animation: DummyAnimation, time: f32) -> Pose {
    ANIMATIONS
        .animations
        .get(animation.key())
        .map_or_else(Pose::default, |clip| clip.pose(time))
}

/// A dummy shown: its root and the board over its head, if it has a text.
#[derive(Component)]
struct DummyFigure;

#[derive(Component)]
struct DummyBoard;

#[derive(Component, Clone, Copy)]
struct DummyAnim {
    animation: DummyAnimation,
    offset: f32,
}

/// What was drawn for each dummy, to draw it again only when it changed.
#[derive(Clone, PartialEq)]
struct DrawnDummy {
    skin: PlayerSkin,
    animation: DummyAnimation,
    text: String,
    root: Entity,
    board: Option<Entity>,
}

/// The font families of the board, in order: the pixel font, its accents and math symbols,
/// and Vazirmatn for the Arabic script of Persian and Arabic.
const FAMILIES: [&str; 3] = ["Minecraft", "rustcraft accents", "Vazirmatn"];
/// Whether the fonts of the boards are in the collection of the text engine yet.
fn board_fonts_ready(font_cx: &mut FontCx) -> bool {
    FAMILIES
        .iter()
        .all(|family| font_cx.collection.family_id(family).is_some())
}

/// The picture of the board for `text`: a dark panel with a light border and the text centred.
/// The text engine shapes the text, so Persian and Arabic letters join and read right to left.
fn board_pixels(text: &str, font_cx: &mut FontCx, layout_cx: &mut LayoutCx) -> Vec<u8> {
    let (width, height) = (BOARD_WIDTH as usize, BOARD_HEIGHT as usize);
    let mut pixels = vec![0u8; width * height * 4];
    let background = [24u8, 28, 38, 235];
    let border = [210u8, 190, 140, 255];
    for y in 0..height {
        for x in 0..width {
            let edge = x < 5 || y < 5 || x >= width - 5 || y >= height - 5;
            let color = if edge { border } else { background };
            let i = (y * width + x) * 4;
            pixels[i..i + 4].copy_from_slice(&color);
        }
    }
    // Longer texts, and Persian and Arabic texts that need more room, use a smaller size.
    let chars = text.chars().count();
    let font_size = if chars > 170 {
        20.0
    } else if chars > 110 {
        24.0
    } else {
        30.0
    };
    let max_lines = if font_size < 22.0 {
        7
    } else if font_size < 28.0 {
        6
    } else {
        5
    };
    let families: Vec<FontFamilyName<'_>> = FAMILIES
        .iter()
        .map(|name| FontFamilyName::Named(Cow::Borrowed(name)))
        .collect();
    let mut builder = layout_cx
        .0
        .ranged_builder(&mut font_cx.context, text, 1.0, true);
    builder.push_default(&families[..]);
    builder.push_default(StyleProperty::FontSize(font_size));
    builder.push_default(StyleProperty::OverflowWrap(
        parley::style::OverflowWrap::Anywhere,
    ));
    let mut layout: Layout<TextBrush> = builder.build(text);
    layout.break_all_lines(Some(width as f32 - 44.0));
    layout.align(Alignment::Center, AlignmentOptions::default());
    let lines = layout.lines().take(max_lines);
    let line_metrics: Vec<_> = lines.map(|line| line.metrics().clone()).collect();
    let total: f32 = line_metrics.iter().map(|metrics| metrics.line_height).sum();
    let top = ((height as f32 - total) / 2.0).max(0.0);
    let mut y = top;
    let ink = [242u8, 238, 228];
    let scale = PxScale::from(font_size);
    let padding = 22.0;
    for (line, metrics) in layout.lines().take(max_lines).zip(&line_metrics) {
        let line_top = y;
        for item in line.items() {
            let PositionedLayoutItem::GlyphRun(glyph_run) = item else {
                continue;
            };
            let run = glyph_run.run();
            let font = run.font();
            let Ok(font_ref) = FontRef::try_from_slice_and_index(font.data.as_ref(), font.index)
            else {
                continue;
            };
            for glyph in glyph_run.positioned_glyphs() {
                let Ok(id) = u16::try_from(glyph.id) else {
                    continue;
                };
                let glyph = ab_glyph::GlyphId(id)
                    .with_scale_and_position(scale, point(glyph.x + padding, line_top + glyph.y));
                let Some(outlined) = font_ref.outline_glyph(glyph) else {
                    continue;
                };
                let bounds = outlined.px_bounds();
                outlined.draw(|gx, gy, coverage| {
                    let px = bounds.min.x as i32 + gx as i32;
                    let py = bounds.min.y as i32 + gy as i32;
                    if (0..width as i32).contains(&px) && (0..height as i32).contains(&py) {
                        let i = (py as usize * width + px as usize) * 4;
                        let a = coverage.clamp(0.0, 1.0);
                        for channel in 0..3 {
                            pixels[i + channel] = (f32::from(pixels[i + channel]) * (1.0 - a)
                                + f32::from(ink[channel]) * a)
                                as u8;
                        }
                        pixels[i + 3] = 255;
                    }
                });
            }
        }
        y += metrics.line_height;
    }
    pixels
}

#[allow(clippy::too_many_arguments)]
fn spawn_dummy(
    commands: &mut Commands,
    meshes: &mut Assets<Mesh>,
    materials: &mut Assets<StandardMaterial>,
    images: &mut Assets<Image>,
    assets: &AssetServer,
    at: IVec3,
    data: &DummyData,
    text: &str,
    font_cx: &mut FontCx,
    layout_cx: &mut LayoutCx,
) -> (Entity, Option<Entity>) {
    let skin = data.skin.clone().validated();
    let texture = skin_texture(&skin, assets, images);
    let material = materials.add(skin_material(texture));
    let centre = at.as_vec3() + Vec3::new(0.5, PEDESTAL_TOP + PLAYER_HEIGHT / 2.0, 0.5);
    let offset = ((at.x * 13 + at.z * 7 + at.y * 3) as f32).rem_euclid(5.0) * 0.37;
    let root = commands
        .spawn((
            DummyFigure,
            DummyAnim {
                animation: data.animation,
                offset,
            },
            Transform::from_translation(centre),
            Visibility::default(),
            Name::new("Dummy"),
            DespawnOnExit(GameState::Game),
        ))
        .with_children(|parent| {
            parent
                .spawn((body_transform(PLAYER_HEIGHT, 1.0), Visibility::default()))
                .with_children(|body| {
                    spawn_player_model(
                        body,
                        meshes,
                        material,
                        PLAYER_HEIGHT,
                        RenderLayers::layer(0),
                    );
                });
        })
        .id();
    let board = if text.trim().is_empty() {
        None
    } else {
        let mut image = Image::new(
            Extent3d {
                width: BOARD_WIDTH,
                height: BOARD_HEIGHT,
                depth_or_array_layers: 1,
            },
            TextureDimension::D2,
            board_pixels(text, font_cx, layout_cx),
            TextureFormat::Rgba8UnormSrgb,
            RenderAssetUsages::RENDER_WORLD,
        );
        image.sampler = ImageSampler::linear();
        let mesh = meshes.add(Rectangle::new(BOARD_SIZE.x, BOARD_SIZE.y));
        let board = commands
            .spawn((
                DummyBoard,
                Mesh3d(mesh),
                MeshMaterial3d(materials.add(StandardMaterial {
                    base_color_texture: Some(images.add(image)),
                    alpha_mode: AlphaMode::Blend,
                    unlit: true,
                    cull_mode: None,
                    ..default()
                })),
                Transform::from_translation(
                    at.as_vec3()
                        + Vec3::new(0.5, PEDESTAL_TOP + PLAYER_HEIGHT + BOARD_ABOVE_HEAD, 0.5),
                ),
                DespawnOnExit(GameState::Game),
            ))
            .id();
        Some(board)
    };
    (root, board)
}

/// Draws each dummy of the loaded chunks, again where it changed or the game language did, and
/// takes away those whose block is gone or unloaded.
#[allow(clippy::too_many_arguments)]
fn place_dummies(
    mut commands: Commands,
    decorations: Res<ClientDecorations>,
    world: Res<ClientWorldMap>,
    assets: Res<AssetServer>,
    mut meshes: ResMut<Assets<Mesh>>,
    mut materials: ResMut<Assets<StandardMaterial>>,
    mut images: ResMut<Assets<Image>>,
    figures: Query<(), With<DummyFigure>>,
    mut drawn: Local<HashMap<IVec3, DrawnDummy>>,
    mut pending: Local<HashMap<IVec3, DummyData>>,
    mut changes: MessageReader<BlockChanged>,
    mut loads: MessageReader<ChunkLoadEvent>,
    mut chunks_seen: Local<usize>,
    mut language_seen: Local<Option<Language>>,
    font_cx: Option<ResMut<FontCx>>,
    layout_cx: Option<ResMut<LayoutCx>>,
) {
    let (Some(mut font_cx), Some(mut layout_cx)) = (font_cx, layout_cx) else {
        return;
    };
    if !board_fonts_ready(&mut font_cx) {
        return;
    }
    let mut moved = false;
    for change in changes.read() {
        if world.blocks.get_block(change.position).map(|b| b.id) != Some(BlockId::Dummy) {
            pending.remove(&change.position);
        } else if !decorations
            .decorations
            .dummies
            .iter()
            .any(|(at, _)| *at == change.position)
        {
            pending.entry(change.position).or_default();
        }
        moved = true;
    }
    if !loads.is_empty() {
        loads.clear();
        moved = true;
    }
    let chunks = world.blocks.chunk_count();
    let current_language = language();
    let language_changed = *language_seen != Some(current_language);
    *language_seen = Some(current_language);
    if !decorations.is_changed() && !moved && !language_changed && *chunks_seen == chunks {
        return;
    }
    *chunks_seen = chunks;
    let language = current_language.code();
    let mut wanted: HashMap<IVec3, (DummyData, String)> = HashMap::new();
    let is_dummy = |at: IVec3| {
        world
            .blocks
            .get_block(at)
            .is_some_and(|block| block.id == BlockId::Dummy)
    };
    for (at, dummy) in &decorations.decorations.dummies {
        if is_dummy(*at) {
            wanted.insert(*at, (dummy.clone(), dummy.text(language).to_string()));
            pending.remove(at);
        }
    }
    pending.retain(|at, _| is_dummy(*at));
    for (at, dummy) in pending.iter() {
        wanted
            .entry(*at)
            .or_insert_with(|| (dummy.clone(), dummy.text(language).to_string()));
    }
    drawn.retain(|at, shown| {
        let keep = wanted.get(at).is_some_and(|(data, text)| {
            shown.skin == data.skin.clone().validated()
                && shown.animation == data.animation
                && shown.text == *text
        });
        if !keep {
            commands.entity(shown.root).despawn();
            if let Some(board) = shown.board {
                commands.entity(board).despawn();
            }
        }
        keep
    });
    if drawn.values().any(|shown| figures.get(shown.root).is_err()) {
        drawn.clear();
    }
    for (at, (data, text)) in wanted {
        if drawn.contains_key(&at) {
            continue;
        }
        let (root, board) = spawn_dummy(
            &mut commands,
            &mut meshes,
            &mut materials,
            &mut images,
            &assets,
            at,
            &data,
            &text,
            &mut font_cx,
            &mut layout_cx,
        );
        drawn.insert(
            at,
            DrawnDummy {
                skin: data.skin.clone().validated(),
                animation: data.animation,
                text,
                root,
                board,
            },
        );
    }
}

/// Poses each dummy's body from its animation clip.
fn animate_dummies(
    time: Res<Time>,
    mut dummies: Query<
        (&DummyAnim, &Children),
        (
            With<DummyFigure>,
            Without<BodyPart>,
            Without<PlayerModelRoot>,
        ),
    >,
    children: Query<&Children>,
    mut roots: Query<&mut Transform, (With<PlayerModelRoot>, Without<BodyPart>)>,
    mut parts: Query<(&BodyPart, &mut Transform), Without<PlayerModelRoot>>,
) {
    let elapsed = time.elapsed_secs();
    for (anim, figure_children) in &mut dummies {
        let pose = pose_for(anim.animation, elapsed + anim.offset);
        apply_pose(
            &pose,
            PLAYER_HEIGHT,
            figure_children,
            &children,
            &mut roots,
            &mut parts,
        );
    }
}

/// Turns each dummy around the vertical axis toward the local player, so it looks at who
/// comes near and points, waves or talks to them. The model faces -Z at no rotation.
fn turn_dummies_to_player(
    players: Query<&Transform, With<CurrentPlayerMarker>>,
    mut dummies: Query<&mut Transform, (With<DummyFigure>, Without<CurrentPlayerMarker>)>,
) {
    let Ok(player) = players.single() else {
        return;
    };
    for mut transform in &mut dummies {
        let to = player.translation - transform.translation;
        let flat = Vec2::new(to.x, to.z);
        if flat.length_squared() > 1e-4 {
            let yaw = (-flat.x).atan2(-flat.y);
            transform.rotation = Quat::from_rotation_y(yaw);
        }
    }
}

/// Turns each board to face the camera around the vertical axis.
fn face_dummy_boards(
    camera: Query<&GlobalTransform, With<CameraController>>,
    mut boards: Query<&mut Transform, With<DummyBoard>>,
) {
    let Ok(camera) = camera.single() else {
        return;
    };
    let eye = camera.translation();
    for mut transform in &mut boards {
        let to = eye - transform.translation;
        if to.xz().length_squared() > 1e-4 {
            transform.rotation = Quat::from_rotation_y(to.x.atan2(to.z));
        }
    }
}

pub fn dummy_plugin(app: &mut App) {
    app.add_systems(
        Update,
        (
            place_dummies,
            animate_dummies,
            turn_dummies_to_player,
            face_dummy_boards,
        )
            .chain()
            .run_if(in_state(GameState::Game)),
    );
}
