//! The view of the networks aboard a ship (`docs/rfcs/ship-modules.md`): a key turns the vehicle
//! the player is aboard, or the nearest, into light one sees through. The power shows running
//! along its hull from what makes it to what takes it, each module in the colour of what it does,
//! and a card tells what is made, asked and stored, and how long it lasts. The server is asked
//! for the networks twice a second while the view is on (`PowerMsg::ProbeShip`).

use std::collections::VecDeque;

use bevy::asset::{embedded_path, RenderAssetUsages};
use bevy::light::NotShadowCaster;
use bevy::mesh::{Indices, MeshVertexBufferLayoutRef, PrimitiveTopology};
use bevy::pbr::{MaterialPipeline, MaterialPipelineKey};
use bevy::platform::collections::{HashMap, HashSet};
use bevy::prelude::*;
use bevy::render::render_resource::{
    AsBindGroup, RenderPipelineDescriptor, ShaderType, SpecializedMeshPipelineError,
};
use bevy::shader::ShaderRef;
use bevy_renet::RenetClient;
use shared::features::FeatureCodec;
use shared::messages::ClientToServerMessage;
use shared::players::Player;
use shared::vehicles::modules::{self, Module};
use shared::vehicles::{Vehicle, VehicleId};
use shared::world::power::{DeviceReading, NetReading, PowerMsg, PowerStatus, Role, ShipReading};
use shared::world::ItemId;

use super::mesh::VehicleMeshes;
use super::modules::{module_cells, Painted, ShipModule};
use crate::i18n::{item_name, tr, trf};
use crate::input::data::GameAction;
use crate::input::keyboard::is_action_just_pressed;
use crate::network::SendGameMessageExtension;
use crate::player::CurrentPlayerMarker;
use crate::shader_assets::{embed_shader, embedded_shader};
use crate::state::{GameSet, GameState, KeyMap};
use crate::ui::hud::corner::TopLeftColumn;
use crate::ui::hud::debug::setup::{card, debug_line, row, Fonts};
use crate::ui::hud::inventory::bound_key;
use crate::ui::hud::{SpawnHud, UIMode};
use crate::ui::theme;
use crate::world::power::meter::{energy_of, power, share, status_colour};
use crate::world::{ClientWorldMap, GraphicsSettings, ShaderQuality};

/// How often the networks are asked for, in seconds.
const ASK_PERIOD: f64 = 0.5;
/// How far a vehicle the player is not aboard may be, in blocks.
const SEEN_WITHIN: f32 = 24.0;
/// Half the width of a line of power: without any, and what all of it adds.
const LINE: f32 = 0.07;
const LINE_MORE: f32 = 0.13;
/// The power a line is at its thickest for, in mJ a tick: 20 kW.
const FULL_FLOW: f32 = 20_000.0 * 50.0;
/// The most groups of devices the card lists.
const MOST_ROWS: usize = 8;

/// The colours of what a device does: it makes power, stores it, takes it, lacks it, rests.
const MAKES: Vec3 = Vec3::new(0.25, 1.0, 0.4);
const STORES: Vec3 = Vec3::new(0.2, 0.75, 1.0);
const TAKES: Vec3 = Vec3::new(1.0, 0.62, 0.15);
const LACKS: Vec3 = Vec3::new(1.0, 0.1, 0.08);
const RESTS: Vec3 = Vec3::new(0.16, 0.4, 0.75);

/// The view: whether it is on, on which vehicle, and what the server last told of it.
#[derive(Resource, Default, Debug)]
pub struct PowerView {
    pub on: bool,
    pub vehicle: Option<VehicleId>,
    pub reading: Option<ShipReading>,
    asked_at: f64,
}

impl PowerView {
    /// Takes in what the server tells, of the vehicle looked at.
    pub fn record(&mut self, reading: ShipReading) {
        if self.on && self.vehicle == Some(reading.vehicle) {
            self.reading = Some(reading);
        }
    }

    /// What the device at `cell` does, as last told.
    fn device(&self, cell: IVec3) -> Option<&DeviceReading> {
        let devices = &self.reading.as_ref()?.devices;
        devices
            .iter()
            .find(|(at, ..)| *at == cell)
            .map(|(_, _, device)| device)
    }
}

/// What the hull and the lines of the view are drawn with (`holo.wgsl`).
#[derive(Asset, TypePath, AsBindGroup, Clone, Debug)]
pub struct HoloMaterial {
    #[uniform(0)]
    params: HoloParams,
}

#[derive(ShaderType, Clone, Copy, Debug, Default, PartialEq)]
struct HoloParams {
    tint: Vec4,
    look: Vec4,
}

impl Material for HoloMaterial {
    fn vertex_shader() -> ShaderRef {
        embedded_shader(embedded_path!("holo.wgsl"))
    }

    fn fragment_shader() -> ShaderRef {
        embedded_shader(embedded_path!("holo.wgsl"))
    }

    fn alpha_mode(&self) -> AlphaMode {
        AlphaMode::Premultiplied
    }

    fn enable_prepass() -> bool {
        false
    }

    fn enable_shadows() -> bool {
        false
    }

    fn specialize(
        _pipeline: &MaterialPipeline,
        descriptor: &mut RenderPipelineDescriptor,
        layout: &MeshVertexBufferLayoutRef,
        _key: MaterialPipelineKey<Self>,
    ) -> Result<(), SpecializedMeshPipelineError> {
        // one sees through it, and into it
        descriptor.primitive.cull_mode = None;
        descriptor.vertex.buffers = vec![layout.0.get_layout(&[
            Mesh::ATTRIBUTE_POSITION.at_shader_location(0),
            Mesh::ATTRIBUTE_NORMAL.at_shader_location(1),
            Mesh::ATTRIBUTE_UV_0.at_shader_location(2),
        ])?];
        Ok(())
    }
}

/// What the view adds under the vehicle: the light of its plain blocks, and the lines.
#[derive(Component)]
struct Overlaid;

/// The dark laid over the world while the view is on.
#[derive(Component)]
struct Dark;

/// The card, and what its content is written under.
#[derive(Component)]
pub struct PowerCard;

pub(super) fn power_view_plugin(app: &mut App) {
    embed_shader!(app, "holo.wgsl");
    app.add_plugins(MaterialPlugin::<HoloMaterial>::default())
        .init_resource::<PowerView>()
        .add_systems(SpawnHud, spawn_card)
        .add_systems(OnExit(GameState::Game), |mut view: ResMut<PowerView>| {
            *view = PowerView::default();
        })
        .add_systems(
            Update,
            (
                toggle,
                ask,
                dim_the_world,
                show_modules,
                show_blocks,
                write_card,
            )
                .chain()
                .after(GameSet::UiMode)
                .after(super::modules::dress_modules)
                .run_if(in_state(GameState::Game)),
        );
}

/// Turns the view on and off, on the vehicle the player is aboard, or the nearest.
fn toggle(
    keys: Res<ButtonInput<KeyCode>>,
    key_map: Res<KeyMap>,
    ui_mode: Res<UIMode>,
    world: Res<ClientWorldMap>,
    player: Query<&Player, With<CurrentPlayerMarker>>,
    mut view: ResMut<PowerView>,
) {
    let vehicles = world.blocks.vehicles();
    if *ui_mode == UIMode::Closed && is_action_just_pressed(GameAction::PowerView, &keys, &key_map)
    {
        let on = !view.on;
        *view = PowerView { on, ..default() };
    }
    if !view.on {
        return;
    }
    let Ok(player) = player.single() else {
        return;
    };
    let aboard = player.deck.map(|deck| deck.vehicle);
    let seen = aboard.or_else(|| {
        let away = |vehicle: &Vehicle| {
            vehicle.world_box().map_or(f32::MAX, |(lo, hi)| {
                player.position.clamp(lo, hi).distance(player.position)
            })
        };
        vehicles
            .near(player.position, SEEN_WITHIN)
            .min_by(|a, b| away(a.1).total_cmp(&away(b.1)))
            .map(|(id, _)| id)
    });
    if seen != view.vehicle {
        view.vehicle = seen;
        view.reading = None;
        view.asked_at = 0.0;
    }
}

/// Asks the server for the networks of the vehicle looked at.
fn ask(time: Res<Time>, mut view: ResMut<PowerView>, client: Option<ResMut<RenetClient>>) {
    let now = time.elapsed_secs_f64();
    let Some(vehicle) = view.vehicle.filter(|_| view.on) else {
        return;
    };
    if view.asked_at > 0.0 && now - view.asked_at < ASK_PERIOD {
        return;
    }
    view.bypass_change_detection().asked_at = now;
    match (PowerMsg::ProbeShip(vehicle).encode(), client) {
        (Ok(msg), Some(mut client)) => {
            client.send_game_message(ClientToServerMessage::Feature(msg));
        }
        (Err(err), _) => error!("{err}"),
        (Ok(_), None) => {}
    }
}

/// Lays the dark over the world around the ship: a small sphere around the eye, drawn over all
/// that is solid and under all that is light.
fn dim_the_world(
    mut commands: Commands,
    view: Res<PowerView>,
    dark: Query<Entity, With<Dark>>,
    cameras: Query<Entity, With<crate::camera::CameraController>>,
    mut meshes: ResMut<Assets<Mesh>>,
    mut materials: ResMut<Assets<StandardMaterial>>,
) {
    let on = view.on && view.vehicle.is_some();
    if !on {
        for entity in &dark {
            commands.entity(entity).despawn();
        }
    } else if dark.is_empty() {
        let Ok(camera) = cameras.single() else {
            return;
        };
        commands.spawn((
            Dark,
            Mesh3d(meshes.add(Sphere::new(0.9))),
            MeshMaterial3d(materials.add(StandardMaterial {
                base_color: Color::srgba(0.004, 0.014, 0.035, 0.86),
                unlit: true,
                fog_enabled: false,
                alpha_mode: AlphaMode::Blend,
                cull_mode: None,
                // the first of what is drawn over the solid world
                depth_bias: -100_000.0,
                ..default()
            })),
            Transform::default(),
            NotShadowCaster,
            ChildOf(camera),
        ));
    }
}

/// The colour a device shows in, and how much it beats.
fn colour_of(device: &DeviceReading) -> (Vec3, f32) {
    match (device.status, device.kind.role()) {
        (PowerStatus::Starved | PowerStatus::NotConnected | PowerStatus::NetworkTooBig, _) => {
            (LACKS, 1.0)
        }
        (_, Role::Storage) if device.stored == 0 => (LACKS, 1.0),
        (_, Role::Storage) => (STORES, 0.0),
        (_, Role::Producer) if device.rate > 0 => (MAKES, 0.0),
        (_, Role::Consumer) if device.rate < 0 => (TAKES, 0.0),
        _ => (RESTS, 0.0),
    }
}

fn params(colour: Vec3, bright: f32, beat: f32, line: bool, quality: ShaderQuality) -> HoloParams {
    let exposure = if quality == ShaderQuality::Off {
        0.5
    } else {
        1.0
    };
    HoloParams {
        tint: colour.extend(bright),
        look: Vec4::new(f32::from(u8::from(line)), beat, exposure, 0.0),
    }
}

/// A light one sees through, of `colour`, for what is not there yet (`ghost`).
pub(super) fn ghostly(colour: Vec3, quality: ShaderQuality) -> HoloMaterial {
    HoloMaterial {
        params: params(colour, 1.6, 0.35, false, quality),
    }
}

/// Turns the modules of the vehicle looked at into light, each in the colour of what it does,
/// and the others back into what they are.
#[allow(clippy::type_complexity)]
fn show_modules(
    mut commands: Commands,
    view: Res<PowerView>,
    settings: Res<GraphicsSettings>,
    modules: Query<&ShipModule>,
    painted: Query<(
        Entity,
        &Painted,
        &ChildOf,
        Option<&MeshMaterial3d<HoloMaterial>>,
    )>,
    mut materials: ResMut<Assets<HoloMaterial>>,
) {
    for (entity, painted, parent, light) in &painted {
        let Ok(module) = modules.get(parent.parent()) else {
            continue;
        };
        let seen = view.on && view.vehicle == Some(module.vehicle);
        if !seen {
            if light.is_some() {
                commands
                    .entity(entity)
                    .remove::<MeshMaterial3d<HoloMaterial>>()
                    .insert(MeshMaterial3d(painted.0.clone()));
            }
            continue;
        }
        // a module broken down is off the networks
        let ((colour, beat), bright) = match view.device(module.part.cell) {
            _ if module.faulty => ((LACKS, 1.0), 1.5),
            Some(device) => (colour_of(device), 1.5),
            None => ((RESTS, 0.0), 0.8),
        };
        let params = params(colour, bright, beat, false, settings.shaders);
        match light {
            Some(light) => {
                let changed = materials
                    .get(&light.0)
                    .is_some_and(|look| look.params != params);
                if let Some(mut look) = changed.then(|| materials.get_mut(&light.0)).flatten() {
                    look.params = params;
                }
            }
            None => {
                commands
                    .entity(entity)
                    .remove::<MeshMaterial3d<StandardMaterial>>()
                    .insert(MeshMaterial3d(materials.add(HoloMaterial { params })));
            }
        }
    }
}

/// The vertices of the lines, or of the light of the blocks.
#[derive(Default)]
struct Strokes {
    positions: Vec<Vec3>,
    normals: Vec<Vec3>,
    uvs: Vec<Vec2>,
    indices: Vec<u32>,
}

impl Strokes {
    /// A box from `lo` to `hi`; each corner's normal and uv are what `look` says of it and of
    /// the normal of its side.
    fn cuboid(&mut self, lo: Vec3, hi: Vec3, look: impl Fn(Vec3, Vec3) -> (Vec3, Vec2)) {
        for axis in 0..3 {
            for side in [lo, hi] {
                let mut normal = Vec3::ZERO;
                normal[axis] = if side == lo { -1.0 } else { 1.0 };
                let (u, v) = ((axis + 1) % 3, (axis + 2) % 3);
                let first = self.positions.len() as u32;
                for (a, b) in [(lo, lo), (hi, lo), (hi, hi), (lo, hi)] {
                    let mut corner = side;
                    corner[u] = a[u];
                    corner[v] = b[v];
                    let (normal, uv) = look(corner, normal);
                    self.positions.push(corner);
                    self.normals.push(normal);
                    self.uvs.push(uv);
                }
                let quad = [0, 1, 2, 0, 2, 3].map(|corner| first + corner);
                self.indices.extend(quad);
            }
        }
    }

    /// A line from `a` to `b` along an axis, the power `flow` going that way, `far` blocks after
    /// its source; returns how far it ends.
    fn line(&mut self, a: Vec3, b: Vec3, far: f32, flow: f32, colour: Vec3) -> f32 {
        let along = b - a;
        let long = along.length();
        if long < 1e-3 {
            return far;
        }
        let way = along / long;
        let half = LINE + LINE_MORE * flow;
        let (lo, hi) = (a.min(b) - half, a.max(b) + half);
        self.cuboid(lo, hi, |corner, _| {
            (colour, Vec2::new(far + (corner - a).dot(way), flow))
        });
        far + long
    }

    fn mesh(self) -> Mesh {
        Mesh::new(
            PrimitiveTopology::TriangleList,
            RenderAssetUsages::RENDER_WORLD,
        )
        .with_inserted_attribute(Mesh::ATTRIBUTE_POSITION, self.positions)
        .with_inserted_attribute(Mesh::ATTRIBUTE_NORMAL, self.normals)
        .with_inserted_attribute(Mesh::ATTRIBUTE_UV_0, self.uvs)
        .with_inserted_indices(Indices::U32(self.indices))
    }
}

/// A knot of the networks as drawn: a module, or a block that carries power.
#[derive(Debug)]
struct Knot {
    centre: Vec3,
    /// The cell of the block that says what it does.
    core: IVec3,
    /// Those it touches, and where: the middle of the faces they share.
    beside: Vec<(usize, Vec3)>,
}

/// The knots of the networks of `vehicle`.
fn knots_of(vehicle: &Vehicle) -> Vec<Knot> {
    let mut knots: Vec<Knot> = Vec::new();
    let mut at: HashMap<IVec3, usize> = HashMap::default();
    let mut cells: Vec<Vec<IVec3>> = Vec::new();
    for (cell, block) in vehicle.blocks() {
        if block.id.power().is_none() || modules::is_filling(block.id) || modules::is_faulty(&block)
        {
            continue;
        }
        let taken =
            Module::of(block.id).map_or_else(|| vec![cell], |module| module.cells_at(cell, &block));
        let sum: Vec3 = taken.iter().map(|cell| cell.as_vec3() + 0.5).sum();
        for &cell in &taken {
            at.insert(cell, knots.len());
        }
        knots.push(Knot {
            centre: sum / taken.len() as f32,
            core: cell,
            beside: Vec::new(),
        });
        cells.push(taken);
    }
    for (knot, cells) in cells.iter().enumerate() {
        let mut touched: HashMap<usize, (Vec3, f32)> = HashMap::default();
        for &cell in cells {
            for step in [
                IVec3::X,
                IVec3::NEG_X,
                IVec3::Y,
                IVec3::NEG_Y,
                IVec3::Z,
                IVec3::NEG_Z,
            ] {
                let Some(&other) = at.get(&(cell + step)).filter(|other| **other != knot) else {
                    continue;
                };
                let (sum, faces) = touched.entry(other).or_default();
                *sum += cell.as_vec3() + 0.5 + step.as_vec3() * 0.5;
                *faces += 1.0;
            }
        }
        let mut beside: Vec<(usize, Vec3)> = touched
            .into_iter()
            .map(|(other, (sum, faces))| (other, sum / faces))
            .collect();
        beside.sort_by_key(|(other, _)| *other);
        knots[knot].beside = beside;
    }
    knots
}

/// The corners of a way from `a` to `b` that only goes along the axes, the longest last.
fn square_way(a: Vec3, b: Vec3) -> Vec<Vec3> {
    let gap = (b - a).abs();
    let mut axes = [0, 1, 2];
    axes.sort_by(|&i, &j| gap[i].total_cmp(&gap[j]));
    let mut way = vec![a];
    let mut at = a;
    for axis in axes {
        if gap[axis] > 1e-3 {
            at[axis] = b[axis];
            way.push(at);
        }
    }
    way
}

/// The lines the power of `vehicle` runs along: a tree over its knots from its greatest store,
/// each branch carrying what the devices past it give, or take.
fn lines_of(vehicle: &Vehicle, view: &PowerView) -> Strokes {
    let knots = knots_of(vehicle);
    let balance: Vec<i64> = knots
        .iter()
        .map(|knot| view.device(knot.core).map_or(0, |device| device.rate))
        .collect();
    let mut order: Vec<usize> = (0..knots.len()).collect();
    order.sort_by_key(|&knot| {
        let capacity = view
            .device(knots[knot].core)
            .map_or(0, |device| device.capacity);
        std::cmp::Reverse(capacity)
    });
    let mut strokes = Strokes::default();
    let mut reached = HashSet::new();
    for root in order {
        if !reached.insert(root) {
            continue;
        }
        let mut visited = vec![(root, None)];
        let mut queue = VecDeque::from([root]);
        while let Some(knot) = queue.pop_front() {
            for &(next, touch) in &knots[knot].beside {
                if reached.insert(next) {
                    visited.push((next, Some((knot, touch))));
                    queue.push_back(next);
                }
            }
        }
        let mut sums = balance.clone();
        for &(knot, parent) in visited.iter().rev() {
            let Some((parent, touch)) = parent else {
                continue;
            };
            let sum = sums[knot];
            sums[parent] += sum;
            let flow = (sum.unsigned_abs() as f32 / FULL_FLOW).sqrt().min(1.0);
            let colour = match sum.signum() {
                1 => MAKES,
                -1 => Vec3::new(0.3, 0.85, 1.0),
                _ => RESTS * 0.8,
            };
            let mut way = square_way(knots[knot].centre, touch);
            let mut rest = square_way(knots[parent].centre, touch);
            rest.reverse();
            way.extend(rest.into_iter().skip(1));
            if sum < 0 {
                way.reverse();
            }
            let mut far = 0.0;
            for pair in way.windows(2) {
                far = strokes.line(pair[0], pair[1], far, flow, colour);
            }
        }
    }
    // a light at the heart of each device, as big as what it moves
    for knot in &knots {
        let Some(device) = view.device(knot.core) else {
            continue;
        };
        let (colour, _) = colour_of(device);
        let moved = (device.rate.unsigned_abs() as f32 / FULL_FLOW)
            .sqrt()
            .min(1.0);
        let half = 0.24 + 0.3 * moved;
        strokes.cuboid(knot.centre - half, knot.centre + half, |_, _| {
            (colour * 2.2, Vec2::ZERO)
        });
    }
    strokes
}

/// Hides the blocks of the vehicle looked at under the light of their shape, and draws the lines
/// of its power, again at each reading.
#[allow(clippy::too_many_arguments)]
fn show_blocks(
    mut commands: Commands,
    view: Res<PowerView>,
    settings: Res<GraphicsSettings>,
    world: Res<ClientWorldMap>,
    drawn: Res<VehicleMeshes>,
    overlaid: Query<Entity, With<Overlaid>>,
    mut visibilities: Query<&mut Visibility>,
    mut meshes: ResMut<Assets<Mesh>>,
    mut materials: ResMut<Assets<HoloMaterial>>,
    mut hidden: Local<Option<VehicleId>>,
    mut revision: Local<u64>,
) {
    let seen = view.vehicle.filter(|_| view.on);
    if *hidden != seen {
        if let Some(was) = hidden.take() {
            for entity in drawn.blocks_of(was) {
                if let Ok(mut visibility) = visibilities.get_mut(entity) {
                    *visibility = Visibility::Inherited;
                }
            }
        }
        *hidden = seen;
    }
    let shown = seen.and_then(|id| Some((id, world.blocks.vehicles().get(id)?, drawn.root(id)?)));
    let Some((id, vehicle, root)) = shown else {
        for entity in &overlaid {
            commands.entity(entity).despawn();
        }
        return;
    };
    for entity in drawn.blocks_of(id) {
        if let Ok(mut visibility) = visibilities.get_mut(entity) {
            visibility.set_if_neq(Visibility::Hidden);
        }
    }
    if !view.is_changed() && *revision == vehicle.revision() && !overlaid.is_empty() {
        return;
    }
    *revision = vehicle.revision();
    for entity in &overlaid {
        commands.entity(entity).despawn();
    }
    let modules: HashSet<IVec3> = module_cells(vehicle).into_iter().collect();
    let mut plain = Strokes::default();
    for (cell, _) in vehicle.blocks() {
        if !modules.contains(&cell) {
            let lo = cell.as_vec3() + 0.02;
            plain.cuboid(lo, lo + 0.96, |_, normal| (normal, Vec2::ZERO));
        }
    }
    let lines = lines_of(vehicle, &view);
    for (strokes, line) in [(plain, false), (lines, true)] {
        if strokes.positions.is_empty() {
            continue;
        }
        let params = params(RESTS, 1.0, 0.0, line, settings.shaders);
        commands.spawn((
            Overlaid,
            Mesh3d(meshes.add(strokes.mesh())),
            MeshMaterial3d(materials.add(HoloMaterial { params })),
            Transform::default(),
            Visibility::Inherited,
            NotShadowCaster,
            ChildOf(root),
        ));
    }
}

fn spawn_card(mut commands: Commands, column: Single<Entity, With<TopLeftColumn>>) {
    commands.spawn((
        PowerCard,
        Node {
            display: Display::None,
            flex_direction: FlexDirection::Column,
            ..default()
        },
        Pickable::IGNORE,
        ChildOf(*column),
    ));
}

/// How long the batteries of `net` last, or take to be full, in seconds, and which.
fn lasts(net: &NetReading) -> Option<(bool, f64)> {
    let gain = net.charged as i64 - net.discharged as i64;
    let left = if gain < 0 {
        net.stored
    } else {
        net.capacity.saturating_sub(net.stored)
    };
    (gain != 0 && left > 0).then(|| {
        let ticks = left as f64 / gain.unsigned_abs() as f64;
        (gain > 0, ticks / f64::from(shared::TICKS_PER_SECOND as u32))
    })
}

/// A time of `seconds`, in hours, minutes and seconds.
fn duration(seconds: f64) -> String {
    let seconds = seconds.round() as u64;
    match (seconds / 3600, seconds / 60 % 60, seconds % 60) {
        (0, 0, s) => format!("{s} s"),
        (0, m, s) => format!("{m} min {s:02} s"),
        (h, m, _) => format!("{h} h {m:02} min"),
    }
}

/// The devices of a ship that do the same: what they are, how many, what they move together and
/// hold.
#[derive(Debug)]
struct Group {
    item: ItemId,
    device: DeviceReading,
    count: u32,
}

fn groups_of(vehicle: &Vehicle, reading: &ShipReading) -> Vec<Group> {
    let mut groups: Vec<Group> = Vec::new();
    for (cell, _, device) in &reading.devices {
        let Some(item) = vehicle
            .block(*cell)
            .and_then(|block| block.id.picked_item())
        else {
            continue;
        };
        let same = groups
            .iter_mut()
            .find(|group| group.item == item && group.device.status == device.status);
        match same {
            Some(group) => {
                group.count += 1;
                group.device.rate += device.rate;
                group.device.stored += device.stored;
                group.device.capacity += device.capacity;
            }
            None => groups.push(Group {
                item,
                device: device.clone(),
                count: 1,
            }),
        }
    }
    groups.sort_by_key(|group| std::cmp::Reverse(group.device.rate.unsigned_abs()));
    groups
}

/// The networks of a ship as one.
fn whole(reading: &ShipReading) -> NetReading {
    let mut whole = NetReading::default();
    for net in &reading.nets {
        whole.made += net.made;
        whole.asked += net.asked;
        whole.delivered += net.delivered;
        whole.charged += net.charged;
        whole.discharged += net.discharged;
        whole.stored += net.stored;
        whole.capacity += net.capacity;
    }
    whole
}

/// Writes the card again at each reading.
fn write_card(
    mut commands: Commands,
    view: Res<PowerView>,
    world: Res<ClientWorldMap>,
    assets: Res<AssetServer>,
    key_map: Res<KeyMap>,
    mut root: Query<(Entity, &mut Node), With<PowerCard>>,
) {
    let Ok((root, mut node)) = root.single_mut() else {
        return;
    };
    let display = if view.on {
        Display::Flex
    } else {
        Display::None
    };
    if node.display != display {
        node.display = display;
    }
    if !view.on || !view.is_changed() {
        return;
    }
    commands.entity(root).despawn_related::<Children>();
    let fonts = Fonts::new(&assets);
    let (panel, header) = card(&mut commands, &fonts, root, tr("power.view.title"));
    let vehicle = view.vehicle.and_then(|id| world.blocks.vehicles().get(id));
    let (Some(vehicle), Some(reading)) = (vehicle, &view.reading) else {
        let words = if vehicle.is_some() {
            "power.card.no_reading"
        } else {
            "power.view.no_ship"
        };
        commands.spawn((fonts.muted(tr(words)), ChildOf(panel)));
        return;
    };
    let net = whole(reading);
    let starved = net.delivered < net.asked * 99 / 100;
    let (state, tint) = if starved {
        ("power.view.short", theme::danger())
    } else if net.delivered + net.charged == 0 && net.stored == 0 {
        ("power.view.dead", theme::muted())
    } else {
        ("power.view.steady", theme::ok())
    };
    commands.spawn((
        debug_line(tr(state), tint, fonts.label.clone()),
        ChildOf(header),
    ));
    let mut line = |label: &str, value: String, colour: Color| {
        commands.spawn((
            Node {
                justify_content: JustifyContent::SpaceBetween,
                ..row(theme::space_s())
            },
            ChildOf(panel),
            children![
                fonts.muted(label),
                debug_line(&value, colour, fonts.value.clone())
            ],
        ));
    };
    line(tr("power.card.made"), power(net.made), colour(MAKES));
    line(tr("power.card.asked"), power(net.asked), colour(TAKES));
    if starved {
        line(
            tr("power.card.delivered"),
            power(net.delivered),
            theme::danger(),
        );
    }
    if net.capacity > 0 {
        line(
            tr("power.card.stored"),
            energy_of(net.stored, net.capacity),
            colour(STORES),
        );
        if let Some((fills, seconds)) = lasts(&net) {
            let label = if fills {
                "power.view.full_in"
            } else {
                "power.view.empty_in"
            };
            line(tr(label), duration(seconds), theme::text());
        }
        gauge(
            &mut commands,
            panel,
            share(net.stored, net.capacity),
            colour(STORES),
        );
    }
    if reading.nets.len() > 1 {
        let words = trf("power.view.apart", &[("count", &reading.nets.len())]);
        commands.spawn((
            debug_line(&words, theme::danger(), fonts.label.clone()),
            ChildOf(panel),
        ));
    }
    let faulty = modules::cores(vehicle.blocks())
        .iter()
        .filter(|(_, block)| modules::is_faulty(block))
        .count();
    if faulty > 0 {
        let words = trf("power.view.faulty", &[("count", &faulty)]);
        commands.spawn((
            debug_line(&words, theme::danger(), fonts.label.clone()),
            ChildOf(panel),
        ));
    }
    for group in groups_of(vehicle, reading).iter().take(MOST_ROWS) {
        device_row(&mut commands, &fonts, panel, group);
    }
    let key = bound_key(Some(&key_map), GameAction::PowerView);
    commands.spawn((
        fonts.muted(&trf("power.view.close", &[("key", &key)])),
        ChildOf(panel),
    ));
}

fn colour(light: Vec3) -> Color {
    Color::srgb(light.x, light.y, light.z)
}

/// A bar filled up to `part`.
fn gauge(commands: &mut Commands, parent: Entity, part: f32, tint: Color) {
    commands.spawn((
        Node {
            width: percent(100),
            height: px(6),
            ..default()
        },
        BackgroundColor(theme::slot()),
        ChildOf(parent),
        children![(
            Node {
                width: percent(part * 100.0),
                height: percent(100),
                ..default()
            },
            BackgroundColor(tint),
        )],
    ));
}

/// The row of `group`: a light of its colour, its name, what it does and what it moves.
fn device_row(commands: &mut Commands, fonts: &Fonts, panel: Entity, group: &Group) {
    let (light, _) = colour_of(&group.device);
    let name = match group.count {
        1 => item_name(group.item).to_string(),
        count => format!("{count} × {}", item_name(group.item)),
    };
    let moved = match group.device.rate {
        0 => String::new(),
        rate if rate > 0 => format!("+{}", power(rate.unsigned_abs())),
        rate => format!("-{}", power(rate.unsigned_abs())),
    };
    let block = commands
        .spawn((
            Node {
                flex_direction: FlexDirection::Column,
                margin: UiRect::top(px(3)),
                ..default()
            },
            ChildOf(panel),
        ))
        .id();
    commands.spawn((
        row(theme::space_xs()),
        ChildOf(block),
        children![
            (
                Node {
                    width: px(8),
                    height: px(8),
                    ..default()
                },
                BackgroundColor(colour(light)),
            ),
            debug_line(&name, theme::text(), fonts.label.clone()),
            Node {
                flex_grow: 1.0,
                ..default()
            },
            debug_line(&moved, colour(light), fonts.label.clone()),
        ],
    ));
    commands.spawn((
        Node {
            margin: UiRect::left(px(8.0 + theme::space_xs())),
            ..default()
        },
        ChildOf(block),
        children![debug_line(
            tr(group.device.status.lang_key()),
            status_colour(group.device.status),
            fonts.label.clone()
        )],
    ));
}

#[cfg(test)]
mod tests {
    use super::*;
    use shared::vehicles::parts::facing_block;
    use shared::vehicles::VehiclePose;
    use shared::world::BlockId;

    /// The bug caught: a module of a ship drawn off its network, or one drawn twice, when the
    /// hull that joins them is several blocks wide.
    #[test]
    fn the_modules_of_a_ship_are_one_knot_each_all_joined() {
        let up = |y: i32, id| (IVec3::Y * y, facing_block(id, IVec3::Y));
        let ship = Vehicle::from_blocks(
            [
                (
                    IVec3::NEG_Y,
                    facing_block(BlockId::HeavyEngine, IVec3::NEG_Y),
                ),
                up(0, BlockId::TankSection),
                up(4, BlockId::ServiceSection),
                up(7, BlockId::Capsule),
            ],
            VehiclePose::default(),
        );
        let knots = knots_of(&ship);
        assert_eq!(knots.len(), modules_in(&ship));
        let mut reached = HashSet::from([0]);
        let mut queue = vec![0];
        while let Some(knot) = queue.pop() {
            for (next, _) in &knots[knot].beside {
                if reached.insert(*next) {
                    queue.push(*next);
                }
            }
        }
        assert_eq!(reached.len(), knots.len());
    }

    fn modules_in(ship: &Vehicle) -> usize {
        shared::vehicles::modules::cores(ship.blocks()).len()
    }
}
