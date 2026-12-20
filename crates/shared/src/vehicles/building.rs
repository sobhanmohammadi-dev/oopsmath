//! Building on vehicles and using their blocks (`docs/rfcs/vehicles.md`, Building on a
//! vehicle): the clicks of an input go to the grid of the vehicle it names
//! (`PlayerFrameInput::deck_frame`) when the player aims at that grid nearer than at the world.
//! The world's code does it all: the player and its look are moved into the grid's frame, and
//! the grid's `ChunkMap` stands for the world. Breaking, placing, mining's cracks, the chairs and
//! the helm work aboard as they do on the ground. The Core takes the anchor, the engines,
//! thrusters and generators the fuel (`fuel`), and the ergol tanks the ergol (`ergol`); a wire
//! spool strings no line there.

use bevy::math::{
    bounding::{Aabb3d, RayCast3d},
    Dir3, IVec3, Vec3,
};

use super::aboard::{Deck, DeckFrame};
use super::modules::{self, Module};
use super::parts::PartKind;
use crate::{
    gravity::Gravity,
    messages::{NetworkAction, PlayerFrameInput},
    players::{
        blocks::{held_item, holds_what_places, BlockInteractions},
        movement::MAX_FRAME_DELTA_MS,
        sitting::sit,
        Player,
    },
    world::{
        furnace::fuel_ticks, raycast, raycast::FaceDirectionExt, BlockData, BlockId, ChunkMap,
        ItemId,
    },
};

/// How far a ray is followed to compare the grid's hit with the world's, in blocks.
const COMPARED_REACH: f32 = 20.0;

/// The vehicle of `action.deck_frame` when the player aims at its grid, nearer than at the
/// world's blocks.
pub fn aims_at_grid(
    player: &Player,
    world: &ChunkMap,
    action: &PlayerFrameInput,
) -> Option<DeckFrame> {
    let frame = action.deck_frame?;
    let vehicle = world.vehicles().get(frame.vehicle)?;
    let aim = crate::players::blocks::aim_camera(player, action);
    let (camera, position) = (
        frame.camera_to_local(&aim),
        frame.pose.to_local(player.position),
    );
    let grid_hit = raycast::raycast(&vehicle.grid, &camera, &position, action.view_mode)?;
    let (origin, direction) = raycast::aim_ray(&camera, &position, action.view_mode);
    let grid_distance = distance_to(origin, direction, &grid_hit.bbox)?;
    let world_distance = raycast::raycast(world, &aim, &player.position, action.view_mode)
        .and_then(|hit| {
            let (origin, direction) = raycast::aim_ray(&aim, &player.position, action.view_mode);
            distance_to(origin, direction, &hit.bbox)
        });
    world_distance
        .is_none_or(|world| grid_distance < world)
        .then_some(frame)
}

/// The cell of the grid of `vehicle` the player aims at, as `interact_on_grid` finds it.
pub fn aimed_at(
    player: &Player,
    vehicle: &super::Vehicle,
    action: &PlayerFrameInput,
) -> Option<IVec3> {
    let frame = action.deck_frame?;
    let mut local = player.clone();
    local.position = frame.pose.to_local(player.position);
    let mut action = action.clone();
    action.camera = frame.camera_to_local(&action.camera);
    raycast::raycast(
        &vehicle.grid,
        &crate::players::blocks::aim_camera(&local, &action),
        &local.position,
        action.view_mode,
    )
    .map(|hit| hit.position)
}

/// How far along the ray from `origin` toward `direction` it meets `bbox`.
fn distance_to(origin: Vec3, direction: Vec3, bbox: &Aabb3d) -> Option<f32> {
    let direction = Dir3::new(direction).ok()?;
    RayCast3d::new(origin, direction, COMPARED_REACH).aabb_intersection_at(bbox)
}

/// Runs `interact`, the world's code of the blocks, on the grid of the vehicle `frame` names,
/// the player and its look moved into the grid's frame; then the vehicle takes in what changed
/// (`Vehicle::take_in_edits`), and what the interactions tell of places is put back into the
/// world. A player seated on a chair or the helm of the grid by it is aboard. None when the
/// vehicle is gone.
pub fn interact_on_grid(
    player: &mut Player,
    world: &mut ChunkMap,
    action: &PlayerFrameInput,
    frame: DeckFrame,
    interact: impl FnOnce(&mut Player, &mut ChunkMap, &PlayerFrameInput) -> BlockInteractions,
) -> Option<BlockInteractions> {
    let vehicle = world.vehicles_mut().get_mut(frame.vehicle)?;
    let mut local = action.clone();
    local.camera = frame.camera_to_local(&action.camera);
    local.deck_frame = None;
    // The cell a client predicted an edit in is one of the world's
    local.predicted_block = None;
    let (world_position, world_velocity) = (player.position, player.velocity);
    let seated = player.sitting.is_some();
    let gravity = player.gravity;
    player.position = frame.pose.to_local(world_position);
    let aimed = raycast::raycast(
        &vehicle.grid,
        &crate::players::blocks::aim_camera(player, &local),
        &player.position,
        local.view_mode,
    );
    // A module is used, filled and broken by any of its cells
    let module = aimed.and_then(|hit| super::modules::core_at(&vehicle.grid, hit.position));
    let aimed_id = module
        .map(|(_, core)| core.id)
        .or_else(|| aimed.map(|hit| hit.block.id));
    // A right click on the Core lifts or drops the anchor, once a press; with a block in the
    // hand, the block is placed against it as against any
    let on_core = aimed.is_some_and(|hit| hit.block.id == BlockId::VehicleCore);
    if on_core
        && action.is_pressed(NetworkAction::RightClick)
        && !action.is_pressed(NetworkAction::SneakOrFlyDown)
        && !holds_what_places(player, action)
        && player.game_mode.may_build()
    {
        let ready = player.place_wait_ms <= action.delta_ms.min(MAX_FRAME_DELTA_MS);
        if ready {
            vehicle.anchored = !vehicle.anchored;
        }
        player.place_wait_ms = u64::MAX;
        player.position = world_position;
        return Some(BlockInteractions::default());
    }
    // One on the coupler of a railway car lets the next car go (`server::trains`)
    let coupler = aimed.filter(|hit| hit.block.id == BlockId::Coupler);
    if let Some(hit) = coupler.filter(|_| {
        action.is_pressed(NetworkAction::RightClick)
            && !action.is_pressed(NetworkAction::SneakOrFlyDown)
            && !holds_what_places(player, action)
            && player.game_mode.may_build()
    }) {
        if player.place_wait_ms <= action.delta_ms.min(MAX_FRAME_DELTA_MS) {
            vehicle.coupler_used = Some(hit.position);
        }
        player.place_wait_ms = u64::MAX;
        player.position = world_position;
        return Some(BlockInteractions::default());
    }
    // A right click on an engine or a thruster with a fuel in the hand pours one into the tank,
    // once a press; sneaking, the block is placed against it as against any
    let on_burner = aimed.is_some_and(|hit| super::fuel::is_burner(hit.block.id));
    let holds_fuel = held_item(player, action).is_some_and(|item| fuel_ticks(item).is_some());
    if on_burner
        && holds_fuel
        && action.is_pressed(NetworkAction::RightClick)
        && !action.is_pressed(NetworkAction::SneakOrFlyDown)
    {
        if player.place_wait_ms <= action.delta_ms.min(MAX_FRAME_DELTA_MS) {
            super::fuel::pour(vehicle, player, action.hotbar_slot);
        }
        player.place_wait_ms = u64::MAX;
        player.position = world_position;
        return Some(BlockInteractions::default());
    }
    // A right click on an ergol tank with an ergol in the hand pours it into the tanks, as fuel
    let on_tank = aimed_id.is_some_and(super::ergol::is_tank);
    let holds_ergol = held_item(player, action) == Some(crate::world::ItemId::Ergol);
    if on_tank
        && holds_ergol
        && action.is_pressed(NetworkAction::RightClick)
        && !action.is_pressed(NetworkAction::SneakOrFlyDown)
    {
        if player.place_wait_ms <= action.delta_ms.min(MAX_FRAME_DELTA_MS) {
            super::ergol::pour(vehicle, player, action.hotbar_slot);
        }
        player.place_wait_ms = u64::MAX;
        player.position = world_position;
        return Some(BlockInteractions::default());
    }
    // A right click on a module broken down with an iron ingot in the hand repairs it
    let broken_down = module.filter(|(_, core)| modules::is_faulty(core));
    if let Some((at, _)) = broken_down.filter(|_| {
        held_item(player, action) == Some(REPAIR_ITEM)
            && action.is_pressed(NetworkAction::RightClick)
    }) {
        if player.place_wait_ms <= action.delta_ms.min(MAX_FRAME_DELTA_MS) {
            if !player.game_mode.is_creative() {
                player
                    .inventory
                    .remove_item_from_stack(action.hotbar_slot, 1);
            }
            modules::set_fault(vehicle, at, false);
        }
        player.place_wait_ms = u64::MAX;
        player.position = world_position;
        return Some(BlockInteractions::default());
    }
    // A wire spool strings no line aboard (`docs/rfcs/electricity-aboard.md`): a press on a pole
    // is spent, as on a pole it may not string; on any other block it does what an empty hand
    // does
    let holds_spool = held_item(player, action) == Some(crate::world::ItemId::WireSpool);
    let on_pole =
        aimed.is_some_and(|hit| hit.block.id.power() == Some(crate::world::power::PowerKind::Pole));
    if holds_spool && on_pole && action.is_pressed(NetworkAction::RightClick) {
        player.place_wait_ms = u64::MAX;
        player.position = world_position;
        return Some(BlockInteractions::default());
    }
    // The grid's down is its own, whatever pulls in the world
    player.gravity = Gravity::Down;
    // a landing leg is the ladder of its ship: it takes the player up to the cockpit
    let aboard_by = module.and_then(|(at, core)| {
        if core.id == BlockId::LandingLeg && !holds_what_places(player, action) {
            vehicle
                .blocks()
                .find(|(_, block)| Module::of(block.id).is_some() && is_helm(block.id))
        } else {
            Some((at, core))
        }
    });
    let seat = aboard_by.filter(|(_, core)| {
        super::parts::is_cockpit(core.id)
            && action.is_pressed(NetworkAction::RightClick)
            && !action.is_pressed(NetworkAction::SneakOrFlyDown)
            && player.place_wait_ms <= action.delta_ms.min(MAX_FRAME_DELTA_MS)
    });
    let held = player.inventory.inner.get(&action.hotbar_slot).cloned();
    let mut interactions = match seat {
        Some((at, core)) => {
            sit(player, at, core.direction);
            player.place_wait_ms = u64::MAX;
            BlockInteractions::default()
        }
        None => interact(player, &mut vehicle.grid, &local),
    };
    player.gravity = gravity;
    // A module goes on in line with the one it is put against, and the mirror puts its twin
    let mirror = action.is_pressed(NetworkAction::Mirror);
    if let Some((hit, placed)) = aimed.zip(interactions.placed_at.first().copied()) {
        let face = hit.face.to_ivec3();
        let block = vehicle.grid.get_block(placed).copied();
        if let Some(block) = block {
            let (at, aligned) = if action.is_pressed(NetworkAction::SneakOrFlyDown) {
                (placed, block)
            } else {
                modules::aligned(&vehicle.grid, hit.position, face, placed, block)
            };
            let inside = || {
                Module::of(aligned.id).is_some_and(|module| {
                    let cells = module.cells_at(at, &aligned);
                    cells.into_iter().any(|cell| holds_player(player, cell))
                })
            };
            if (at, aligned) != (placed, block) || inside() {
                vehicle.grid.remove_block(placed);
                let free = vehicle.grid.get_block(at).is_none() && super::in_grid(at);
                if free && !inside() {
                    super::load_chunk(
                        &mut vehicle.grid,
                        crate::world::global_block_to_chunk_pos(&at),
                    );
                    vehicle.grid.set_block(at, aligned);
                    put_cell(&mut vehicle.grid, at, aligned);
                } else {
                    // no room there: back to the hand
                    interactions.placed.clear();
                    give_back(player, action.hotbar_slot, &held);
                }
            }
            if mirror && !interactions.placed.is_empty() {
                let twin = modules::mirrored(vehicle, at, aligned);
                if let Some((cell, twin)) = twin.filter(|(cell, _)| super::in_grid(*cell)) {
                    place_twin(player, vehicle, action, cell, twin);
                }
            }
        }
    }
    if player.sitting.is_some() && !seated {
        // Seated on the grid: aboard, still on the seat
        let deck = Deck {
            vehicle: frame.vehicle,
            position: player.position,
            velocity: Vec3::ZERO,
        };
        player.deck = Some(deck);
        player.position = frame.pose.to_world(deck.position);
        player.velocity = frame.velocity_at(player.position);
    } else {
        player.position = world_position;
        player.velocity = world_velocity;
    }
    // The cell aimed at and the one before it are told again, whatever was done there: a
    // client's prediction refused by the server is undone
    if let Some(hit) = aimed {
        vehicle.touch(hit.position);
        vehicle.touch(hit.position + hit.face.to_ivec3());
    }
    vehicle.take_in_edits();
    // A module with no room for all its cells goes back to the hand that placed it
    let refused = vehicle.take_refused().len();
    if refused > 0 && refused >= interactions.placed.len() {
        interactions.placed.clear();
        give_back(player, action.hotbar_slot, &held);
    }
    for broken in &mut interactions.broken {
        if let Some((_, core)) = module.filter(|_| modules::is_filling(broken.block)) {
            broken.block = core.id;
        }
    }
    let to_world_cell = |cell: IVec3| {
        frame
            .pose
            .to_world(cell.as_vec3() + Vec3::splat(0.5))
            .floor()
            .as_ivec3()
    };
    for broken in &mut interactions.broken {
        broken.position = to_world_cell(broken.position);
    }
    for spawned in &mut interactions.spawned {
        spawned.position = frame.pose.to_world(spawned.position);
    }
    // What names cells of the world for the server to act on does not hold for a grid's
    interactions.signs.clear();
    interactions.dummies.clear();
    let grid = &vehicle.grid;
    let is_bed = |at: &IVec3| grid.get_block(*at).is_some_and(|b| b.id.is_bedroll());
    interactions.berths = std::mem::take(&mut interactions.bedrolls)
        .into_iter()
        .filter(is_bed)
        .map(|at| (frame.vehicle, at))
        .collect();
    interactions.frames.clear();
    interactions.displays.clear();
    interactions.banners.clear();
    interactions.fertilized.clear();
    interactions.placed_at.clear();
    interactions.used.clear();
    interactions.shots.clear();
    Some(interactions)
}

/// Where the module a player holds would go if it placed it now (`preview`).
#[derive(Debug, Clone, PartialEq)]
pub struct Preview {
    /// The vehicle it goes on, none when it founds one in the world.
    pub on: Option<super::VehicleId>,
    /// Its core, then its twin's with the mirror on: the cell, and whether there is room.
    pub cores: Vec<(IVec3, BlockData, bool)>,
}

/// What `player`, holding a module and aiming as `action` says, would place: as
/// `interact_on_grid` does on a vehicle, or against the world's blocks, where it founds one.
pub fn preview(player: &Player, world: &ChunkMap, action: &PlayerFrameInput) -> Option<Preview> {
    let item = held_item(player, action)?;
    let crate::world::ItemType::Block(id) = item.get_default_type() else {
        return None;
    };
    let module = Module::of(id)?;
    let kind = PartKind::of(id)?;
    let laid = |face: IVec3, camera: &bevy::prelude::Transform| {
        let (direction, level) = super::parts::placed(id, kind, face, camera.forward().into());
        BlockData {
            level,
            ..BlockData::new(id, direction)
        }
    };
    let Some(frame) = aims_at_grid(player, world, action) else {
        let hit = raycast::raycast(world, &action.camera, &player.position, action.view_mode)?;
        let face = hit.face.to_ivec3();
        let at = if hit.block.id.is_replaceable() {
            hit.position
        } else {
            hit.position + face
        };
        let block = laid(face, &action.camera);
        let free = module.cells_at(at, &block).into_iter().all(|cell| {
            let there = world.get_block(cell);
            there.is_none_or(|there| there.id.is_replaceable()) && !holds_player(player, cell)
        });
        return Some(Preview {
            on: None,
            cores: vec![(at, block, free)],
        });
    };
    let vehicle = world.vehicles().get(frame.vehicle)?;
    let mut local = player.clone();
    local.position = frame.pose.to_local(player.position);
    let camera = frame.camera_to_local(&action.camera);
    let hit = raycast::raycast(&vehicle.grid, &camera, &local.position, action.view_mode)?;
    let face = hit.face.to_ivec3();
    let placed = (hit.position + face, laid(face, &camera));
    let (at, block) = if action.is_pressed(NetworkAction::SneakOrFlyDown) {
        placed
    } else {
        modules::aligned(&vehicle.grid, hit.position, face, placed.0, placed.1)
    };
    let free = |at: IVec3, block: &BlockData| {
        module.cells_at(at, block).into_iter().all(|cell| {
            super::in_grid(cell)
                && vehicle.grid.get_block(cell).is_none()
                && !holds_player(&local, cell)
        })
    };
    let fits = free(at, &block);
    let mut cores = vec![(at, block, fits)];
    if action.is_pressed(NetworkAction::Mirror) {
        if let Some((cell, twin)) = modules::mirrored(vehicle, at, block) {
            cores.push((cell, twin, fits && free(cell, &twin)));
        }
    }
    Some(Preview {
        on: Some(frame.vehicle),
        cores,
    })
}

/// What repairs a module broken down, one at a time.
pub const REPAIR_ITEM: ItemId = ItemId::IronIngot;

/// Whether the block `id` seats the pilot of a vehicle.
fn is_helm(id: BlockId) -> bool {
    PartKind::of(id) == Some(PartKind::Helm)
}

/// Whether the cell `cell` of a grid is where `player`, in the frame of that grid, stands.
fn holds_player(player: &Player, cell: IVec3) -> bool {
    let half = player.half_size();
    let (low, high) = (player.position - half, player.position + half);
    let cell = cell.as_vec3();
    cell.cmplt(high).all() && (cell + Vec3::ONE).cmpgt(low).all()
}

/// Gives an electrical block put at `at` its cell.
fn put_cell(grid: &mut ChunkMap, at: IVec3, block: BlockData) {
    if block.id.holds_power_cell() {
        grid.insert_power_cell(at, crate::world::power::PowerCell::default());
    }
}

/// Puts what the player held before it placed it back in its hand.
fn give_back(player: &mut Player, slot: u32, held: &Option<crate::world::ItemStack>) {
    if let Some(held) = held {
        player.inventory.inner.insert(slot, *held);
    }
}

/// Places the `twin` of what the player placed at `cell`, with another of it from its hand,
/// where its whole module has room: nothing is placed, and nothing taken, where it has none.
fn place_twin(
    player: &mut Player,
    vehicle: &mut super::Vehicle,
    action: &PlayerFrameInput,
    cell: IVec3,
    twin: BlockData,
) {
    let cells =
        Module::of(twin.id).map_or_else(|| vec![cell], |module| module.cells_at(cell, &twin));
    let free = cells
        .iter()
        .all(|cell| super::in_grid(*cell) && vehicle.grid.get_block(*cell).is_none());
    let holds = player.game_mode.is_creative()
        || held_item(player, action).is_some_and(
            |item| matches!(item.get_default_type(), crate::world::ItemType::Block(id) if id == twin.id),
        );
    if !free || !holds {
        return;
    }
    if !player.game_mode.is_creative() {
        player
            .inventory
            .remove_item_from_stack(action.hotbar_slot, 1);
    }
    super::load_chunk(
        &mut vehicle.grid,
        crate::world::global_block_to_chunk_pos(&cell),
    );
    vehicle.grid.set_block(cell, twin);
    put_cell(&mut vehicle.grid, cell, twin);
}

#[cfg(test)]
mod tests {
    use bevy::prelude::Transform;

    use super::*;
    use crate::players::blocks::{simulate_player_block_interactions, CallerType};
    use crate::players::game_mode::GameMode;
    use crate::vehicles::{Vehicle, VehicleId, VehiclePose};
    use crate::world::{BlockData, BlockDirection, ItemId, ItemStack};

    /// The bug caught: a right click on the Core with a block in the hand dropped or lifted the
    /// anchor instead of placing the block, which only sneaking placed.
    #[test]
    fn a_right_click_on_the_core_places_a_block_held_and_turns_the_anchor_empty_handed() {
        for held in [None, Some(ItemId::OakPlanks)] {
            let mut world = ChunkMap::default();
            let core = BlockData::new(BlockId::VehicleCore, BlockDirection::Front);
            let mut vehicle = Vehicle::from_blocks(
                [(IVec3::ZERO, core)],
                VehiclePose::at(Vec3::new(0.0, 64.0, 0.0)),
            );
            vehicle.anchored = true;
            let id = VehicleId(1);
            world.vehicles_mut().insert(id, vehicle);
            // in front of its south face, looking at it
            let position = Vec3::new(0.5, 64.5, 3.0);
            let camera = Transform::from_translation(position)
                .looking_at(Vec3::new(0.5, 64.5, 0.5), Vec3::Y);
            let mut player = Player::new(1, "tester".to_string(), position, camera);
            player.game_mode = GameMode::Creative;
            if let Some(item) = held {
                player.inventory.inner.insert(
                    0,
                    ItemStack {
                        item_id: item,
                        item_type: item.get_default_type(),
                        nb: 1,
                    },
                );
            }
            let frame = DeckFrame::of(id, world.vehicles().get(id).unwrap());
            let input = PlayerFrameInput {
                inputs: [NetworkAction::RightClick].into(),
                camera,
                deck_frame: Some(frame),
                ..Default::default()
            };
            assert_eq!(aims_at_grid(&player, &world, &input), Some(frame));
            interact_on_grid(
                &mut player,
                &mut world,
                &input,
                frame,
                |player, grid, action| {
                    simulate_player_block_interactions(player, grid, action, CallerType::Server)
                },
            );
            let vehicle = world.vehicles().get(id).unwrap();
            if held.is_some() {
                assert!(vehicle.anchored, "the anchor stays down");
                assert_eq!(vehicle.len(), 2, "the block placed against the core");
            } else {
                assert!(!vehicle.anchored, "the anchor lifted");
                assert_eq!(vehicle.len(), 1);
            }
        }
    }

    /// The bug caught: a wire spool used on two poles aboard strung a line between cells of a
    /// grid, which its networks would have crossed, and took a spool for it.
    #[test]
    fn a_wire_spool_used_aboard_strings_no_line() {
        let mut world = ChunkMap::default();
        let pole = BlockData::new(BlockId::PowerPole, BlockDirection::Front);
        let poles = [IVec3::ZERO, IVec3::new(4, 0, 0)];
        let vehicle = Vehicle::from_blocks(
            poles.map(|cell| (cell, pole)),
            VehiclePose::at(Vec3::new(0.0, 64.0, 0.0)),
        );
        let id = VehicleId(1);
        world.vehicles_mut().insert(id, vehicle);
        let mut player = Player::new(1, "tester".to_string(), Vec3::ZERO, Transform::default());
        player.inventory.inner.insert(
            0,
            ItemStack {
                item_id: ItemId::WireSpool,
                item_type: ItemId::WireSpool.get_default_type(),
                nb: 4,
            },
        );
        for at in poles {
            // in front of the pole's south face, looking at it
            let target = Vec3::new(at.x as f32 + 0.5, 64.5, 0.5);
            let position = target + Vec3::Z * 2.5;
            let camera = Transform::from_translation(position).looking_at(target, Vec3::Y);
            player.position = position;
            player.place_wait_ms = 0;
            let frame = DeckFrame::of(id, world.vehicles().get(id).unwrap());
            let input = PlayerFrameInput {
                inputs: [NetworkAction::RightClick].into(),
                camera,
                deck_frame: Some(frame),
                ..Default::default()
            };
            assert_eq!(aims_at_grid(&player, &world, &input), Some(frame));
            interact_on_grid(
                &mut player,
                &mut world,
                &input,
                frame,
                |player, grid, action| {
                    simulate_player_block_interactions(player, grid, action, CallerType::Server)
                },
            );
        }
        let grid = &world.vehicles().get(id).unwrap().grid;
        assert_eq!(grid.power_lines().iter().count(), 0);
        assert_eq!(player.inventory.inner[&0].nb, 4, "no spool taken");
    }

    /// The bug caught: a wire spool in the hand aboard spent every right click, whatever it
    /// aimed at: a breaker aboard could not be turned with it.
    #[test]
    fn a_wire_spool_held_aboard_still_turns_a_breaker() {
        use crate::world::power::is_open;
        let mut world = ChunkMap::default();
        let breaker = BlockData::new(BlockId::Breaker, BlockDirection::Front);
        let vehicle = Vehicle::from_blocks(
            [(IVec3::ZERO, breaker)],
            VehiclePose::at(Vec3::new(0.0, 64.0, 0.0)),
        );
        let id = VehicleId(1);
        world.vehicles_mut().insert(id, vehicle);
        // in front of its south face, looking at it
        let target = Vec3::new(0.5, 64.5, 0.5);
        let position = target + Vec3::Z * 2.5;
        let camera = Transform::from_translation(position).looking_at(target, Vec3::Y);
        let mut player = Player::new(1, "tester".to_string(), position, camera);
        player.inventory.inner.insert(
            0,
            ItemStack {
                item_id: ItemId::WireSpool,
                item_type: ItemId::WireSpool.get_default_type(),
                nb: 1,
            },
        );
        let frame = DeckFrame::of(id, world.vehicles().get(id).unwrap());
        let input = PlayerFrameInput {
            inputs: [NetworkAction::RightClick].into(),
            camera,
            deck_frame: Some(frame),
            ..Default::default()
        };
        interact_on_grid(
            &mut player,
            &mut world,
            &input,
            frame,
            |player, grid, action| {
                simulate_player_block_interactions(player, grid, action, CallerType::Server)
            },
        );
        let turned = world
            .vehicles()
            .get(id)
            .unwrap()
            .block(IVec3::ZERO)
            .copied();
        assert!(
            turned.is_some_and(|block| is_open(block.level)),
            "{turned:?}"
        );
    }

    /// The bug caught: a preview that shows a module elsewhere, or turned otherwise, than where the
    /// click puts it, or says that it has room where it is refused.
    #[test]
    fn a_module_goes_where_its_preview_shows_it_with_its_twin() {
        use crate::vehicles::parts::facing_block;
        let up = |id| facing_block(id, IVec3::Y);
        let hull = [
            (IVec3::ZERO, up(BlockId::ServiceSection)),
            (IVec3::Y * 3, up(BlockId::Capsule)),
        ];
        // under the hull, and against its side: there the mirror puts a twin
        let aims = [
            (
                BlockId::TankSection,
                Vec3::new(1.5, -0.5, 0.5),
                Vec3::NEG_Y,
                1,
            ),
            (BlockId::SolarWing, Vec3::new(2.9, 1.5, 0.5), Vec3::X, 2),
            (BlockId::SlimTank, Vec3::new(2.9, 1.5, 0.5), Vec3::X, 2),
        ];
        for (id, face, out, count) in aims {
            let mut world = ChunkMap::default();
            let ship = Vehicle::from_blocks(hull, VehiclePose::at(Vec3::new(0.0, 64.0, 0.0)));
            world.vehicles_mut().insert(VehicleId(1), ship);
            let before: Vec<IVec3> = blocks_of(&world);
            let target = Vec3::Y * 64.0 + face;
            let position = target + out * 3.5 + Vec3::Z * 0.1;
            let up = if out.y == 0.0 { Vec3::Y } else { Vec3::Z };
            let camera = Transform::from_translation(position).looking_at(target, up);
            let mut player = Player::new(1, "tester".to_string(), position, camera);
            player.game_mode = GameMode::Creative;
            let item_id = id.picked_item().expect("an item");
            let stack = ItemStack {
                item_id,
                item_type: item_id.get_default_type(),
                nb: 1,
            };
            player.inventory.inner.insert(0, stack);
            let frame = DeckFrame::of(VehicleId(1), world.vehicles().get(VehicleId(1)).unwrap());
            let input = PlayerFrameInput {
                inputs: [NetworkAction::RightClick, NetworkAction::Mirror].into(),
                camera,
                deck_frame: Some(frame),
                ..Default::default()
            };
            let shown = preview(&player, &world, &input).expect("a preview");
            assert_eq!(shown.on, Some(VehicleId(1)));
            assert_eq!(shown.cores.len(), count, "{id:?}");
            interact_on_grid(
                &mut player,
                &mut world,
                &input,
                frame,
                |player, grid, action| {
                    simulate_player_block_interactions(player, grid, action, CallerType::Server)
                },
            );
            let ship = world.vehicles().get(VehicleId(1)).unwrap();
            for (cell, block, fits) in shown.cores {
                let there = ship.block(cell).filter(|_| !before.contains(&cell));
                assert_eq!(there, fits.then_some(&block), "{id:?} at {cell}");
            }
        }
    }

    fn blocks_of(world: &ChunkMap) -> Vec<IVec3> {
        let ship = world.vehicles().get(VehicleId(1)).unwrap();
        ship.blocks().map(|(cell, _)| cell).collect()
    }
}
