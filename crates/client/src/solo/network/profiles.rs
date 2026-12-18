//! Single-player placeholder: no profile lookups are sent to a hub.
use bevy::prelude::*;

#[derive(Resource, Default)]
pub struct ProfileLookups;

pub fn finish_lookups_system() {}

impl ProfileLookups {
    pub fn start<A, B, C, D>(&mut self, _hub: A, _who: B, _admin: C, _name: D) {}
}
