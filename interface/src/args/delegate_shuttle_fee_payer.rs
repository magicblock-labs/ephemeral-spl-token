use solana_address::Address;
use wheels::variable_offset_layout;

#[variable_offset_layout(buffer_offset = any)]
pub struct DelegateShuttleFeePayerArgs {
    pub validator: Address,
}
