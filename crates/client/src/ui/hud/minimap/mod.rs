//! The minimap in the top-right corner of the game: the loaded world seen from above, north up,
//! in a ring that holds the points of the compass, around an arrow and its cone of view that
//! turn with the camera; under it the coordinates of the player, its biome and the zoom.
//! The Interface tab of the settings shows or hides it, and `=` and `-` zoom. `M` opens the
//! world map, the same surface in a tab of the Journal (`world_map`).

use bevy::asset::RenderAssetUsages;
use bevy::image::ImageSampler;
use bevy::prelude::*;
use bevy::render::render_resource::{Extent3d, TextureDimension, TextureFormat};
use bevy::window::ExitSystems;

use crate::i18n::tr;
use crate::input::data::GameAction;
use crate::input::keyboard::is_action_just_pressed;
use crate::player::CurrentPlayerMarker;
use crate::state::{GameSet, GameState, KeyMap};
use crate::ui::assets::FONT_PATH;
use crate::ui::hud::codex::biome_name;
use crate::ui::hud::corner::TopRightColumn;
use crate::ui::hud::debug::debug_font;
use crate::ui::hud::debug::in_gameplay;
use crate::ui::hud::flight::name_of;
use crate::ui::settings::{InterfaceSettings, MinimapChoice};
use crate::ui::theme;
use crate::ui::widgets::raised_bevel;
use crate::world::solar::SolarSight;
use crate::world::vault_look::solar::ball::BallBakes;
use crate::world::vault_look::VaultRise;
use crate::world::{BlockChanged, ChunkLoadEvent, ClientWorldMap, WorldBiomes};
use shared::players::Player;
use shared::vehicles::flight::Lock;
use shared::world::solar::Frame;
use shared::CHUNK_SIZE;

pub mod cartography;
pub mod colors;
pub mod compose;
pub mod face;
#[cfg(test)]
mod goldens;
pub(crate) mod markers;
pub mod memory;
pub mod readout;
pub mod surface;
pub mod system_map;
pub mod world_map;

use colors::{compute_minimap_colors, MinimapColors};
use compose::{compose, MAP_SIZE, UNLOADED};
use face::{choose_the_face, paint_globe, paint_radar, Kind, MinimapFace};
use markers::{place_minimap_dots, point_minimap_arrow, spawn_arrow, PaintedCone};
use memory::{keep_the_land, recall_the_land, remember_the_land, LandMemory};
use readout::{heat_text, sun_heat, warn_of_the_heat, write_minimap_coords};
use surface::{MinimapSurface, COLUMNS_PER_FRAME};
use system_map::{
    open_system_map, paint_system_map, run_the_days, start_system_map, tell_the_body,
};
use world_map::{draw_world_map, place_world_map, start_world_map, world_map_keys, world_map_open};

/// The blocks a pixel of the map shows a column of, from the nearest to the farthest view.
pub const ZOOMS: [i32; 3] = [1, 2, 4];

/// How many columns of chunks from the player's the minimap shows at `zoom` blocks a pixel,
/// with the player at `column` (x, z): the farthest column of chunks that holds a pixel of the
/// map, or the northern neighbour that shades the top row (`compose`). At 1 block a pixel, 5
/// columns of chunks where the farthest view reaches 17: a chunk coming or going beyond that,
/// which a flight at a large render distance does in every frame, does not draw the map again.
fn shown_columns(column: IVec2, zoom: i32) -> i32 {
    let half = MAP_SIZE as i32 / 2;
    let chunk = |block: i32| block.div_euclid(CHUNK_SIZE);
    let near = column.map(chunk);
    // the first and the last pixels along x, then from the northern neighbour of the top row
    // to the last row along z
    let first = IVec2::new(column.x - half * zoom, column.y - (half + 1) * zoom).map(chunk);
    let last = (column + IVec2::splat((half - 1) * zoom)).map(chunk);
    (near - first).max(last - near).max_element()
}

/// The frame of the minimap, hidden with it.
#[derive(Component)]
pub struct MinimapRoot;

/// What the minimap says under the map, and how it is laid out: left out while the fingers play,
/// whose buttons need the room.
#[derive(Component)]
pub struct MinimapDetail(pub Display);

/// The square the map, its arrow and its dots are drawn in.
#[derive(Component)]
pub struct MinimapView;

/// The coordinates of the player on one line, at the top of the world map.
#[derive(Component)]
pub struct MinimapCoords;

/// One coordinate of the player under the minimap: 0 for X, 1 for Y, 2 for Z, or what stands for
/// them out of the land (`readout`); and what it is called.
#[derive(Component)]
pub struct MinimapAxis(pub usize);
#[derive(Component)]
pub struct MinimapAxisName(pub usize);

/// A point of the compass, which the radar has none of.
#[derive(Component)]
struct CompassPoint;

/// The name of the biome the player stands in, under the minimap.
#[derive(Component)]
pub struct MinimapBiome;

/// The square of the colour of that biome on the maps.
#[derive(Component)]
pub struct MinimapBiomeSwatch;

/// The zoom of the minimap, as `×2`.
#[derive(Component)]
pub struct MinimapZoomLabel;

/// The ring around the map, which holds the points of the compass.
const BEZEL: f32 = 10.0;
/// The size of the small texts of the minimap, a pixel of the font a logical px.
const SMALL_FONT_SIZE: f32 = 10.0;
/// The size of the coordinates.
const COORDS_FONT_SIZE: f32 = 12.0;
/// How far the shade of the edges of the map reaches into it, and how dark it is at the edge.
const VIGNETTE_REACH: f32 = 14.0;
const VIGNETTE_ALPHA: f32 = 0.5;

/// The points of the compass around the map, by their names to translate, clockwise from the
/// north.
const COMPASS: [&str; 4] = ["map.north", "map.east", "map.south", "map.west"];

/// The image of the map, and what it was last drawn of.
#[derive(Resource)]
pub struct MinimapImage {
    pub handle: Handle<Image>,
    /// The index in `ZOOMS` of the zoom of the map.
    pub zoom: usize,
    /// The centre, the zoom and the revision of the surface near the player it shows.
    drawn: Option<(IVec2, i32, u64)>,
}

impl MinimapImage {
    /// The blocks a pixel shows a column of.
    pub fn blocks_per_pixel(&self) -> i32 {
        ZOOMS[self.zoom]
    }
}

pub fn minimap_plugin(app: &mut App) {
    cartography::cartography_plugin(app);
    app.init_resource::<MinimapFace>()
        .init_resource::<LandMemory>();
    app.add_systems(
        OnEnter(GameState::Game),
        (
            compute_minimap_colors,
            start_minimap_surface,
            start_world_map,
            start_system_map,
            recall_the_land,
        ),
    )
    .add_systems(OnExit(GameState::Game), keep_the_land)
    .add_systems(
        Last,
        keep_the_land
            .run_if(on_message::<AppExit>)
            .after(ExitSystems),
    )
    // the colours follow the visibility of the blocks
    .add_systems(
        Update,
        compute_minimap_colors.run_if(
            in_state(GameState::Game)
                .and_then(resource_exists_and_changed::<crate::world::content::ContentGeneration>),
        ),
    )
    .add_systems(
        Update,
        zoom_minimap
            .after(GameSet::UiMode)
            .run_if(in_state(GameState::Game).and_then(in_gameplay)),
    )
    // while the Journal shows it
    .add_systems(
        Update,
        (
            world_map_keys,
            draw_world_map,
            place_world_map,
            open_system_map,
            run_the_days,
            paint_system_map,
            tell_the_body,
        )
            .chain()
            .run_if(world_map_open)
            .after(GameSet::UiMode)
            .after(follow_the_world)
            .run_if(in_state(GameState::Game)),
    )
    .add_systems(
        Update,
        (
            show_minimap,
            follow_the_world,
            choose_the_face,
            remember_the_land,
            draw_minimap,
            draw_the_face,
            point_minimap_arrow,
            place_minimap_dots,
            write_minimap_coords,
            write_minimap_context,
            warn_of_the_heat,
        )
            .chain()
            .after(GameSet::Camera)
            .after(zoom_minimap)
            .run_if(in_state(GameState::Game)),
    );
}

/// The surface of the chunks the client holds as the game starts, all to scan.
fn start_minimap_surface(world_map: Res<ClientWorldMap>, mut commands: Commands) {
    commands.insert_resource(MinimapSurface::of(&world_map.blocks));
}

/// Spawns the minimap at the top of `TopRightColumn`, shown by `show_minimap`.
pub fn spawn_minimap(
    mut commands: Commands,
    column: Single<Entity, With<TopRightColumn>>,
    mut images: ResMut<Assets<Image>>,
    assets: Res<AssetServer>,
    mut cone: Local<PaintedCone>,
) {
    let mut image = Image::new_fill(
        Extent3d {
            width: MAP_SIZE,
            height: MAP_SIZE,
            depth_or_array_layers: 1,
        },
        TextureDimension::D2,
        &[UNLOADED[0], UNLOADED[1], UNLOADED[2], 255],
        TextureFormat::Rgba8UnormSrgb,
        RenderAssetUsages::default(),
    );
    image.sampler = ImageSampler::nearest();
    let handle = images.add(image);
    commands.insert_resource(MinimapImage {
        handle: handle.clone(),
        zoom: 0,
        drawn: None,
    });

    let mono = debug_font(&assets);
    let font: Handle<Font> = assets.load(FONT_PATH);
    let small = |font: &Handle<Font>, size: f32| TextFont {
        font: font.clone().into(),
        font_size: px(size).into(),
        ..default()
    };
    let root = commands
        .spawn((
            MinimapRoot,
            Name::new("Minimap"),
            Node {
                flex_direction: FlexDirection::Column,
                border: UiRect::all(px(theme::bevel_width())),
                ..default()
            },
            BackgroundColor(theme::panel()),
            raised_bevel(),
            ChildOf(*column),
        ))
        .id();

    // the ring around the map, with the points of the compass and a rivet in each corner
    let bezel = commands
        .spawn((
            Node {
                padding: UiRect::all(px(BEZEL)),
                ..default()
            },
            ChildOf(root),
        ))
        .id();
    for (point, key) in COMPASS.into_iter().enumerate() {
        let north = point == 0;
        let (middle, edge) = (Val::Percent(50.0), px(0));
        let mut node = Node {
            position_type: PositionType::Absolute,
            width: px(BEZEL),
            height: px(BEZEL),
            justify_content: JustifyContent::Center,
            align_items: AlignItems::Center,
            ..default()
        };
        match point {
            0 => (node.left, node.top) = (middle, edge),
            1 => (node.right, node.top) = (edge, middle),
            2 => (node.left, node.bottom) = (middle, edge),
            _ => (node.left, node.top) = (edge, middle),
        }
        let centred = if point % 2 == 0 {
            Val2::percent(-50., 0.)
        } else {
            Val2::percent(0., -50.)
        };
        commands.spawn((
            CompassPoint,
            node,
            UiTransform::from_translation(centred),
            BackgroundColor(if north { theme::accent() } else { Color::NONE }),
            ChildOf(bezel),
            children![(
                Text::new(crate::i18n::tr(key)),
                small(&font, SMALL_FONT_SIZE),
                TextColor(if north {
                    theme::panel()
                } else {
                    theme::muted()
                }),
            )],
        ));
    }
    for (x, y) in [(0., 0.), (1., 0.), (0., 1.), (1., 1.)] {
        let inset = |far: f32| if far == 0.0 { px(4) } else { Val::Auto };
        let from_far = |far: f32| if far == 1.0 { px(4) } else { Val::Auto };
        commands.spawn((
            Node {
                position_type: PositionType::Absolute,
                width: px(2),
                height: px(2),
                left: inset(x),
                top: inset(y),
                right: from_far(x),
                bottom: from_far(y),
                ..default()
            },
            BackgroundColor(theme::raise()),
            ChildOf(bezel),
        ));
    }

    // the map, sunk into the ring, its edges shaded
    let view = commands
        .spawn((
            MinimapView,
            ImageNode::new(handle),
            Node {
                width: px(MAP_SIZE),
                height: px(MAP_SIZE),
                overflow: Overflow::clip(),
                ..default()
            },
            Outline::new(px(1), Val::ZERO, theme::bevel_lo()),
            ChildOf(bezel),
        ))
        .id();
    commands.spawn((
        ImageNode::new(images.add(vignette_image())),
        Node {
            position_type: PositionType::Absolute,
            width: percent(100),
            height: percent(100),
            ..default()
        },
        ChildOf(view),
    ));
    spawn_arrow(&mut commands, &mut images, &mut cone, view);

    // the coordinates, one column an axis
    let coords = commands
        .spawn((
            MinimapDetail(Display::Grid),
            Node {
                display: Display::Grid,
                grid_template_columns: RepeatedGridTrack::flex(3, 1.0),
                padding: UiRect::new(px(4), px(4), px(5), px(4)),
                border: UiRect::top(px(1)),
                ..default()
            },
            BorderColor::all(theme::bevel_lo()),
            ChildOf(root),
        ))
        .id();
    for (axis, name) in ["X", "Y", "Z"].into_iter().enumerate() {
        let middle = axis == 1;
        commands.spawn((
            Node {
                flex_direction: FlexDirection::Column,
                align_items: AlignItems::Center,
                row_gap: px(1),
                border: UiRect::horizontal(px(if middle { 1 } else { 0 })),
                ..default()
            },
            BorderColor::all(theme::raise()),
            ChildOf(coords),
            children![
                (
                    MinimapAxisName(axis),
                    Text::new(name),
                    small(&font, SMALL_FONT_SIZE),
                    TextColor(theme::muted()),
                ),
                (
                    MinimapAxis(axis),
                    Text::default(),
                    TextFont {
                        font_size: px(COORDS_FONT_SIZE).into(),
                        ..mono.clone()
                    },
                    TextColor(theme::text()),
                ),
            ],
        ));
    }

    // the biome the player stands in, and the zoom
    commands.spawn((
        MinimapDetail(Display::Flex),
        Node {
            justify_content: JustifyContent::SpaceBetween,
            align_items: AlignItems::Center,
            column_gap: px(6),
            padding: UiRect::new(px(8), px(6), px(5), px(5)),
            border: UiRect::top(px(1)),
            ..default()
        },
        BorderColor::all(theme::bevel_lo()),
        ChildOf(root),
        children![
            (
                Node {
                    align_items: AlignItems::Center,
                    column_gap: px(5),
                    min_width: px(0),
                    overflow: Overflow::clip(),
                    ..default()
                },
                children![
                    (
                        MinimapBiomeSwatch,
                        Node {
                            width: px(6),
                            height: px(6),
                            flex_shrink: 0.0,
                            ..default()
                        },
                        BackgroundColor(Color::NONE),
                        Outline::new(px(1), Val::ZERO, theme::bevel_lo()),
                    ),
                    (
                        MinimapBiome,
                        Text::default(),
                        small(&font, SMALL_FONT_SIZE),
                        TextColor(theme::text()),
                        TextLayout::default().with_no_wrap(),
                    ),
                ],
            ),
            (
                Node {
                    padding: UiRect::horizontal(px(3)),
                    border: UiRect::all(px(1)),
                    flex_shrink: 0.0,
                    ..default()
                },
                BackgroundColor(theme::slot()),
                BorderColor::all(theme::bevel_hi()),
                children![(
                    MinimapZoomLabel,
                    Text::default(),
                    TextFont {
                        font_size: px(COORDS_FONT_SIZE).into(),
                        ..mono.clone()
                    },
                    TextColor(theme::accent()),
                )],
            ),
        ],
    ));
}

/// The shade over the edges of the map: dark at its rim, fading into it.
fn vignette_image() -> Image {
    let side = MAP_SIZE as usize;
    let dark = theme::bevel_lo().to_srgba().to_u8_array();
    let mut pixels = Vec::with_capacity(side * side * 4);
    for y in 0..side {
        for x in 0..side {
            let edge = [x, y, side - 1 - x, side - 1 - y]
                .into_iter()
                .min()
                .unwrap_or(0);
            let depth = (1.0 - (edge as f32 + 0.5) / VIGNETTE_REACH).max(0.0);
            let alpha = VIGNETTE_ALPHA * depth * depth;
            pixels.extend([dark[0], dark[1], dark[2], (alpha * 255.0).round() as u8]);
        }
    }
    let mut image = Image::new(
        Extent3d {
            width: MAP_SIZE,
            height: MAP_SIZE,
            depth_or_array_layers: 1,
        },
        TextureDimension::D2,
        pixels,
        TextureFormat::Rgba8UnormSrgb,
        RenderAssetUsages::default(),
    );
    image.sampler = ImageSampler::nearest();
    image
}

/// How far up the vault the player must be for the minimap to name the Voûte rather than the
/// biome far under it (`VaultRise`); from the Void up, it names the Void.
const VAULT_NAMED_FROM: f32 = 0.5;
/// The swatch of the Voûte and of the Void: the black of space.
const SPACE_SWATCH: [u8; 3] = [14, 14, 22];
/// That of the heat of the sun.
const HEAT_SWATCH: [u8; 3] = [0xFF, 0x7A, 0x1E];

/// What the minimap names the place of a player `rise` up the vault (`VaultRise`): the
/// biome of its column, the Voûte or the Void, by its lang key, with its colour.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum MinimapPlace {
    Biome,
    Vault,
    Void,
    /// Around the planet of that rank in the solar system.
    Planet(usize),
    /// Out in space, that body the one the minimap tells.
    Beside(Lock),
    /// In the heat of the sun, in percent of that which burns.
    Heat(u32),
}

impl MinimapPlace {
    pub fn at(rise: f32) -> Self {
        if rise >= 1. {
            Self::Void
        } else if rise >= VAULT_NAMED_FROM {
            Self::Vault
        } else {
            Self::Biome
        }
    }
}

/// Writes the biome the player stands in, as the debug overlay names it, or, high up the vault,
/// the Voûte, the Void or the planet near, and the zoom of the map, when they change.
#[allow(clippy::type_complexity)]
fn write_minimap_context(
    player: Query<&Transform, With<CurrentPlayerMarker>>,
    biomes: Option<Res<WorldBiomes>>,
    (rise, sight, world): (
        Option<Res<VaultRise>>,
        Option<Res<SolarSight>>,
        Option<Res<ClientWorldMap>>,
    ),
    (image, face): (Option<Res<MinimapImage>>, Option<Res<MinimapFace>>),
    mut texts: ParamSet<(
        Query<&mut Text, With<MinimapBiome>>,
        Query<&mut Text, With<MinimapZoomLabel>>,
    )>,
    mut points: Query<&mut Visibility, With<CompassPoint>>,
    mut swatches: Query<&mut BackgroundColor, With<MinimapBiomeSwatch>>,
    mut last: Local<Option<(IVec2, MinimapPlace, String)>>,
) {
    if let Some(image) = image {
        let zoom = match face.as_ref().map(|face| face.kind) {
            Some(Kind::Globe) => tr("minimap.globe").to_string(),
            Some(Kind::Radar) => tr("minimap.radar").to_string(),
            _ => format!("×{}", image.blocks_per_pixel()),
        };
        for mut text in &mut texts.p1() {
            if text.0 != zoom {
                text.0.clone_from(&zoom);
            }
        }
    }
    let turns = face.as_ref().is_some_and(|face| face.kind == Kind::Radar);
    for mut point in &mut points {
        point.set_if_neq(if turns {
            Visibility::Hidden
        } else {
            Visibility::Inherited
        });
    }
    let (Ok(player), Some(biomes)) = (player.single(), biomes) else {
        return;
    };
    let column = column_of(player.translation);
    let sight = sight.as_ref().and_then(|sight| sight.0.as_ref());
    let heat = sight.map_or(0., |sight| sun_heat(sight, player.translation));
    let body = face.as_ref().and_then(|face| face.body);
    let place = match sight.map(|sight| sight.frame) {
        _ if heat > 0. => MinimapPlace::Heat((heat * 100.).round().max(1.) as u32),
        Some(Frame::Space | Frame::Sun) if body.is_some() => {
            MinimapPlace::Beside(body.unwrap_or(Lock::Earth))
        }
        Some(Frame::Planet(rank)) => MinimapPlace::Planet(rank),
        _ => MinimapPlace::at(rise.map_or(0., |rise| rise.0)),
    };
    if last
        .as_ref()
        .is_some_and(|(at, was, _)| *at == column && *was == place)
    {
        return;
    }
    let (name, [r, g, b]) = match place {
        MinimapPlace::Biome => {
            let biome = biomes
                .0
                .biomes()
                .get(biomes.0.column_shape(column.x, column.y).biome);
            (
                biome_name(biome.key.trim_start_matches("rustcraft:")),
                biome.look.map_colour,
            )
        }
        MinimapPlace::Vault => (tr("minimap.vault").to_string(), SPACE_SWATCH),
        MinimapPlace::Void => (tr("minimap.void").to_string(), SPACE_SWATCH),
        MinimapPlace::Beside(body) => {
            let world = world.as_ref().map(|world| name_of(&world.blocks, body));
            (world.unwrap_or_default(), SPACE_SWATCH)
        }
        MinimapPlace::Heat(percent) => (heat_text(percent as f32 / 100.), HEAT_SWATCH),
        MinimapPlace::Planet(rank) => {
            let planet = sight.and_then(|sight| sight.solar.planets.get(rank));
            let key = planet.map_or(String::new(), |planet| format!("planet.{}", planet.id));
            (tr(&key).to_string(), SPACE_SWATCH)
        }
    };
    let changed = last.as_ref().is_none_or(|(_, _, last)| *last != name);
    *last = Some((column, place, name.clone()));
    if !changed {
        return;
    }
    for mut text in &mut texts.p0() {
        text.0.clone_from(&name);
    }
    for mut swatch in &mut swatches {
        swatch.0 = Color::srgb_u8(r, g, b);
    }
}

/// Shows the minimap as the settings ask, but while the waiting room of a mini-game shows: the
/// room's panel, under it at the right, is the taller (eight players and their options ran under
/// the minimap at 1280 by 720), and a waiting player goes nowhere. Hidden under the menus, by
/// `hide_hud_under_menus`, it keeps its room, so that the FPS counter under it does not move.
fn show_minimap(settings: Res<InterfaceSettings>, mut roots: Query<&mut Node, With<MinimapRoot>>) {
    let display = match settings.minimap {
        MinimapChoice::On => Display::Flex,
        _ => Display::None,
    };
    for mut node in &mut roots {
        if node.display != display {
            node.display = display;
        }
    }
}

/// Zooms the map in and out on their keys, within `ZOOMS`, then past them to the ball and the
/// radar of a world with a solar system.
fn zoom_minimap(
    keyboard_input: Res<ButtonInput<KeyCode>>,
    key_map: Res<KeyMap>,
    image: Option<ResMut<MinimapImage>>,
    mut face: ResMut<MinimapFace>,
) {
    let Some(mut image) = image else {
        return;
    };
    if is_action_just_pressed(GameAction::MinimapZoomIn, &keyboard_input, &key_map) {
        face.zoom(&mut image, false);
    }
    if is_action_just_pressed(GameAction::MinimapZoomOut, &keyboard_input, &key_map) {
        face.zoom(&mut image, true);
    }
}

/// The column of the world a position is in, as (x, z).
pub fn column_of(position: Vec3) -> IVec2 {
    position.xz().floor().as_ivec2()
}

/// Keeps the surface up to date with the chunks and the blocks of the frame, scanning the
/// columns nearest to the player first.
fn follow_the_world(
    mut chunk_loads: MessageReader<ChunkLoadEvent>,
    mut block_changes: MessageReader<BlockChanged>,
    world_map: Res<ClientWorldMap>,
    surface: Option<ResMut<MinimapSurface>>,
    player: Query<&Transform, With<CurrentPlayerMarker>>,
    image: Option<Res<MinimapImage>>,
    mut trace: Option<ResMut<crate::perf_report::minimap::MinimapWork>>,
) {
    use web_time::Instant;

    let Some(mut surface) = surface else {
        return;
    };
    let trace = trace.as_deref_mut().filter(|_| shared::perf::enabled());
    let measuring = trace.is_some();
    let mut work = crate::perf_report::minimap::MinimapWork::default();
    let started = || measuring.then(Instant::now);
    let elapsed = |at: Option<Instant>| at.map_or(0., |at| at.elapsed().as_secs_f32() * 1e3);

    // What changes beyond the columns the minimap shows at its zoom does not draw it again: a
    // zoom drawing it anyway, from the surface as it is
    let column = player
        .single()
        .map(|transform| column_of(transform.translation))
        .unwrap_or_default();
    let near = column.div_euclid(IVec2::splat(CHUNK_SIZE));
    if let Ok(player) = player.single() {
        surface.stand_at(player.translation);
    }
    let zoom = image.map_or(ZOOMS[ZOOMS.len() - 1], |image| image.blocks_per_pixel());
    let reach = shown_columns(column, zoom);
    let start = started();
    for change in chunk_loads.read() {
        match *change {
            ChunkLoadEvent::Loaded(chunk) => {
                work.loads += u32::from(measuring);
                surface.chunk_loaded(chunk);
            }
            ChunkLoadEvent::Unloaded { chunk, .. } => {
                work.unloads += u32::from(measuring);
                surface.chunk_unloaded(chunk, near, reach);
            }
        }
    }
    work.chunk_events_ms = elapsed(start);

    let start = started();
    for change in block_changes.read() {
        let rescanned = surface.block_changed(&world_map.blocks, change.position, near, reach);
        work.block_changes += u32::from(measuring);
        work.cells_rescanned += u32::from(measuring && rescanned);
    }
    work.block_changes_ms = elapsed(start);

    if surface.has_dirty() {
        if measuring {
            work.dirty_before = surface.dirty_count() as u32;
            let start = Instant::now();
            let columns = surface.select_dirty(near, COLUMNS_PER_FRAME);
            work.select_columns_ms = elapsed(Some(start));
            work.columns_scanned = columns.len() as u32;
            let start = Instant::now();
            surface.scan_columns(&world_map.blocks, near, reach, columns);
            work.scan_columns_ms = elapsed(Some(start));
            work.dirty_after = surface.dirty_count() as u32;
        } else {
            surface.scan_dirty(&world_map.blocks, near, reach, COLUMNS_PER_FRAME);
        }
    }
    if let Some(trace) = trace {
        work.frames = 1;
        *trace = work;
    }
}

/// How often the ball and the radar are drawn, in seconds.
const FACE_EVERY: f32 = 0.08;

/// Draws the ball of the body the player is on, or the radar of the open space.
#[allow(clippy::too_many_arguments)]
fn draw_the_face(
    (settings, time): (Res<InterfaceSettings>, Res<Time>),
    image: Option<ResMut<MinimapImage>>,
    (face, sight, bakes): (
        Res<MinimapFace>,
        Option<Res<SolarSight>>,
        Option<Res<BallBakes>>,
    ),
    player: Query<&Player, With<CurrentPlayerMarker>>,
    world: Res<ClientWorldMap>,
    mut images: ResMut<Assets<Image>>,
    mut since: Local<f32>,
) {
    shared::perf_scope!("client.minimap.face");
    *since += time.delta_secs();
    let sight = sight.as_ref().and_then(|sight| sight.0.as_ref());
    let (Some(mut image), Some(sight), Some(bakes)) = (image, sight, bakes) else {
        return;
    };
    let off = settings.minimap == MinimapChoice::Off || face.kind == Kind::Plan;
    if off || *since < FACE_EVERY {
        return;
    }
    *since = 0.;
    // the plan is drawn anew once back
    image.drawn = None;
    let Some(mut target) = images.get_mut(&image.handle) else {
        return;
    };
    let Some(pixels) = target.data.as_mut() else {
        return;
    };
    match face.kind {
        Kind::Globe => paint_globe(&face, sight, &bakes, pixels),
        _ => {
            let going = player.single().ok().and_then(|player| {
                let ship = player.deck?.vehicle;
                let velocity = world.blocks.vehicles().get(ship)?.velocity;
                velocity.try_normalize()
            });
            paint_radar(&face, sight, &bakes, going, pixels);
        }
    }
}

/// Draws the map again when the player moved to another column, zoomed, or the surface changed,
/// while it is shown.
fn draw_minimap(
    settings: Res<InterfaceSettings>,
    image: Option<ResMut<MinimapImage>>,
    surface: Option<Res<MinimapSurface>>,
    colors: Option<Res<MinimapColors>>,
    player: Query<&Transform, With<CurrentPlayerMarker>>,
    face: Option<Res<MinimapFace>>,
    mut images: ResMut<Assets<Image>>,
) {
    shared::perf_scope!("client.minimap.draw");
    let (Some(mut image), Some(surface), Some(colors), Ok(player)) =
        (image, surface, colors, player.single())
    else {
        return;
    };
    let plan = face.is_none_or(|face| face.kind == Kind::Plan);
    if settings.minimap == MinimapChoice::Off || !plan {
        return;
    }
    let state = (
        column_of(player.translation),
        image.blocks_per_pixel(),
        surface.near_revision,
    );
    if image.drawn == Some(state) {
        return;
    }
    let Some(mut target) = images.get_mut(&image.handle) else {
        return;
    };
    let Some(pixels) = target.data.as_mut() else {
        return;
    };
    compose(&surface, &colors, state.0, state.1, pixels);
    image.drawn = Some(state);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_columns_of_chunks_shown_are_those_of_the_pixels_and_their_northern_neighbours() {
        let half = MAP_SIZE as i32 / 2;
        for zoom in ZOOMS {
            for column in [
                IVec2::ZERO,
                IVec2::new(15, 15),
                IVec2::new(-1, 7),
                IVec2::new(-33, -48),
            ] {
                let near = column.div_euclid(IVec2::splat(CHUNK_SIZE));
                let mut farthest = 0;
                for x in 0..MAP_SIZE as i32 {
                    for y in 0..MAP_SIZE as i32 {
                        let at = column + (IVec2::new(x, y) - half) * zoom;
                        for block in [at, at - IVec2::Y * zoom] {
                            let chunk = block.div_euclid(IVec2::splat(CHUNK_SIZE));
                            farthest = farthest.max((chunk - near).abs().max_element());
                        }
                    }
                }
                assert_eq!(shown_columns(column, zoom), farthest, "{zoom} {column}");
            }
        }
        // the nearest view no longer moves with the chunks of a large render distance
        assert_eq!(shown_columns(IVec2::ZERO, 1), 5);
    }

    /// The name the minimap writes for a player at `at`, `rise` up the vault.
    fn place_named(at: Vec3, rise: f32) -> String {
        use bevy::ecs::system::RunSystemOnce;
        let mut app = App::new();
        app.insert_resource(WorldBiomes(std::sync::Arc::new(
            shared::world::TerrainNoises::new(7),
        )))
        .insert_resource(VaultRise(rise));
        app.world_mut()
            .spawn((CurrentPlayerMarker {}, Transform::from_translation(at)));
        let text = app.world_mut().spawn((MinimapBiome, Text::default())).id();
        app.world_mut()
            .run_system_once(write_minimap_context)
            .unwrap();
        app.world().get::<Text>(text).unwrap().0.clone()
    }

    #[test]
    fn the_minimap_names_no_ground_biome_in_the_void() {
        let at = Vec3::new(40., 3000., -12.);
        let biomes = shared::world::TerrainNoises::new(7);
        let column = column_of(at);
        let biome = biomes
            .biomes()
            .get(biomes.column_shape(column.x, column.y).biome);
        let ground = biome_name(biome.key.trim_start_matches("rustcraft:"));
        // under the vault, the biome of the column
        assert_eq!(place_named(at, 0.), ground);
        // up the vault and in the Void, no biome of the ground under it
        for rise in [VAULT_NAMED_FROM, 1.] {
            let named = place_named(at, rise);
            assert_ne!(named, ground, "{rise}");
            assert!(!named.is_empty(), "{rise}");
        }
        assert_eq!(place_named(at, 1.), tr("minimap.void"));
    }
}
