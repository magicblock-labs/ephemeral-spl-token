use wheels::variable_offset_layout;

#[variable_offset_layout(buffer_offset = any)]
pub struct TransferCallbackArgs {
    pub amount: u64,
    pub group_id: u32,
    pub flag: u8,
}
