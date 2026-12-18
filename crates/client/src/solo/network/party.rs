//! Single-player placeholder for the removed party/Game Night system.
use bevy::prelude::*;
use uuid::Uuid;

pub const CROWN: &str = "\u{265B}";
pub const POLL_EVERY: std::time::Duration = std::time::Duration::from_secs(2);

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct NightStage;

impl NightStage {
    pub fn shows_standings(&self) -> bool {
        false
    }
}

#[derive(Resource, Default)]
pub struct Parties;

impl Parties {
    pub fn crowned(&self, _account: Uuid) -> bool {
        false
    }
    pub fn night_stage(&self, _account: Uuid) -> Option<NightStage> {
        None
    }
    pub fn command(
        &self,
        _client: u64,
        _account: Uuid,
        _command: rustcraft_protocol::api::PartyCommand,
    ) {
    }
    pub fn profile(&self, _client: u64, _account: Uuid, _card: bool) {}
    pub fn workshop(
        &self,
        _client: u64,
        _account: Uuid,
        _action: rustcraft_protocol::api::WorkshopAction,
    ) {
    }
}

pub fn party_system() {}
