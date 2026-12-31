use ephemeral_spl_interface::require_n_accounts;
use pinocchio::{AccountView, ProgramResult};
use wheels::layout::Decodable as _;

use crate::processor::internal::{
    callbacks::MagicResponseView,
    group_receipt_close_if_settled, group_receipt_load,
    refund::{schedule_refund_on_failure, RefundOnFailureAccounts, RefundOnFailureArgs},
    GroupReceiptAccounts, GroupReceiptPermissionAccounts,
};

///
/// Executes on: ER only.
///
/// Accounts:
///
///  0: [signer]   - PDA     : Callback signer (CALLBACK_SIGNER).
///  1: []         - Any     : Refund destination owner.
///  2: [writable] - PDA     : Transfer queue account.
///  3: [writable] - PDA     : Magic fee vault account.
///  4: [writable] - PDA     : Magic context account.
///  5: []         - Program : Magic program.
///  6: [writable] - PDA     : Group receipt account.
///  7: [writable] - PDA     : Magic vault account.
///
/// Accounts (10-account shape — for a group receipt with an ACL permission):
///
///  0-7: same as above.
///  8: [writable] - PDA     : Group receipt permission.
///  9: []         - Program : Permission program (ACL).
///
/// Instruction Data: MagicResponse
///
#[inline(never)]
pub fn process_refund_on_failure_callback(accounts: &[AccountView], instruction_data: &[u8]) -> ProgramResult {
    let (accounts, permission_accounts) = accounts.split_at(accounts.len().min(8));
    let [callback_signer, source, queue_info, magic_fee_vault_info, magic_context_info, magic_program, group_receipt_info, magic_vault] =
        require_n_accounts!(accounts, 8);
    let permission = match permission_accounts {
        [permission_info, permission_program, ..] => Some(GroupReceiptPermissionAccounts {
            permission_info,
            permission_program,
        }),
        _ => None,
    };
    let receipt_accounts = GroupReceiptAccounts {
        group_receipt_info,
        queue_info,
        source,
        magic_vault,
        magic_program,
        permission,
    };
    let accounts = RefundOnFailureAccounts::try_new(
        callback_signer,
        &receipt_accounts,
        magic_fee_vault_info,
        magic_context_info,
    )?;

    let response = MagicResponseView::deserialize(instruction_data)?;
    let args = RefundOnFailureArgs::decode(response.data)?;

    let mut group_receipt = group_receipt_load(&receipt_accounts)?;
    group_receipt.record_refund(args.amount(), args.retries_left(), response.ok)?;

    if response.ok {
        #[cfg(feature = "logging")]
        {
            use alloc::string::ToString;
            if let Some(signature) = response.signature {
                pinocchio_log::log!(
                    "Amount refunded: {}, signature: {}",
                    args.amount(),
                    signature.to_string().as_str()
                );
            }
        }

        return group_receipt_close_if_settled(&receipt_accounts, group_receipt);
    }

    #[cfg(feature = "logging")]
    {
        use alloc::string::ToString;
        if let Some(signature) = response.signature {
            pinocchio_log::log!(
                "Failed to refund: {}, retries_left: {}, signature: {}",
                args.amount(),
                args.retries_left(),
                signature.to_string().as_str()
            );
        } else {
            pinocchio_log::log!(
                "Failed to refund: {}, retries_left: {}",
                args.amount(),
                args.retries_left()
            );
        }
    }

    schedule_refund_on_failure(&accounts, args.amount(), args.retries_left())
}
