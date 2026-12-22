//! The world-space overlays of practice mode: the marks of the Break Access Tool and of the Put
//! Access Tool, shown as a slight red tint on the blocks that can be broken and a slight green
//! tint on the blocks that can hold a placed block, so a player always sees where to act. The
//! boxes of the tools show while one of them is held. The barriers are invisible blocks that
//! show only while the player holds a barrier block in hand.

use std::collections::HashMap;

use bevy::prelude::*;
use shared::players::Player;
use shared::world::{BlockId, ItemId};

use crate::player::CurrentPlayerMarker;
use crate::state::GameState;
use crate::world::ClientWorldMap;

/// How far around the player the marks of the access tools are drawn, in blocks.
const ACCESS_REACH: i32 = 24;
/// How far around the player the barriers are shown while holding one, in blocks.
const BARRIER_REACH: i32 = 10;
const BREAK_COLOR: Color = Color::srgb(0.95, 0.32, 0.24);
const PUT_COLOR: Color = Color::srgb(0.3, 0.82, 0.4);
const BARRIER_COLOR: Color = Color::srgb(0.3, 0.85, 1.0);
/// The faint tints over the marked cells: red for breakable blocks, green for put cells.
const BREAK_TINT: Color = Color::srgba(1.0, 0.22, 0.18, 0.24);
const PUT_TINT: Color = Color::srgba(0.18, 0.95, 0.35, 0.22);

/// An overlay cube over a marked cell of practice mode.
#[derive(Component)]
struct AccessTint;

/// The cube and the two materials of the tint overlay, made once.
#[derive(Default)]
struct TintAssets {
    mesh: Option<Handle<Mesh>>,
    break_material: Option<Handle<StandardMaterial>>,
    put_material: Option<Handle<StandardMaterial>>,
}

pub fn access_plugin(app: &mut App) {
    app.add_systems(
        Update,
        draw_access_and_barriers.run_if(in_state(GameState::Game)),
    );
}

/// Draws the boxes of the access marks near the player while it holds an access tool, the
/// tints of the marked cells, and the boxes of the barriers near it while it holds a barrier
/// block.
#[allow(clippy::too_many_arguments)]
fn draw_access_and_barriers(
    world_map: Res<ClientWorldMap>,
    players: Query<(&Player, &Transform), With<CurrentPlayerMarker>>,
    mut gizmos: Gizmos,
    mut commands: Commands,
    (mut meshes, mut materials): (
        Option<ResMut<Assets<Mesh>>>,
        Option<ResMut<Assets<StandardMaterial>>>,
    ),
    mut assets: Local<TintAssets>,
    mut tints: Local<HashMap<(IVec3, u8), Entity>>,
    tinted: Query<(), With<AccessTint>>,
) {
    let Ok((player, transform)) = players.single() else {
        return;
    };
    let origin = transform.translation.floor().as_ivec3();
    if assets.mesh.is_none() {
        if let (Some(meshes), Some(materials)) = (meshes.as_mut(), materials.as_mut()) {
            assets.mesh = Some(meshes.add(Cuboid::new(1.006, 1.006, 1.006)));
            let tint = |base_color| StandardMaterial {
                base_color,
                alpha_mode: AlphaMode::Blend,
                unlit: true,
                cull_mode: None,
                ..default()
            };
            assets.break_material = Some(materials.add(tint(BREAK_TINT)));
            assets.put_material = Some(materials.add(tint(PUT_TINT)));
        }
    }
    // The faint tint of every marked cell near the player: red where a block can be broken,
    // green where a block can be put. A break mark over an empty cell shows nothing.
    if let (Some(mesh), Some(break_material), Some(put_material)) = (
        assets.mesh.clone(),
        assets.break_material.clone(),
        assets.put_material.clone(),
    ) {
        let reach = IVec3::splat(ACCESS_REACH);
        let near = |cell: IVec3| (cell - origin).abs().cmple(reach).all();
        let mut wanted: HashMap<(IVec3, u8), Handle<StandardMaterial>> = HashMap::new();
        let access = world_map.blocks.access();
        for &cell in &access.breakable {
            if near(cell) && world_map.blocks.get_block(cell).is_some() {
                wanted.insert((cell, 0), break_material.clone());
            }
        }
        for &cell in &access.placeable {
            if near(cell) {
                wanted.insert((cell, 1), put_material.clone());
            }
        }
        tints.retain(|key, entity| {
            let keep = wanted.contains_key(key) && tinted.get(*entity).is_ok();
            if !keep {
                commands.entity(*entity).despawn();
            }
            keep
        });
        for (key, material) in wanted {
            if tints.contains_key(&key) {
                continue;
            }
            let (cell, _) = key;
            let entity = commands
                .spawn((
                    AccessTint,
                    Mesh3d(mesh.clone()),
                    MeshMaterial3d(material),
                    Transform::from_translation(cell.as_vec3() + Vec3::splat(0.5)),
                    DespawnOnExit(GameState::Game),
                ))
                .id();
            tints.insert(key, entity);
        }
    }

    let Some(stack) = player.inventory.inner.get(&player.hotbar_slot) else {
        return;
    };
    let held = stack.item_id;
    if matches!(held, ItemId::BreakAccessTool | ItemId::PutAccessTool) {
        let reach = IVec3::splat(ACCESS_REACH);
        let access = world_map.blocks.access();
        for &cell in &access.breakable {
            if (cell - origin).abs().cmple(reach).all() {
                gizmos.cube(
                    Transform::from_translation(cell.as_vec3() + Vec3::splat(0.5))
                        .with_scale(Vec3::splat(0.97)),
                    BREAK_COLOR,
                );
            }
        }
        for &cell in &access.placeable {
            if (cell - origin).abs().cmple(reach).all() {
                gizmos.cube(
                    Transform::from_translation(cell.as_vec3() + Vec3::splat(0.5))
                        .with_scale(Vec3::splat(0.97)),
                    PUT_COLOR,
                );
            }
        }
    }
    if held == ItemId::Barrier {
        let reach = IVec3::splat(BARRIER_REACH);
        for dx in -BARRIER_REACH..=BARRIER_REACH {
            for dy in -BARRIER_REACH..=BARRIER_REACH {
                for dz in -BARRIER_REACH..=BARRIER_REACH {
                    let cell = origin + IVec3::new(dx, dy, dz);
                    if (cell - origin).abs().cmpgt(reach).any() {
                        continue;
                    }
                    let is_barrier = world_map
                        .blocks
                        .get_block(cell)
                        .is_some_and(|block| block.id == BlockId::Barrier);
                    if is_barrier {
                        gizmos.cube(
                            Transform::from_translation(cell.as_vec3() + Vec3::splat(0.5)),
                            BARRIER_COLOR,
                        );
                    }
                }
            }
        }
    }
}
