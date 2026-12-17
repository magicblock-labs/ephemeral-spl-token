use wheels::variable_offset_layout;

#[variable_offset_layout(buffer_offset = any)]
pub struct CloseLamportsPdaIntentArgs {
    pub escrow_index: u8,
    pub salt: [u8; 32],
}
