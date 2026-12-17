use wheels::variable_offset_layout;

#[variable_offset_layout(buffer_offset = any)]
pub struct RefundOnFailureArgs {
    pub amount: u64,
    /// Remaining retry attempts. Zero ends the refund attempts.
    pub retries_left: u8,
}
