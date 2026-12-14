use alloc::vec::Vec;

use solana_address::Address;
use wheels::variable_offset_layout;

pub use super::async_shuttle_close::{CloseStashArgs, CloseStashArgsView};

#[variable_offset_layout(buffer_offset = any)]
pub struct AsyncQueuedPrivateTransferArgs {
    pub shuttle_id: u32,
    pub amount: u64,
    pub exact_out: bool,
    pub encrypted_destination: [u8; 80],
    pub validator: Option<Address>,
    #[flexible = 1]
    pub encrypted_data_suffix: Vec<u8>,
}
