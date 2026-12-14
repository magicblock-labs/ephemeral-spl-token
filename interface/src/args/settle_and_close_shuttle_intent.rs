use wheels::{layout::Decodable as _, DataLayoutError};

use super::async_shuttle_close::{
    IndexedCloseArgs, IndexedCloseArgsView, IndexedStashCloseArgs, IndexedStashCloseArgsView,
};

pub enum SettleAndCloseShuttleIntentArgs<'a> {
    Indexed(IndexedCloseArgsView<'a>),
    Stash(IndexedStashCloseArgsView<'a>),
}

impl<'a> SettleAndCloseShuttleIntentArgs<'a> {
    /// Settlement always carries an escrow index, including close actions forwarded by ix 14.
    #[deny(unreachable_patterns, reason = "each settlement payload must have a distinct length")]
    pub fn decode(data: &'a [u8]) -> Result<Self, DataLayoutError> {
        match data.len() {
            IndexedCloseArgs::DATA_LEN => IndexedCloseArgs::decode(data).map(Self::Indexed),
            IndexedStashCloseArgs::DATA_LEN => IndexedStashCloseArgs::decode(data).map(Self::Stash),
            _ => Err(DataLayoutError::InvalidDataLength),
        }
    }
}
