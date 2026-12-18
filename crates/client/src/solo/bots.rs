//! Compatibility layer for the removed bot players.

use bevy::prelude::*;
use shared::messages::PlayerId;

pub const BOT_IDS: PlayerId = 0xB07B_0700_0000_0000;

pub fn is_bot(id: PlayerId) -> bool {
    id >= BOT_IDS
}

#[derive(Resource, Default)]
pub struct Bots;

impl Bots {
    pub fn habitants(&self) -> impl Iterator<Item = (PlayerId, ())> {
        std::iter::empty()
    }
}

pub fn bots_system() {}
