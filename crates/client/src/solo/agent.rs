//! Compatibility layer for the removed agent bridge.

use bevy::math::{IVec3, Vec3};
use bevy::platform::collections::HashMap;
use bevy::prelude::*;
use shared::messages::PlayerId;
use shared::players::Player;
use shared::world::{ChunkMap, MobId, ServerMob};

use crate::solo::world::data::ServerWorldMap;

#[derive(Resource, Default)]
pub struct AgentBridge {
    pub hands: AgentHands,
}

#[derive(Default)]
pub struct AgentHands;

impl AgentHands {
    pub fn lend<'a, I>(
        &mut self,
        _inputs: I,
        _players: &HashMap<PlayerId, Player>,
        _chunks: &ChunkMap,
        _mobs: &HashMap<MobId, ServerMob>,
    ) where
        I: Iterator<Item = (PlayerId, &'a mut shared::messages::PlayerFrameInput)>,
    {
    }
}

impl AgentBridge {
    pub fn next_command(&mut self) -> Option<(u32, PlayerId, String, Option<IVec3>)> {
        None
    }

    pub fn answer_command(&mut self, _ticket: u32, _answer: Option<String>, _edits: bool) {}

    pub fn take_located(&mut self, _client: ClientId, _content: &str) -> bool {
        false
    }
}

use bevy_renet::renet::ClientId;

pub fn stand_at(_map: &mut ServerWorldMap, _player: PlayerId, _pose: IVec3) -> Option<Vec3> {
    None
}

pub fn stand_back(_map: &mut ServerWorldMap, _player: PlayerId, _pose: IVec3, _was: Vec3) {}

pub fn pilot_frames_system() {}
pub fn body_news_system() {}
pub fn agent_switch_system() {}
pub fn claude_system() {}
pub fn agent_requests_system() {}
pub fn agent_replies_system() {}

pub mod invent {
    use std::path::Path;

    pub fn pack_textures(_path: &Path) -> Vec<shared::claude::PackTexture> {
        Vec::new()
    }
}
