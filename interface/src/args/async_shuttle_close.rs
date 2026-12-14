use solana_address::Address;
use wheels::{layout::Decodable as _, variable_offset_layout, DataLayoutError};

#[variable_offset_layout(buffer_offset = any)]
pub struct IndexedCloseArgs {
    pub escrow_index: u8,
}

#[variable_offset_layout(buffer_offset = any)]
pub struct SponsoredCloseArgs {
    pub validator: Address,
}

#[variable_offset_layout(buffer_offset = any)]
pub struct IndexedStashCloseArgs {
    pub escrow_index: u8,
    pub user: Address,
    pub stash_bump: u8,
}

/// A queued transfer carries the stash user and bump without the close escrow index.
#[variable_offset_layout(buffer_offset = any)]
#[derive(Clone, Copy)]
pub struct CloseStashArgs {
    pub user: Address,
    pub stash_bump: u8,
}

static_assertions::const_assert_eq!(CloseStashArgs::DATA_LEN, 33);

pub enum AsyncShuttleCloseArgs<'a> {
    Plain,
    Indexed(IndexedCloseArgsView<'a>),
    Sponsored(SponsoredCloseArgsView<'a>),
    Stash(IndexedStashCloseArgsView<'a>),
}

impl<'a> AsyncShuttleCloseArgs<'a> {
    /// The payload length selects the close format after the instruction discriminator.
    // If two layouts share a DATA_LEN, the first match arm would decode both.
    // Treat the unreachable arm as a build error to catch that collision.
    #[deny(
        unreachable_patterns,
        reason = "each payload length must select exactly one close format"
    )]
    pub fn decode(data: &'a [u8]) -> Result<Self, DataLayoutError> {
        match data.len() {
            0 => Ok(Self::Plain),
            IndexedCloseArgs::DATA_LEN => IndexedCloseArgs::decode(data).map(Self::Indexed),
            SponsoredCloseArgs::DATA_LEN => SponsoredCloseArgs::decode(data).map(Self::Sponsored),
            IndexedStashCloseArgs::DATA_LEN => IndexedStashCloseArgs::decode(data).map(Self::Stash),
            _ => Err(DataLayoutError::InvalidDataLength),
        }
    }
}
