//! The world-space overlays of practice mode: the marks of the Break Access Tool and of the Put
//! Access Tool, drawn as boxes in the colours of the tools while one of them is held, and the
//! barriers, invisible blocks that show only while the player holds a barrier block in hand.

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

pub fn access_plugin(app: &mut App) {
    app.add_systems(
        Update,
        draw_access_and_barriers.run_if(in_state(GameState::Game)),
    );
}

/// Draws the boxes of the access marks near the player while it holds an access tool, and the
/// boxes of the barriers near it while it holds a barrier block.
fn draw_access_and_barriers(
    world_map: Res<ClientWorldMap>,
    players: Query<(&Player, &Transform), With<CurrentPlayerMarker>>,
    mut gizmos: Gizmos,
) {
    let Ok((player, transform)) = players.single() else {
        return;
    };
    let Some(stack) = player.inventory.inner.get(&player.hotbar_slot) else {
        return;
    };
    let held = stack.item_id;
    let origin = transform.translation.floor().as_ivec3();
    if matches!(held, ItemId::BreakAccessTool | ItemId::PutAccessTool) {
        let access = world_map.blocks.access();
        for &cell in &access.breakable {
            if (cell - origin)
                .abs()
                .cmple(IVec3::splat(ACCESS_REACH))
                .all()
            {
                gizmos.cube(
                    Transform::from_translation(cell.as_vec3() + Vec3::splat(0.5))
                        .with_scale(Vec3::splat(0.97)),
                    BREAK_COLOR,
                );
            }
        }
        for &cell in &access.placeable {
            if (cell - origin)
                .abs()
                .cmple(IVec3::splat(ACCESS_REACH))
                .all()
            {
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
