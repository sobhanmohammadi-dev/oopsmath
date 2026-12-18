//! Single-player placeholder: there is no destination server to transfer to.
use bevy::prelude::*;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TransferRefused {
    NoToken,
}

#[derive(Resource, Debug, Default)]
pub struct PendingTransfers;

impl PendingTransfers {
    pub fn with_tokens() -> Self {
        Self
    }
    pub fn push(
        &mut self,
        _client: u64,
        _address: impl Into<String>,
        _token: Option<Vec<u8>>,
    ) -> Result<(), TransferRefused> {
        Err(TransferRefused::NoToken)
    }
}

pub fn send_transfers_system() {}
