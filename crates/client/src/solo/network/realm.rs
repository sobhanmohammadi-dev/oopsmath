//! Single-player placeholder for the removed hosted-realm system.
use bevy::prelude::*;

#[derive(Resource, Default)]
pub struct RealmEvents;

impl RealmEvents {
    pub fn report(
        &self,
        _client: u64,
        _name: String,
        _report: rustcraft_protocol::api::ReportRequest,
    ) {
    }
}

#[derive(Resource, Default)]
pub struct RealmNotices;

pub fn announce_system() {}
pub fn realm_system() {}
