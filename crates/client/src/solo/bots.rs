//! Compatibility layer for the removed bot players.

use bevy::prelude::*;
use shared::messages::PlayerId;

/// Bots are removed. No connected player may be treated as one: player ids are hashes and can
/// fall anywhere in the `u64` range.
pub fn is_bot(_id: PlayerId) -> bool {
    false
}

#[derive(Resource, Default)]
pub struct Bots;

impl Bots {
    pub fn habitants(&self) -> impl Iterator<Item = (PlayerId, ())> {
        std::iter::empty()
    }
}

pub fn bots_system() {}
