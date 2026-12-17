use solana_address::Address;
use wheels::variable_offset_layout;

#[variable_offset_layout(buffer_offset = any, option = implicit)]
pub struct AsyncShuttleWithdrawWithFeeArgs {
    pub shuttle_id: u32,
    pub amount: u64,
    pub validator: Option<Address>,
    pub fee: u64,
}

static_assertions::const_assert!(matches!(AsyncShuttleWithdrawWithFeeArgs::DATA_LENS, [20, 52]));
