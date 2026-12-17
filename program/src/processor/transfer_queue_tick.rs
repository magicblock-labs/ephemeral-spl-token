#[cfg(feature = "logging")]
use alloc::string::ToString;

use ephemeral_rollups_pinocchio::{
    acl::{consts::PERMISSION_PROGRAM_ID, pda::permission_pda_from_permissioned_account},
    consts::{MAGIC_CONTEXT_ID, MAGIC_PROGRAM_ID},
    intent_bundle::{ActionArgs, ActionCallback, CallHandler, ShortAccountMeta},
};
use ephemeral_spl_interface::{
    args::{ExecuteQueuedTransferArgs, MarkTransferQueueRefillPendingArgs, TransferCallbackArgs},
    debug_log, require, require_eq_keys, require_n_accounts,
    state::transfer_queue::{
        queue_peek_from_data, queue_pop_from_data, queue_views_checked, QueuedTransfer,
        QUEUED_TRANSFER_FLAG_NO_RECEIPT_PERMISSION, QUEUE_SEED,
    },
};
use pinocchio::{
    error::ProgramError,
    sysvars::{clock::Clock, Sysvar},
    AccountView, ProgramResult,
};
use pinocchio_system::ID as SYSTEM_PROGRAM_ID;
use solana_address::Address;
use wheels::layout::Encodable as _;

use crate::{
    instruction::ESplInternalInstruction,
    processor::internal::{
        get_associated_token_address,
        group_receipt::derive_group_receipt_id,
        queue_authorized_action::{
            invoke_standalone_action, IntentBundleAccounts, QueueSignerState, QueuedTransferActionBuilder,
            EXECUTE_READY_QUEUED_TRANSFER_ESCROW_INDEX,
        },
        rent_pda::RENT_PDA,
        token_program_for_kind,
        transfer_queue_refill::{
            queue_refill_state_address, refill_transfer_queue_amounts,
            MARK_TRANSFER_QUEUE_REFILL_PENDING_COMPUTE_UNITS, MARK_TRANSFER_QUEUE_REFILL_PENDING_ESCROW_INDEX,
        },
        CALLBACK_SIGNER, MAGIC_VAULT_ID,
    },
};

const MILLIS_PER_SECOND: i64 = 1_000;

struct TickAccounts<'a> {
    queue_info: &'a AccountView,
    magic_fee_vault_info: &'a AccountView,
    magic_context_info: &'a AccountView,
    magic_program_info: &'a AccountView,
}

struct QueueTickState {
    mint: Address,
    queue_bump: u8,
    queue_len: usize,
    token_program: Address,
    validator: Address,
    queued_transfer: Option<QueuedTransfer>,
}

///
/// Executes on: BASE only.
///
/// Accounts:
///
///  0: [writable]          - PDA     : Transfer queue account, used as the scheduled-action authority.
///  1: [writable]          - PDA     : Validator magic fee vault PDA derived from ["magic-fee-vault", validator].
///  2: [writable]          - Any     : Magic context account.
///  3: []                  - Program : Magic program.
///
/// Instruction Data: None
///
#[inline(always)]
pub fn process_transfer_queue_tick(accounts: &[AccountView], instruction_data: &[u8]) -> ProgramResult {
    require!(instruction_data.is_empty(), ProgramError::InvalidInstructionData);

    let [
        queue_info, // force multi-line
        magic_fee_vault_info,
        magic_context_info,
        magic_program_info,
    ] = require_n_accounts!(accounts, 4);

    require_eq_keys!(
        magic_program_info.address(),
        &MAGIC_PROGRAM_ID,
        ProgramError::IncorrectProgramId
    );

    let tick_accounts = TickAccounts {
        queue_info,
        magic_fee_vault_info,
        magic_context_info,
        magic_program_info,
    };
    let program_id = crate::ID;
    let clock = Clock::get()?;
    let queue_state = read_queue_tick_state(tick_accounts.queue_info, &program_id)?;

    // this instruction is currently permissionless (anyone can invoke it)
    if try_schedule_queue_refill(&tick_accounts, &queue_state)? {
        return Ok(());
    }

    let Some(queued_transfer) = ready_queued_transfer(queue_state.queued_transfer, queue_state.queue_len, &clock)?
    else {
        return Ok(());
    };

    schedule_execute_ready_transfer(&tick_accounts, &queue_state, &queued_transfer, &program_id)?;
    pop_executed_transfer(tick_accounts.queue_info, queued_transfer)
}

#[inline(always)]
fn read_queue_tick_state(queue_info: &AccountView, program_id: &Address) -> Result<QueueTickState, ProgramError> {
    let data = unsafe { queue_info.borrow_unchecked() };
    let (header, _) = queue_views_checked(data)?;
    let mint = header.mint;
    let token_program = token_program_for_kind(header.token_program_kind()?);
    let validator = header.validator;
    let queue_len = header.length as usize;

    let (derived_queue, queue_bump) =
        Address::find_program_address(&[QUEUE_SEED, mint.as_ref(), validator.as_ref()], program_id);
    require_eq_keys!(&derived_queue, queue_info.address(), ProgramError::InvalidSeeds);

    Ok(QueueTickState {
        mint,
        queue_bump,
        queue_len,
        token_program,
        validator,
        queued_transfer: queue_peek_from_data(data)?,
    })
}

#[inline(always)]
fn try_schedule_queue_refill(
    tick_accounts: &TickAccounts<'_>,
    queue_state: &QueueTickState,
) -> Result<bool, ProgramError> {
    let (queue_rent_exemption, refill_lamports) = refill_transfer_queue_amounts(tick_accounts.queue_info.data_len())?;
    let refill_threshold = queue_rent_exemption
        .checked_add(refill_lamports)
        .ok_or(ProgramError::ArithmeticOverflow)?;

    if tick_accounts.queue_info.lamports() >= refill_threshold {
        return Ok(false);
    }

    let refill_data =
        ESplInternalInstruction::MarkTransferQueueRefillPending.with(&MarkTransferQueueRefillPendingArgs {
            escrow_index: MARK_TRANSFER_QUEUE_REFILL_PENDING_ESCROW_INDEX,
        })?;
    let refill_accounts = [
        ShortAccountMeta {
            pubkey: RENT_PDA,
            is_writable: true,
        },
        ShortAccountMeta {
            pubkey: queue_refill_state_address(tick_accounts.queue_info.address()),
            is_writable: true,
        },
        ShortAccountMeta {
            pubkey: SYSTEM_PROGRAM_ID,
            is_writable: false,
        },
    ];
    let standalone_actions = [CallHandler {
        destination_program: crate::ID,
        escrow_authority: tick_accounts.queue_info.clone(),
        args: ActionArgs::new(&refill_data).with_escrow_index(MARK_TRANSFER_QUEUE_REFILL_PENDING_ESCROW_INDEX),
        compute_units: MARK_TRANSFER_QUEUE_REFILL_PENDING_COMPUTE_UNITS,
        accounts: &refill_accounts,
        callback: None,
    }];

    invoke_standalone_action(
        &IntentBundleAccounts {
            queue_info: tick_accounts.queue_info,
            magic_fee_vault_info: tick_accounts.magic_fee_vault_info,
            magic_context_info: tick_accounts.magic_context_info,
            magic_program_info: tick_accounts.magic_program_info,
        },
        &QueueSignerState {
            mint: queue_state.mint,
            queue_bump: queue_state.queue_bump,
            validator: queue_state.validator,
        },
        &standalone_actions,
    )?;
    Ok(true)
}

#[inline(always)]
fn ready_queued_transfer(
    queued_transfer: Option<QueuedTransfer>,
    _queue_len: usize,
    clock: &Clock,
) -> Result<Option<QueuedTransfer>, ProgramError> {
    let Some(queued_transfer) = queued_transfer else {
        debug_log!("ProcessTransferQueueTick queue length: {}", _queue_len);
        return Ok(None);
    };

    let now = clock
        .unix_timestamp
        .checked_mul(MILLIS_PER_SECOND)
        .ok_or(ProgramError::InvalidInstructionData)?;
    if queued_transfer.ready_at > now {
        debug_log!("ProcessTransferQueueTick queue length: {} (next not ready)", _queue_len);
        return Ok(None);
    }

    Ok(Some(queued_transfer))
}

#[inline(always)]
fn schedule_execute_ready_transfer(
    tick_accounts: &TickAccounts<'_>,
    queue_state: &QueueTickState,
    queued_transfer: &QueuedTransfer,
    program_id: &Address,
) -> ProgramResult {
    require!(
        tick_accounts.queue_info.owned_by(program_id),
        ProgramError::InvalidAccountOwner
    );

    debug_log!(
        "ProcessTransferQueueTick queue length before pop: {}",
        queue_state.queue_len
    );

    let (vault, _) = Address::find_program_address(&[queue_state.mint.as_ref()], program_id);

    // Create action callback
    let mut callback_data = [0_u8; 13];
    TransferCallbackArgs {
        amount: queued_transfer.amount,
        group_id: queued_transfer.group_id(),
        flag: queued_transfer.flags,
    }
    .encode_to(&mut callback_data)?;

    let standalone_action_callback_accounts = create_action_callback_accounts(
        tick_accounts.queue_info.address(),
        tick_accounts.magic_fee_vault_info.address(),
        queued_transfer,
        &queue_state.mint,
        &queue_state.token_program,
    );
    // A receipt without a permission gets the 13-account callback, which still
    // refunds a failed delivery; the ER would reject the 15-account one.
    let standalone_action_callback_accounts = if queued_transfer.has_receipt_permission() {
        &standalone_action_callback_accounts[..]
    } else {
        &standalone_action_callback_accounts[..CALLBACK_ACCOUNTS_WITHOUT_RECEIPT_PERMISSION]
    };
    let standalone_action_callback = create_action_callback(standalone_action_callback_accounts, &callback_data);

    let action_builder = QueuedTransferActionBuilder::new(
        tick_accounts.queue_info,
        &queued_transfer.destination_owner,
        &vault,
        &queue_state.mint,
        &queue_state.token_program,
        ExecuteQueuedTransferArgs {
            amount: queued_transfer.amount,
            client_ref_id: if queued_transfer.client_ref_id != 0 {
                Some(queued_transfer.client_ref_id)
            } else {
                None
            },
            escrow_index: EXECUTE_READY_QUEUED_TRANSFER_ESCROW_INDEX,
            // The receipt bit only shapes the ER callback above.
            flags: queued_transfer.flags & !QUEUED_TRANSFER_FLAG_NO_RECEIPT_PERMISSION,
        },
    );
    let mut standalone_action = action_builder.build();
    standalone_action.callback = Some(standalone_action_callback);

    invoke_standalone_action(
        &IntentBundleAccounts {
            queue_info: tick_accounts.queue_info,
            magic_fee_vault_info: tick_accounts.magic_fee_vault_info,
            magic_context_info: tick_accounts.magic_context_info,
            magic_program_info: tick_accounts.magic_program_info,
        },
        &QueueSignerState {
            mint: queue_state.mint,
            queue_bump: queue_state.queue_bump,
            validator: queue_state.validator,
        },
        &[standalone_action],
    )
}

#[inline(always)]
fn pop_executed_transfer(queue_info: &AccountView, queued_transfer: QueuedTransfer) -> ProgramResult {
    // Note that we delete the queue entry immediately after execution is scheduled (only) and we
    // do not wait for actual payout. It is by design.
    let data = unsafe { queue_info.borrow_unchecked_mut() };
    let popped_transfer = queue_pop_from_data(data)?.ok_or(ProgramError::InvalidAccountData)?;
    require!(
        popped_transfer.task_id == queued_transfer.task_id,
        ProgramError::InvalidAccountData
    );

    debug_log!(
        "ProcessTransferQueueTick group_id: {} task_id: {} client_ref_id: {} sender: {} receiver: {} amount: {}",
        popped_transfer.group_id(),
        popped_transfer.task_id,
        popped_transfer.client_ref_id,
        popped_transfer.source.to_string().as_str(),
        popped_transfer.destination_owner.to_string().as_str(),
        popped_transfer.amount
    );

    Ok(())
}

/// The callback accounts up to the Magic context; the receipt permission and
/// the permission program follow.
const CALLBACK_ACCOUNTS_WITHOUT_RECEIPT_PERMISSION: usize = 13;

/// The callback runs on the queue's ER, which rejects a transaction that asks
/// to write an account it does not hold. The vault is therefore the queue's
/// own, not the mint's global one that a single validator holds, and only the
/// accounts the handler writes are writable.
#[inline(never)]
fn create_action_callback_accounts(
    queue_address: &Address,
    magic_fee_vault: &Address,
    queued_transfer: &QueuedTransfer,
    mint: &Address,
    token_program: &Address,
) -> [ShortAccountMeta; 15] {
    let queue_vault_token_account = get_associated_token_address(queue_address, mint, token_program);
    let source_token_account = get_associated_token_address(&queued_transfer.source, mint, token_program);
    let (group_receipt_account, _) =
        derive_group_receipt_id(queue_address, &queued_transfer.source, queued_transfer.group_id());
    let group_receipt_permission = permission_pda_from_permissioned_account(&group_receipt_account);
    [
        ShortAccountMeta {
            pubkey: CALLBACK_SIGNER,
            is_writable: false,
        },
        ShortAccountMeta {
            pubkey: group_receipt_account,
            is_writable: true,
        },
        ShortAccountMeta {
            pubkey: *queue_address,
            is_writable: true,
        },
        // The queue is the authority of its own vault, as in `DepositAndQueueTransfer`.
        ShortAccountMeta {
            pubkey: *queue_address,
            is_writable: false,
        },
        ShortAccountMeta {
            pubkey: *mint,
            is_writable: false,
        },
        ShortAccountMeta {
            pubkey: queue_vault_token_account,
            is_writable: false,
        },
        ShortAccountMeta {
            pubkey: queued_transfer.source,
            is_writable: false,
        },
        ShortAccountMeta {
            pubkey: source_token_account,
            is_writable: false,
        },
        ShortAccountMeta {
            pubkey: *token_program,
            is_writable: false,
        },
        ShortAccountMeta {
            pubkey: MAGIC_VAULT_ID,
            is_writable: true,
        },
        ShortAccountMeta {
            pubkey: magic_fee_vault.clone(),
            is_writable: true,
        },
        ShortAccountMeta {
            pubkey: MAGIC_PROGRAM_ID,
            is_writable: false,
        },
        ShortAccountMeta {
            pubkey: MAGIC_CONTEXT_ID,
            is_writable: true,
        },
        ShortAccountMeta {
            pubkey: group_receipt_permission,
            is_writable: true,
        },
        ShortAccountMeta {
            pubkey: PERMISSION_PROGRAM_ID,
            is_writable: false,
        },
    ]
}

fn create_action_callback<'a>(accounts: &'a [ShortAccountMeta], payload: &'a [u8]) -> ActionCallback<'a> {
    const CALLBACK_COMPUTE_UNITS: u32 = 120_000;

    ActionCallback {
        destination_program: crate::ID,
        discriminator: &[ESplInternalInstruction::ExecuteTransferCallback as u8],
        payload,
        compute_units: CALLBACK_COMPUTE_UNITS,
        accounts,
    }
}
