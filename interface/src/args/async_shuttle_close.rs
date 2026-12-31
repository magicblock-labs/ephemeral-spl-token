use solana_address::Address;
use wheels::enum_layout;
#[allow(unused_imports)]
use wheels::fixed_offset_layout;

#[enum_layout(buffer_offset = any, discriminator = len)]
pub enum AsyncShuttleCloseArgs {
    Plain,

    #[fixed_offset_layout]
    Indexed {
        escrow_index: u8,
    },

    #[fixed_offset_layout]
    Sponsored {
        validator: Address,
    },

    #[fixed_offset_layout]
    Stash {
        escrow_index: u8,
        user: Address,
        stash_bump: u8,
    },
}
