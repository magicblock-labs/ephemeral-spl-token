use bytemuck::{Pod, Zeroable};
use pinocchio::{error::ProgramError, AccountView, ProgramResult};
use solana_signature::Signature;

use crate::require_eq;

pub struct GroupReceipt<'a> {
    header: &'a mut GroupReceiptHeader,
    items_data: &'a mut [u8],
}

impl<'a> GroupReceipt<'a> {
    pub fn new(info: &'a AccountView) -> Result<Self, ProgramError> {
        Ok(unsafe { Self::from_data_mut(info.borrow_unchecked_mut())? })
    }

    /// Returns `true` if all transfers are completed
    pub fn all_transfer_completed(&self) -> bool {
        self.items_len() == self.splits() as usize
    }

    /// Returns `true` if every transfer was either delivered or refunded
    pub fn is_settled(&self) -> bool {
        self.all_transfer_completed()
            && self
                .items()
                .is_ok_and(|items| items.iter().all(|item| item.ok() || item.refunded()))
    }

    /// Sets the deposited amount that the group's transfers add up to
    pub fn set_amount(&mut self, amount: u64) {
        self.header.pending_amount = amount.to_le_bytes();
    }

    /// Creates a view on initialized `GroupReceipt`
    ///
    /// # Safety
    /// Should be called only on correctly initialized slice
    pub unsafe fn from_data_mut(data: &'a mut [u8]) -> Result<Self, ProgramError> {
        let (header_data, items_data) = data
            .split_at_mut_checked(GroupReceiptHeader::SIZE)
            .ok_or(ProgramError::InvalidAccountData)?;

        // Parse header
        let header = GroupReceiptHeader::from_data_mut(header_data)?;

        Ok(Self { header, items_data })
    }

    /// Calculates required size in bytes for given number of `items`
    pub fn required_size(items: usize) -> usize {
        GroupReceiptHeader::SIZE + TransferReceipt::SIZE * items
    }

    /// Returns slice of completed transfer's receipts
    pub fn items(&self) -> Result<&[TransferReceipt], ProgramError> {
        let initialized_items_bytes = self.initialized_items_bytes();
        bytemuck::try_cast_slice(&self.items_data[..initialized_items_bytes])
            .map_err(|_| ProgramError::InvalidAccountData)
    }

    /// Returns number of completed transfer, i.e current items
    /// `transfer_completed` in sync with items in `GroupReceipt`
    #[inline(always)]
    pub fn items_len(&self) -> usize {
        self.header.transfers_completed as usize
    }

    /// Records transfer, adding item and updating state accordingly
    /// `Err(item)` - if capacity or the deposited amount is exceeded
    pub fn record_transfer(&mut self, item: TransferReceipt) -> Result<(), TransferReceipt> {
        let length = self.header.transfers_completed as usize;
        let capacity = self.splits() as usize;
        if length >= capacity {
            return Err(item);
        }
        let Some(pending_amount) = u64::from_le_bytes(self.header.pending_amount).checked_sub(item.amount) else {
            return Err(item);
        };
        self.set_amount(pending_amount);

        let item_start = self.initialized_items_bytes();
        let item_range = item_start..item_start + TransferReceipt::SIZE;
        self.items_data[item_range].copy_from_slice(bytemuck::bytes_of(&item));
        self.header.transfers_completed += 1;

        Ok(())
    }

    /// Records the outcome of a refund attempt for a failed transfer.
    /// Fails if no failed transfer awaits a refund with this amount and `retries_left`.
    pub fn record_refund(&mut self, amount: u64, retries_left: u8, ok: bool) -> Result<(), ProgramError> {
        let initialized_items_bytes = self.initialized_items_bytes();
        let items: &mut [TransferReceipt] =
            bytemuck::try_cast_slice_mut(&mut self.items_data[..initialized_items_bytes])
                .map_err(|_| ProgramError::InvalidAccountData)?;
        let item = items
            .iter_mut()
            .find(|item| {
                !item.ok() && !item.refunded() && item.amount == amount && item.refund_retries_left == retries_left
            })
            .ok_or(ProgramError::InvalidArgument)?;

        item.refunded = ok as u8;
        item.refund_retries_left = retries_left.saturating_sub(1);
        Ok(())
    }

    fn initialized_items_bytes(&self) -> usize {
        self.header.transfers_completed as usize * TransferReceipt::SIZE
    }

    pub fn id(&self) -> u32 {
        self.header.id
    }

    #[inline(always)]
    pub fn splits(&self) -> u32 {
        self.header.splits()
    }

    #[inline(always)]
    pub fn bump(&self) -> u8 {
        self.header.bump()
    }
}

/// Header for group receipts
/// It contains information in how many "sub-transfers" user split his transfer
#[repr(C)]
#[derive(Copy, Clone, Pod, Zeroable)]
pub struct GroupReceiptHeader {
    /// Group ID
    id: u32,
    /// Number of splits
    splits: u32,
    /// Number of transfers in this group that have completed.
    transfers_completed: u32,
    /// PDA bump for receipt.
    bump: u8,
    /// Deposited amount (u64 LE) not yet recorded by a completed transfer.
    pending_amount: [u8; 8],
    /// Reserved for future fields without migration.
    /// Sized to pad header to 24 bytes so items (align 8) start at an 8-byte-aligned offset.
    _reserved: [u8; 3],
}

impl GroupReceiptHeader {
    pub const SIZE: usize = core::mem::size_of::<Self>();

    pub fn new(id: u32, bump: u8, splits: u32) -> Self {
        Self {
            id,
            splits,
            bump,
            transfers_completed: 0,
            pending_amount: [0; 8],
            _reserved: [0; 3],
        }
    }

    pub fn from_data(data: &[u8]) -> Result<&GroupReceiptHeader, ProgramError> {
        bytemuck::try_from_bytes::<GroupReceiptHeader>(data).map_err(|_| ProgramError::InvalidAccountData)
    }

    fn from_data_mut(data: &mut [u8]) -> Result<&mut GroupReceiptHeader, ProgramError> {
        bytemuck::try_from_bytes_mut::<GroupReceiptHeader>(data).map_err(|_| ProgramError::InvalidAccountData)
    }

    pub fn id(&self) -> u32 {
        self.id
    }

    pub fn bump(&self) -> u8 {
        self.bump
    }

    pub fn transfer_completed(&self) -> u32 {
        self.transfers_completed
    }

    pub fn splits(&self) -> u32 {
        self.splits
    }
}

#[repr(C)]
#[derive(Copy, Clone, Pod, Zeroable)]
pub struct TransferReceipt {
    /// Signature of transfer action, or zeros if signature was absent
    signature: Signature,
    /// Amount transferred in the action
    amount: u64,
    /// Whether the transfer action failed (0) or succeeded otherwise
    ok: u8,
    /// Whether a failed transfer was refunded to its source
    refunded: u8,
    /// Refund attempts left for a failed transfer
    refund_retries_left: u8,
    _reserved: [u8; 5],
}

const _: () = assert!(core::mem::size_of::<Signature>() == 64);
const _: () = assert!(core::mem::size_of::<TransferReceipt>() == 80);

impl TransferReceipt {
    pub const SIZE: usize = core::mem::size_of::<Self>();

    pub fn new(signature: Option<Signature>, amount: u64, ok: bool) -> Self {
        Self {
            signature: signature.unwrap_or(Signature::zeroed()),
            amount,
            ok: ok as u8,
            refunded: 0,
            refund_retries_left: 0,
            _reserved: [0; 5],
        }
    }

    pub fn with_refund_retries(mut self, retries_left: u8) -> Self {
        self.refund_retries_left = retries_left;
        self
    }

    pub fn signature(&self) -> Option<&Signature> {
        if self.signature == Signature::zeroed() {
            None
        } else {
            Some(&self.signature)
        }
    }

    pub fn amount(&self) -> u64 {
        self.amount
    }

    pub fn ok(&self) -> bool {
        self.ok != 0
    }

    pub fn refunded(&self) -> bool {
        self.refunded != 0
    }
}

pub fn initialize_group_receipt(account: &AccountView, group_id: u32, splits: u32, bump: u8) -> ProgramResult {
    let data = unsafe { account.borrow_unchecked_mut() };
    let required_size = GroupReceipt::required_size(splits as usize);
    require_eq!(data.len(), required_size, ProgramError::InvalidInstructionData);

    let header = GroupReceiptHeader::new(group_id, bump, splits);
    data[..GroupReceiptHeader::SIZE].copy_from_slice(bytemuck::bytes_of(&header));

    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    extern crate std;

    fn init_data(id: u32, splits: u32, bump: u8) -> std::vec::Vec<u8> {
        let mut data = std::vec![0u8; GroupReceipt::required_size(splits as usize)];
        let mut header = GroupReceiptHeader::new(id, bump, splits);
        header.pending_amount = 500u64.to_le_bytes();
        data[..GroupReceiptHeader::SIZE].copy_from_slice(bytemuck::bytes_of(&header));
        data
    }

    #[test]
    fn from_data_mut_parses_header() {
        let mut data = init_data(7, 3, 5);
        let gr = unsafe { GroupReceipt::from_data_mut(&mut data) }.unwrap();
        assert_eq!(gr.id(), 7);
        assert_eq!(gr.splits(), 3);
    }

    #[test]
    fn from_data_mut_too_small_returns_error() {
        let mut data = std::vec![0u8; GroupReceiptHeader::SIZE - 1];
        assert!(unsafe { GroupReceipt::from_data_mut(&mut data) }.is_err());
    }

    #[test]
    fn record_transfer_increments_transfers_completed() {
        let mut data = init_data(1, 2, 0);
        let mut gr = unsafe { GroupReceipt::from_data_mut(&mut data) }.unwrap();
        gr.record_transfer(TransferReceipt::new(None, 100, true)).ok().unwrap();
        assert_eq!(gr.items().unwrap().len(), 1);
        gr.record_transfer(TransferReceipt::new(None, 50, false)).ok().unwrap();
        assert_eq!(gr.items().unwrap().len(), 2);
    }

    #[test]
    fn record_transfer_fails_when_exhausted() {
        let mut data = init_data(1, 1, 0);
        let mut gr = unsafe { GroupReceipt::from_data_mut(&mut data) }.unwrap();
        gr.record_transfer(TransferReceipt::new(None, 100, true)).ok().unwrap();
        assert!(gr.record_transfer(TransferReceipt::new(None, 50, false)).is_err());
    }

    #[test]
    fn record_transfer_fails_above_deposited_amount() {
        let mut data = init_data(1, 2, 0);
        let mut gr = unsafe { GroupReceipt::from_data_mut(&mut data) }.unwrap();
        gr.record_transfer(TransferReceipt::new(None, 300, true)).ok().unwrap();
        assert!(gr.record_transfer(TransferReceipt::new(None, 201, false)).is_err());
        gr.record_transfer(TransferReceipt::new(None, 200, false)).ok().unwrap();
    }

    #[test]
    fn record_refund_settles_failed_transfer_once() {
        let mut data = init_data(1, 2, 0);
        let mut gr = unsafe { GroupReceipt::from_data_mut(&mut data) }.unwrap();
        gr.record_transfer(TransferReceipt::new(None, 100, true)).ok().unwrap();
        gr.record_transfer(TransferReceipt::new(None, 50, false).with_refund_retries(4))
            .ok()
            .unwrap();
        assert!(!gr.is_settled());

        assert!(gr.record_refund(100, 4, false).is_err());
        assert!(gr.record_refund(50, 3, false).is_err());
        gr.record_refund(50, 4, false).unwrap();
        assert!(gr.record_refund(50, 4, true).is_err());
        gr.record_refund(50, 3, true).unwrap();
        assert!(gr.is_settled());
        assert!(gr.record_refund(50, 2, true).is_err());
    }

    #[test]
    fn items_is_empty_before_any_transfer() {
        let mut data = init_data(1, 2, 0);
        let gr = unsafe { GroupReceipt::from_data_mut(&mut data) }.unwrap();
        assert_eq!(gr.items().unwrap().len(), 0);
    }

    #[test]
    fn items_reflects_recorded_transfers() {
        let mut data = init_data(1, 2, 0);
        let sig = Signature::from([3u8; 64]);
        {
            let mut gr = unsafe { GroupReceipt::from_data_mut(&mut data) }.unwrap();
            gr.record_transfer(TransferReceipt::new(Some(sig), 200, true))
                .ok()
                .unwrap();
            gr.record_transfer(TransferReceipt::new(None, 300, false)).ok().unwrap();
        }
        let gr = unsafe { GroupReceipt::from_data_mut(&mut data) }.unwrap();
        let items = gr.items().unwrap();
        assert_eq!(items.len(), 2);

        assert_eq!(items[0].amount(), 200);
        assert!(items[0].ok());
        assert!(items[0].signature().is_some());

        assert_eq!(items[1].amount(), 300);
        assert!(!items[1].ok());
        assert!(items[1].signature().is_none());
    }

    #[test]
    fn record_transfer_fails_with_zero_splits() {
        let mut data = init_data(1, 0, 0);
        let mut gr = unsafe { GroupReceipt::from_data_mut(&mut data) }.unwrap();
        assert!(gr.record_transfer(TransferReceipt::new(None, 0, false)).is_err());
    }
}
