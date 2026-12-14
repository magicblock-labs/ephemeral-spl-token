use wheels::variable_offset_layout;

#[variable_offset_layout(buffer_offset = any)]
pub struct MarkTransferQueueRefillPendingArgs {
    pub escrow_index: u8,
}
