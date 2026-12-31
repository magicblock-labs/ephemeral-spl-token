use ephemeral_rollups_pinocchio::acl::{
    consts::PERMISSION_PROGRAM_ID,
    instruction::{CloseEphemeralPermission, CreateEphemeralPermission},
    pda::permission_pda_from_permissioned_account,
    types::{EphemeralMembersArgs, Member, MemberFlags},
};
use ephemeral_spl_interface::{
    require_eq_keys, require_ok, require_owned_by,
    state::{
        group_receipt,
        group_receipt::GroupReceipt,
        transfer_queue::{queue_views_checked, QUEUE_SEED},
    },
};
use pinocchio::{
    cpi::{Seed, Signer},
    error::ProgramError,
    AccountView, ProgramResult,
};
use solana_address::Address;

use super::{
    ephemeral_account::{close_ephemeral_account, create_ephemeral_account},
    group_receipt::{derive_group_receipt_id, GROUP_RECEIPT_SEED},
};

const CREATE_GROUP_RECEIPT_PERMISSION_IX_DATA_LEN: usize = 8 + 1 + 33;

/// Accounts for the ephemeral ACL permission that keeps a `GroupReceipt` readable
/// only by its source while settlement signatures accumulate in it.
pub(crate) struct GroupReceiptPermissionAccounts<'a> {
    pub(crate) permission_info: &'a AccountView,
    pub(crate) permission_program: &'a AccountView,
}

/// Required accounts for control over receipt
pub(crate) struct GroupReceiptAccounts<'a> {
    pub(crate) group_receipt_info: &'a AccountView,
    pub(crate) queue_info: &'a AccountView,
    pub(crate) source: &'a AccountView,
    pub(crate) magic_vault: &'a AccountView,
    pub(crate) magic_program: &'a AccountView,
    /// Present on the extended account shapes; `None` preserves the legacy
    /// behavior of a receipt without an ACL permission.
    pub(crate) permission: Option<GroupReceiptPermissionAccounts<'a>>,
}

/// Creates `GroupReceipt` and initializes it.
/// Use this when the receipt account does not yet exist.
///
/// When permission accounts are provided, also creates a private ephemeral ACL
/// permission on the receipt (member: source) so the settlement signatures it
/// accumulates are not readable by third parties through the private RPC.
pub(crate) fn group_receipt_create<'a>(
    accounts: &GroupReceiptAccounts<'a>,
    group_receipt_bump: u8,
    group_id: u32,
    splits: u32,
) -> Result<GroupReceipt<'a>, ProgramError> {
    let (header, _) = queue_views_checked(unsafe { accounts.queue_info.borrow_unchecked() })?;
    let queue_bump_seed = [header.bump];
    let queue_signer_seeds = [
        Seed::from(QUEUE_SEED),
        Seed::from(header.mint.as_ref()),
        Seed::from(header.validator.as_ref()),
        Seed::from(&queue_bump_seed),
    ];
    let queue_signer = Signer::from(&queue_signer_seeds);

    let group_id_bytes = group_id.to_le_bytes();
    let receipt_bump_seed = [group_receipt_bump];
    let receipt_signer_seeds = [
        Seed::from(GROUP_RECEIPT_SEED),
        Seed::from(accounts.queue_info.address().as_ref()),
        Seed::from(accounts.source.address().as_ref()),
        Seed::from(group_id_bytes.as_ref()),
        Seed::from(&receipt_bump_seed),
    ];
    let receipt_signer = Signer::from(&receipt_signer_seeds);

    let space = GroupReceipt::required_size(splits as usize);

    require_ok!(create_ephemeral_account(
        accounts.queue_info,
        accounts.group_receipt_info,
        accounts.magic_vault,
        space.try_into().map_err(|_| ProgramError::ArithmeticOverflow)?,
        &[queue_signer, receipt_signer],
    ));

    require_ok!(group_receipt::initialize_group_receipt(
        accounts.group_receipt_info,
        group_id,
        splits,
        group_receipt_bump,
    ));

    if let Some(permission) = &accounts.permission {
        let queue_signer = Signer::from(&queue_signer_seeds);
        let receipt_signer = Signer::from(&receipt_signer_seeds);
        require_ok!(create_group_receipt_permission(
            accounts,
            permission,
            &[queue_signer, receipt_signer],
        ));
    }

    GroupReceipt::new(accounts.group_receipt_info)
}

/// Loads the receipt, checking that it belongs to the given queue and source.
pub(crate) fn group_receipt_load<'a>(accounts: &GroupReceiptAccounts<'a>) -> Result<GroupReceipt<'a>, ProgramError> {
    require_owned_by!(accounts.group_receipt_info, &crate::ID);
    let group_receipt = GroupReceipt::new(accounts.group_receipt_info)?;
    let (expected_group_receipt, _) = derive_group_receipt_id(
        accounts.queue_info.address(),
        accounts.source.address(),
        group_receipt.id(),
    );
    require_eq_keys!(
        &expected_group_receipt,
        accounts.group_receipt_info.address(),
        ProgramError::InvalidAccountData
    );
    Ok(group_receipt)
}

/// Closes the receipt once every transfer was either delivered or refunded.
pub(crate) fn group_receipt_close_if_settled(
    accounts: &GroupReceiptAccounts<'_>,
    group_receipt: GroupReceipt<'_>,
) -> ProgramResult {
    if !group_receipt.is_settled() {
        return Ok(());
    }

    #[cfg(feature = "logging")]
    group_receipt_log(&group_receipt);

    group_receipt_close(accounts, group_receipt)
}

/// Closes the group receipt account, refunding rent to the queue PDA.
/// Consumes the receipt since the account is no longer valid after closing.
///
/// When permission accounts are provided, first closes the receipt's ephemeral
/// ACL permission (rent refunds to the queue). Skipped for receipts created by
/// the legacy account shape, which have no permission.
fn group_receipt_close(accounts: &GroupReceiptAccounts<'_>, group_receipt: GroupReceipt<'_>) -> ProgramResult {
    let (header, _) = queue_views_checked(unsafe { accounts.queue_info.borrow_unchecked() })?;
    let queue_bump_seed = [header.bump];
    let queue_signer_seeds = [
        Seed::from(QUEUE_SEED),
        Seed::from(header.mint.as_ref()),
        Seed::from(header.validator.as_ref()),
        Seed::from(&queue_bump_seed),
    ];

    if let Some(permission) = &accounts.permission {
        let group_id_bytes = group_receipt.id().to_le_bytes();
        let receipt_bump_seed = [group_receipt.bump()];
        let receipt_signer_seeds = [
            Seed::from(GROUP_RECEIPT_SEED),
            Seed::from(accounts.queue_info.address().as_ref()),
            Seed::from(accounts.source.address().as_ref()),
            Seed::from(group_id_bytes.as_ref()),
            Seed::from(&receipt_bump_seed),
        ];
        let queue_signer = Signer::from(&queue_signer_seeds);
        let receipt_signer = Signer::from(&receipt_signer_seeds);
        require_ok!(close_group_receipt_permission(
            accounts,
            permission,
            &[queue_signer, receipt_signer],
        ));
    }

    let queue_signer = Signer::from(&queue_signer_seeds);
    close_ephemeral_account(
        accounts.queue_info,
        accounts.group_receipt_info,
        accounts.magic_vault,
        &[queue_signer],
    )
}

/// Creates a private ephemeral ACL permission on the group receipt, restricting
/// reads to the source. Rent is sponsored by the queue PDA (debited to the magic
/// vault, refunded on close).
///
/// Idempotent: a pre-existing permission is left untouched. This is safe because
/// the permission PDA derives from the receipt address, which bakes in the same
/// source; a stale permission from a missed close still grants only the source.
fn create_group_receipt_permission(
    accounts: &GroupReceiptAccounts<'_>,
    permission: &GroupReceiptPermissionAccounts<'_>,
    signers: &[Signer<'_, '_>],
) -> ProgramResult {
    require_eq_keys!(
        &PERMISSION_PROGRAM_ID,
        permission.permission_program.address(),
        ProgramError::IncorrectProgramId
    );

    let expected_permission = permission_pda_from_permissioned_account(accounts.group_receipt_info.address());
    require_eq_keys!(
        &expected_permission,
        permission.permission_info.address(),
        ProgramError::InvalidSeeds
    );

    // Ephemeral accounts hold zero lamports on the ER; existence is data_len.
    if permission.permission_info.data_len() != 0 {
        return Ok(());
    }

    let member = source_member(accounts.source.address());
    let members = [member];

    CreateEphemeralPermission {
        permissioned_account: accounts.group_receipt_info,
        permission: permission.permission_info,
        payer: accounts.queue_info,
        vault: accounts.magic_vault,
        magic_program: accounts.magic_program,
        permission_program: permission.permission_program,
        args: EphemeralMembersArgs {
            is_private: true,
            members: &members,
        },
    }
    .invoke_signed::<CREATE_GROUP_RECEIPT_PERMISSION_IX_DATA_LEN>(signers)
}

/// Closes the group receipt's ephemeral ACL permission, refunding rent to the
/// queue PDA. The receipt PDA authorizes the close by signing as the
/// permissioned account. No-op when the permission does not exist (receipts
/// created by the legacy account shape).
fn close_group_receipt_permission(
    accounts: &GroupReceiptAccounts<'_>,
    permission: &GroupReceiptPermissionAccounts<'_>,
    signers: &[Signer<'_, '_>],
) -> ProgramResult {
    require_eq_keys!(
        &PERMISSION_PROGRAM_ID,
        permission.permission_program.address(),
        ProgramError::IncorrectProgramId
    );

    let expected_permission = permission_pda_from_permissioned_account(accounts.group_receipt_info.address());
    require_eq_keys!(
        &expected_permission,
        permission.permission_info.address(),
        ProgramError::InvalidSeeds
    );

    // Ephemeral accounts hold zero lamports on the ER; existence is data_len.
    if permission.permission_info.data_len() == 0 {
        return Ok(());
    }

    CloseEphemeralPermission {
        permissioned_account: accounts.group_receipt_info,
        permission: permission.permission_info,
        payer: accounts.queue_info,
        authority: accounts.queue_info,
        vault: accounts.magic_vault,
        magic_program: accounts.magic_program,
        permission_program: permission.permission_program,
        authority_is_signer: false,
    }
    .invoke_signed(signers)
}

/// Read-only membership for the source: transaction logs, balances, message,
/// and account signatures — but not `AUTHORITY`, so the permission lifecycle
/// stays program-managed for the receipt's whole lifetime.
fn source_member(source: &Address) -> Member {
    let mut flags = MemberFlags::new();
    flags.set(MemberFlags::TX_LOGS);
    flags.set(MemberFlags::TX_BALANCES);
    flags.set(MemberFlags::TX_MESSAGE);
    flags.set(MemberFlags::ACCOUNT_SIGNATURES);
    Member { flags, pubkey: *source }
}

#[cfg(feature = "logging")]
#[inline(never)]
fn group_receipt_log(group_receipt: &GroupReceipt<'_>) {
    use alloc::string::ToString;

    pinocchio_log::log!(
        "All transfers complete for group id: {} splits: {}",
        group_receipt.id(),
        group_receipt.splits()
    );
    if let Ok(items) = group_receipt.items() {
        for (i, item) in items.iter().enumerate() {
            match item.signature() {
                Some(sig) => pinocchio_log::log!(
                    "transfer[{}], ok: {}, amount: {}, sig: {}",
                    i as u32,
                    item.ok(),
                    item.amount(),
                    sig.to_string().as_str()
                ),
                None => pinocchio_log::log!(
                    "transfer[{}], ok: {}, amount: {}, sig: None",
                    i as u32,
                    item.ok(),
                    item.amount()
                ),
            }
        }
    }
}
