//! What goes on across the edges of the sheets of a round world (`shared::world::globe`) is what
//! goes on in the middle of one.

use std::collections::HashSet;

use bevy::math::{IVec2, IVec3, Vec3, Vec3Swizzles};
use shared::players::Player;
use shared::world::power::PowerSim;
use shared::world::signal::{SignalContext, SignalSim};
use shared::world::{
    BlockData, BlockDirection, BlockId, Chunk, ChunkMap, ChunkReach, MobKind, ServerMob, Sheets,
};
use shared::CHUNK_SIZE;

use super::broadcast_world::{active_chunks, world_messages_around};
use super::data::{SentChunks, ServerWorldMap};

/// A small round world: its first sheet goes from -64 to 63 along x and z.
pub(crate) const SHEETS: Sheets = Sheets {
    side: 128,
    pitch: 384,
    middle: IVec2::ZERO,
    sea: 63,
    bottom: -64,
    top: 1000,
    corner: 4.0,
};

/// The height of the ground of `round_land`: its first cell of air.
pub(crate) const GROUND: i32 = 65;

/// The land of `SHEETS`, all of it loaded, flat, of stone under `GROUND`.
pub(crate) fn round_land() -> ChunkMap {
    let mut chunks = ChunkMap::default();
    chunks.set_earth(Some(SHEETS));
    let stone = BlockData::new(BlockId::Stone, BlockDirection::Front);
    for face in 0..6 {
        let low = (SHEETS.centre(face) - SHEETS.half()) / CHUNK_SIZE;
        let wide = SHEETS.side / CHUNK_SIZE;
        for x in low.x..low.x + wide {
            for z in low.y..low.y + wide {
                for y in 2..8 {
                    chunks.insert_chunk(IVec3::new(x, y, z), Chunk::default());
                }
                for cell in 0..CHUNK_SIZE * CHUNK_SIZE {
                    let at = IVec3::new(cell % CHUNK_SIZE, 0, cell / CHUNK_SIZE);
                    let corner = IVec3::new(x, 0, z) * CHUNK_SIZE;
                    chunks.set_block(corner + at + IVec3::Y * (GROUND - 1), stone);
                }
            }
        }
    }
    chunks.take_changed_blocks();
    chunks
}

/// Past each edge of the first sheet, away from its corners: a cell of the ground just within,
/// and the way out.
pub(crate) fn edges() -> [(IVec3, IVec3); 4] {
    [IVec3::X, IVec3::NEG_X, IVec3::Z, IVec3::NEG_Z].map(|out| {
        let along = IVec3::new(out.z, 0, out.x) * 9;
        let half = SHEETS.half();
        // the cells go from -half to half - 1
        let last = out * half - out.max(IVec3::ZERO);
        (last + along + IVec3::Y * GROUND, out)
    })
}

/// The middle of the bottom of `cell`.
pub(crate) fn foot(cell: IVec3) -> Vec3 {
    cell.as_vec3() + Vec3::new(0.5, 0.0, 0.5)
}

fn player_at(id: u64, position: Vec3) -> Player {
    Player::new(id, format!("Player{id}"), position, Default::default())
}

#[test]
fn a_client_by_an_edge_is_sent_the_chunks_over_it_once_each() {
    let chunks = round_land();
    let span = SHEETS.side / CHUNK_SIZE;
    for (cell, out) in edges() {
        for distance in [2, 5, 3 * span] {
            let player = player_at(1, foot(cell));
            let asked: Vec<IVec3> = active_chunks([(&1, &player)], |_| distance, &chunks).collect();
            let unique: HashSet<IVec3> = asked.iter().copied().collect();
            assert_eq!(unique.len(), asked.len(), "asked for twice");
            let in_heights = |chunk: &&IVec3| chunk.y * CHUNK_SIZE >= SHEETS.bottom;
            for chunk in asked.iter().filter(in_heights) {
                let middle = (chunk.as_vec3() + 0.5) * CHUNK_SIZE as f32;
                assert_eq!(
                    SHEETS.seam(middle.x, middle.z),
                    None,
                    "{chunk}: in no sheet"
                );
            }
            let reach = ChunkReach::of_player(&player, distance, &chunks);
            let mut sent = SentChunks::default();
            let mut received = HashSet::new();
            for _ in 0..1000 {
                let (unloads, _, new) = world_messages_around(&chunks, &[], &reach, &mut sent);
                assert!(unloads.is_empty());
                if new.is_empty() {
                    break;
                }
                for chunk in new.into_keys() {
                    assert!(received.insert(chunk), "{chunk} sent twice");
                }
            }
            let next = chunks
                .place_of(cell + out)
                .div_euclid(IVec3::splat(CHUNK_SIZE));
            assert!(received.contains(&next));
            let held: HashSet<IVec3> = chunks
                .chunk_positions()
                .filter(|chunk| unique.contains(chunk))
                .collect();
            assert_eq!(received, held);
            // over the edge, the chunks around are the same ones, far from a corner: none is
            // taken back
            let over = player_at(1, chunks.globes().point(foot(cell + out)));
            if distance < span / 2 {
                let reach = ChunkReach::of_player(&over, distance, &chunks);
                let (unloads, _, _) = world_messages_around(&chunks, &[], &reach, &mut sent);
                assert_eq!(unloads, Vec::new());
            }
        }
    }
}

#[test]
fn the_server_keeps_the_chunks_over_an_edge_of_its_players() {
    for (cell, out) in edges() {
        let mut map = ServerWorldMap {
            chunks: round_land(),
            ..Default::default()
        };
        map.players.insert(1, player_at(1, foot(cell)));
        super::unload::unload_far_chunks(&mut map);
        assert!(map
            .chunks
            .is_chunk_loaded((cell + out * 30).div_euclid(IVec3::splat(CHUNK_SIZE))));
        let far = IVec3::Y * GROUND - out * SHEETS.half();
        assert!(!map
            .chunks
            .is_chunk_loaded(far.div_euclid(IVec3::splat(CHUNK_SIZE))));
    }
}

#[test]
fn a_client_is_told_of_the_mobs_over_an_edge_and_they_are_awake() {
    let chunks = round_land();
    for (cell, out) in edges() {
        let at = chunks.globes().point(foot(cell + out * 20));
        let mobs = [(7, ServerMob::new(MobKind::Sheep, at))]
            .into_iter()
            .collect();
        let mut map = ServerWorldMap {
            chunks: chunks.clone(),
            mobs,
            ..Default::default()
        };
        map.players.insert(1, player_at(1, foot(cell)));
        map.render_distances.set(1, 4, 64);
        let distance = map.render_distances.get(1);
        let reach = ChunkReach::of_player(&map.players[&1], distance, &map.chunks);
        assert_eq!(super::broadcast_world::mobs_in_view(&reach, &map.mobs), [7]);
        crate::solo::mob::sleep::wake(&mut map, true);
        assert_eq!(map.awake_mobs.count(&map.mobs), 1);
        assert!(at.xz().abs().max_element() > 100.0, "on another sheet");
    }
}

/// `block` at `at`, which may be past an edge.
fn put(chunks: &mut ChunkMap, at: IVec3, block: BlockId) {
    chunks.set_block(at, BlockData::new(block, BlockDirection::Front));
}

#[test]
fn water_spreads_over_an_edge_as_on_flat_land() {
    for (cell, out) in edges() {
        let mut chunks = round_land();
        let mut flow = super::flow::LiquidFlow::default();
        put(&mut chunks, cell, BlockId::Water);
        for _ in 0..400 {
            flow.tick(&mut chunks);
            chunks.take_changed_blocks();
        }
        let side = IVec3::new(out.z, 0, out.x);
        let wet = |chunks: &ChunkMap, at: IVec3| chunks.get_block(at).map(|b| (b.id, b.level));
        for far in 1..9 {
            for aside in -3..=3 {
                let (over, within) = (
                    cell + out * far + side * aside,
                    cell - out * far + side * aside,
                );
                assert_eq!(
                    wet(&chunks, over),
                    wet(&chunks, within),
                    "{far} blocks away"
                );
            }
        }
        assert!(wet(&chunks, cell + out * 3).is_some(), "it went nowhere");
        // the source gone, all of it dries
        chunks.remove_block(cell);
        for _ in 0..2000 {
            flow.tick(&mut chunks);
            chunks.take_changed_blocks();
        }
        assert!(
            (0..9).all(|far| wet(&chunks, cell + out * far).is_none()),
            "left behind"
        );
    }
}

#[test]
fn a_lever_lights_a_lamp_over_an_edge() {
    for (cell, out) in edges() {
        let mut chunks = round_land();
        let mut sim = SignalSim::default();
        let lever = cell - out * 2;
        let lamp = cell + out * 3;
        put(&mut chunks, lever, BlockId::Lever);
        for along in -1..3 {
            put(&mut chunks, cell + out * along, BlockId::CopperWire);
        }
        put(&mut chunks, lamp, BlockId::SignalLamp);
        for on in [1, 0] {
            let lever_now = *chunks.get_block(lever).unwrap();
            chunks.set_block(
                lever,
                BlockData {
                    level: on,
                    ..lever_now
                },
            );
            for _ in 0..20 {
                for changed in chunks.take_changed_blocks() {
                    sim.notify(&chunks, changed);
                }
                sim.step(&mut chunks, &SignalContext::default());
            }
            let lit = chunks.get_block(lamp).unwrap().id == BlockId::LitSignalLamp;
            assert_eq!(lit, on == 1);
        }
    }
}

#[test]
fn the_cables_on_both_sides_of_an_edge_are_one_network() {
    for (cell, out) in edges() {
        let mut chunks = round_land();
        let mut sim = PowerSim::default();
        for along in -2..3 {
            put(&mut chunks, cell + out * along, BlockId::PowerCable);
        }
        let rebuilt = |sim: &mut PowerSim, chunks: &mut ChunkMap| {
            for changed in chunks.take_changed_blocks() {
                sim.notify(chunks, changed);
            }
            while sim.pending() > 0 {
                sim.rebuild(chunks);
            }
        };
        rebuilt(&mut sim, &mut chunks);
        let net = |sim: &PowerSim, at: IVec3| sim.net_of(chunks.place_of(at));
        assert!(net(&sim, cell).is_some());
        assert_eq!(net(&sim, cell - out * 2), net(&sim, cell + out * 2));
        assert_eq!(sim.nets().count(), 1);
        let mut chunks = chunks.clone();
        chunks.remove_block(cell + out);
        rebuilt(&mut sim, &mut chunks);
        let net = |at: IVec3| sim.net_of(chunks.place_of(at));
        assert_ne!(net(cell), net(cell + out * 2), "cut, it is two");
    }
}

#[test]
fn a_room_over_an_edge_is_sealed_and_holds_each_cell_once() {
    for (cell, out) in edges() {
        let mut chunks = round_land();
        let side = IVec3::new(out.z, 0, out.x);
        let (mut inside, mut walls) = (0, Vec::new());
        for along in -3..=3 {
            for aside in -2..=2i32 {
                for high in 0..=3 {
                    let at = cell + out * along + side * aside + IVec3::Y * high;
                    if [-3, 3].contains(&along) || aside.abs() == 2 || high == 3 {
                        put(&mut chunks, at, BlockId::Stone);
                        walls.push(at);
                    } else {
                        inside += 1;
                    }
                }
            }
        }
        for start in [cell, cell + out * 2] {
            let room = shared::world::rooms::fill(&chunks, start);
            assert!(room.sealed);
            let cells: HashSet<IVec3> = room.cells.iter().copied().collect();
            assert_eq!((cells.len(), room.cells.len()), (inside, inside));
            assert!(cells.iter().all(|at| chunks.place_of(*at) == *at));
        }
        chunks.remove_block(cell + out * 3 + IVec3::Y);
        assert!(!shared::world::rooms::fill(&chunks, cell).sealed);
    }
}

#[test]
fn two_chests_side_by_side_over_an_edge_are_one_large_chest() {
    for (cell, out) in edges() {
        let mut chunks = round_land();
        let facing = if out.x != 0 {
            BlockDirection::Front
        } else {
            BlockDirection::Right
        };
        let (near, far) = (cell, cell + out);
        chunks.set_block(near, BlockData::new(BlockId::Chest, facing));
        chunks.set_block(far, BlockData::new(BlockId::Chest, facing));
        shared::world::join_placed_chest(&mut chunks, far);
        let halves = |at: IVec3| {
            let (first, second) = shared::world::large_chest(&chunks, at).expect("not joined");
            (chunks.place_of(first), chunks.place_of(second))
        };
        // the same two halves in the same order, whichever side it is opened from
        assert_eq!(halves(near), halves(far));
        assert_eq!(halves(near), halves(chunks.place_of(far)));
        assert_ne!(halves(near).0, halves(near).1);
    }
}

#[test]
fn a_seat_and_a_bed_over_an_edge_turn_with_who_is_in_them_once() {
    use shared::messages::PlayerFrameInput;
    use shared::players::{movement::simulate_player_movement, sitting::Seat, sleeping::Rest};
    for (cell, out) in edges() {
        let chunks = round_land();
        for lying in [false, true] {
            let mut player = player_at(1, foot(cell + out));
            let ahead = out.as_vec3();
            if lying {
                player.sleeping = Some(Rest {
                    foot: cell + out,
                    head: cell + out * 2,
                    direction: BlockDirection::Front,
                    slept_ms: 0,
                });
            } else {
                player.sitting = Some(Seat {
                    at: cell + out,
                    heading: ahead.x.atan2(ahead.z),
                });
            }
            let mut crossings = 0;
            for _ in 0..5 {
                let input = PlayerFrameInput {
                    delta_ms: 16,
                    camera: player.camera_transform,
                    ..Default::default()
                };
                let outcome = simulate_player_movement(&mut player, &chunks, &input);
                crossings += u32::from(outcome.crossed.is_some());
            }
            assert!(crossings <= 1, "turned about {crossings} times");
            let held = (player.sleeping.map(|rest| rest.foot)).or(player.sitting.map(|s| s.at));
            if let Some(at) = held {
                assert_eq!(at, chunks.place_of(cell + out));
            }
            assert_eq!(chunks.globes().seam_at(player.position), None);
        }
    }
}

#[test]
fn a_portal_shot_over_an_edge_stands_on_the_wall_aimed_at() {
    use shared::world::{fit_portal, FaceDirection, PortalColor, Portals};
    for (cell, out) in edges() {
        let mut chunks = round_land();
        let side = IVec3::new(out.z, 0, out.x);
        let wall = cell + out * 4;
        for aside in -2..=2 {
            for high in 0..4 {
                put(
                    &mut chunks,
                    wall + side * aside + IVec3::Y * high,
                    BlockId::Stone,
                );
            }
        }
        let aimed = wall + IVec3::Y;
        let hit = aimed.as_vec3() + 0.5 - out.as_vec3() * 0.5;
        let portal = fit_portal(
            &chunks,
            &Portals::default(),
            1,
            PortalColor::Blue,
            aimed,
            FaceDirection::toward(-out).unwrap(),
            hit,
            out.as_vec3(),
        )
        .expect("no room for it");
        assert!(portal.cells().all(|at| chunks.place_of(at) == at));
        assert!(portal.cells().any(|at| at == chunks.place_of(aimed)));
        assert!(portal
            .front_cells()
            .any(|at| at == chunks.place_of(aimed - out)));
    }
}

#[test]
fn no_cable_is_strung_over_an_edge() {
    use shared::world::{power::lines, zipline};
    for (cell, out) in edges() {
        let mut chunks = round_land();
        let (near, over) = (cell - out * 4, chunks.place_of(cell + out * 4));
        for (id, strung) in [(BlockId::PowerPole, true), (BlockId::ZiplinePost, false)] {
            put(&mut chunks, near, id);
            put(&mut chunks, over, id);
            let refused = if strung {
                lines::may_link(&chunks, near, over).is_err()
            } else {
                zipline::may_link(&chunks, near, over).is_err()
            };
            assert!(refused);
        }
    }
}

#[test]
fn two_players_on_both_sides_of_an_edge_see_each_other_move() {
    use super::player_states::broadcast_player_states_system;
    use bevy::prelude::{App, Update};
    use bevy_renet::RenetServer;
    use shared::messages::ServerToClientMessage;
    for (cell, out) in edges() {
        let chunks = round_land();
        let over = chunks.globes().point(foot(cell + out * 6));
        let mut server = RenetServer::new(shared::get_shared_renet_config());
        let mut clients = [1, 2].map(|id| (id, server.new_local_client(id)));
        let mut world_map = ServerWorldMap {
            chunks,
            ..Default::default()
        };
        for (id, at) in [(1, foot(cell - out * 6)), (2, over)] {
            world_map.players.insert(id, player_at(id, at));
        }
        let mut app = App::new();
        app.insert_resource(server)
            .insert_resource(world_map)
            .add_systems(Update, broadcast_player_states_system);
        app.update();
        for (id, client) in &mut clients {
            let sees = super::weather::tests::received(&mut app, *id, client)
                .into_iter()
                .any(|message| match message {
                    ServerToClientMessage::PlayerSnapshot(snapshot) => !snapshot.others.is_empty(),
                    _ => false,
                });
            assert!(sees, "player {id} sees no one");
        }
    }
}
