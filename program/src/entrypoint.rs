use core::{mem::MaybeUninit, slice::from_raw_parts};

use ephemeral_spl_interface::{debug_log, error::EphemeralSplError, instruction::ESplInstruction, require};
use pinocchio::{
    default_allocator, default_panic_handler, entrypoint::deserialize, error::ProgramError, AccountView, ProgramResult,
    MAX_TX_ACCOUNTS, SUCCESS,
};

use crate::{instruction::ESplInternalInstruction, processor::*};

default_allocator!();
default_panic_handler!();

#[no_mangle]
#[allow(clippy::arithmetic_side_effects)]
pub unsafe extern "C" fn entrypoint(input: *mut u8) -> u64 {
    const MAX_PROGRAM_ACCOUNTS: usize = MAX_TX_ACCOUNTS;
    const UNINIT: MaybeUninit<AccountView> = MaybeUninit::<AccountView>::uninit();
    let mut accounts = [UNINIT; { MAX_PROGRAM_ACCOUNTS }];

    let (_, count, instruction_data) = deserialize::<MAX_PROGRAM_ACCOUNTS>(input, &mut accounts);

    match process_instruction(from_raw_parts(accounts.as_ptr() as _, count), instruction_data) {
        Ok(()) => SUCCESS,
        Err(error) => error.into(),
    }
}

/// Log an error.
#[cold]
fn log_error(error: &ProgramError) {
    pinocchio_log::log!("Instruction failed with: {}", error.to_str::<EphemeralSplError>());
}

/// Process an instruction.
#[inline(never)]
pub fn process_instruction(accounts: &[AccountView], instruction_data: &[u8]) -> ProgramResult {
    require!(!instruction_data.is_empty(), ProgramError::InvalidInstructionData);

    let result = {
        // UndelegationCallback is the first internal type, so anything less than that is public
        // instruction
        if instruction_data[0] < ESplInternalInstruction::UndelegationCallback.value() {
            process_public_instruction(accounts, instruction_data)
        } else {
            process_internal_instruction(accounts, instruction_data)
        }
    };
    result.inspect_err(|e| {
        log_error(e);
        pinocchio_log::log!(
            "ixdatalen = {} ixdata: {}",
            instruction_data.len(),
            &instruction_data[0..8.min(instruction_data.len())]
        );
    })
}

/// Process public instruction
#[inline(never)]
fn process_public_instruction(accounts: &[AccountView], instruction_data: &[u8]) -> ProgramResult {
    let (discriminator, data) = instruction_data.split_at(1);

    match ESplInstruction::try_from(discriminator[0]).map_err(|_| EphemeralSplError::InstructionNotFound)? {
        ESplInstruction::__Unused0 => Err(EphemeralSplError::InstructionNotFound.into()),
        ESplInstruction::InitializeEphemeralAta => {
            debug_log!("Instruction: InitializeEphemeralAta");

            process_initialize_ephemeral_ata(accounts, data)
        }
        ESplInstruction::InitializeGlobalVault => {
            debug_log!("Instruction: InitializeGlobalVault");

            process_initialize_global_vault(accounts, data)
        }
        ESplInstruction::DepositSplTokens => {
            debug_log!("Instruction: DepositSplTokens");

            process_deposit_spl_tokens(accounts, data)
        }
        ESplInstruction::WithdrawSplTokens => {
            debug_log!("Instruction: WithdrawSplTokens");

            process_withdraw_spl_tokens(accounts, data)
        }
        ESplInstruction::DelegateEphemeralAta => {
            debug_log!("Instruction: DelegateEphemeralAta");

            process_delegate_ephemeral_ata(accounts, data)
        }
        ESplInstruction::UndelegateEphemeralAta => {
            debug_log!("Instruction: UndelegateEphemeralAta");

            process_undelegate_ephemeral_ata(accounts, data)
        }
        ESplInstruction::CreateEphemeralAtaPermission => {
            debug_log!("Instruction: CreateEphemeralAtaPermission");

            process_create_ephemeral_ata_permission(accounts, data)
        }
        ESplInstruction::DelegateEphemeralAtaPermission => {
            debug_log!("Instruction: DelegateEphemeralAtaPermission");

            process_delegate_ephemeral_ata_permission(accounts, data)
        }
        ESplInstruction::UndelegateEphemeralAtaPermission => {
            debug_log!("Instruction: UndelegateEphemeralAtaPermission");

            process_undelegate_ephemeral_ata_permission(accounts, data)
        }
        ESplInstruction::ResetEphemeralAtaPermission => {
            debug_log!("Instruction: ResetEphemeralAtaPermission");

            process_reset_ephemeral_ata_permission(accounts, data)
        }
        ESplInstruction::CloseEphemeralAta => {
            debug_log!("Instruction: CloseEphemeralAta");

            process_close_ephemeral_ata(accounts, data)
        }
        ESplInstruction::InitializeShuttle => {
            debug_log!("Instruction: InitializeShuttle");

            process_initialize_shuttle(accounts, data)
        }
        ESplInstruction::InitializeTransferQueue => {
            debug_log!("Instruction: InitializeTransferQueue");

            process_initialize_transfer_queue(accounts, data)
        }
        ESplInstruction::DelegateShuttle => {
            debug_log!("Instruction: DelegateShuttle");

            process_delegate_shuttle(accounts, data)
        }
        ESplInstruction::AsyncShuttleTransfer => {
            debug_log!("Instruction: AsyncShuttleTransfer");

            process_async_shuttle_transfer(accounts, data)
        }
        ESplInstruction::AsyncQueuedPrivateTransfer => {
            debug_log!("Instruction: AsyncQueuedPrivateTransfer");

            process_async_queued_private_transfer(accounts, data)
        }
        ESplInstruction::AsyncShuttleWithdraw => {
            debug_log!("Instruction: AsyncShuttleWithdraw");

            process_async_shuttle_withdraw(accounts, data, false)
        }
        ESplInstruction::AsyncShuttleWithdrawWithFee => {
            debug_log!("Instruction: AsyncShuttleWithdrawWithFee");

            process_async_shuttle_withdraw(accounts, data, true)
        }
        ESplInstruction::AsyncShuttleClose => {
            debug_log!("Instruction: AsyncShuttleClose");

            process_async_shuttle_close(accounts, data, None)
        }
        ESplInstruction::SweepShuttleBalance => {
            debug_log!("Instruction: SweepShuttleBalance");

            process_sweep_shuttle_balance(accounts, data)
        }
        ESplInstruction::DepositAndQueueTransfer => {
            debug_log!("Instruction: DepositAndQueueTransfer");

            process_deposit_and_queue_transfer(accounts, data)
        }
        ESplInstruction::EnsureTransferQueueCrank => {
            debug_log!("Instruction: EnsureTransferQueueCrank");

            process_ensure_transfer_queue_crank(accounts, data)
        }
        ESplInstruction::UpdateStealthPool => {
            debug_log!("Instruction: UpdateStealthPool");

            process_update_stealth_pool(accounts, data)
        }
        ESplInstruction::EnsureStealthPoolDelegated => {
            debug_log!("Instruction: EnsureStealthPoolDelegated");

            process_ensure_stealth_pool_delegated(accounts, data)
        }
        ESplInstruction::DelegateTransferQueue => {
            debug_log!("Instruction: DelegateTransferQueue");

            process_delegate_transfer_queue(accounts, data)
        }
        ESplInstruction::AsyncLamportsTransfer => {
            debug_log!("Instruction: AsyncLamportsTransfer");

            process_async_lamports_transfer(accounts, data)
        }
        ESplInstruction::InitializeRentPda => {
            debug_log!("Instruction: InitializeRentPda");

            process_initialize_rent_pda(accounts, data)
        }
        ESplInstruction::AllocateTransferQueue => {
            debug_log!("Instruction: AllocateTransferQueue");

            process_allocate_transfer_queue(accounts, data)
        }
        ESplInstruction::AsyncTransferQueueRefill => {
            debug_log!("Instruction: AsyncTransferQueueRefill");

            process_async_transfer_queue_refill(accounts, data)
        }
        ESplInstruction::ExecuteScheduledPrivateTransfer => {
            debug_log!("Instruction: ExecuteScheduledPrivateTransfer");

            process_execute_scheduled_private_transfer(accounts, data)
        }
        ESplInstruction::SchedulePrivateTransfer => {
            debug_log!("Instruction: SchedulePrivateTransfer");

            process_schedule_private_transfer(accounts, data)
        }
        ESplInstruction::RecoverAndCloseShuttleToOwner => {
            debug_log!("Instruction: RecoverAndCloseShuttleToOwner");

            process_recover_and_close_shuttle_to_owner(accounts, data)
        }
        ESplInstruction::CloseLamportsPda => {
            debug_log!("Instruction: CloseLamportsPda");

            process_close_lamports_pda(accounts, data)
        }
        ESplInstruction::AsyncDirectPrivateTransfer => {
            debug_log!("Instruction: AsyncDirectPrivateTransfer");

            process_async_direct_private_transfer(accounts, data)
        }
        ESplInstruction::SweepShuttleBalanceToMagicAta => {
            debug_log!("Instruction: SweepShuttleBalanceToMagicAta");

            process_sweep_shuttle_balance_to_magic_ata(accounts, data)
        }
        ESplInstruction::EnsureMagicAtaDestination => {
            debug_log!("Instruction: EnsureMagicAtaDestination");

            process_ensure_magic_ata_destination(accounts, data)
        }
    }
}

/// Process internal instruction
#[inline(never)]
fn process_internal_instruction(accounts: &[AccountView], instruction_data: &[u8]) -> ProgramResult {
    let (discriminator, data) = instruction_data.split_at(1);

    match ESplInternalInstruction::try_from(discriminator[0]).map_err(|_| EphemeralSplError::InstructionNotFound)? {
        ESplInternalInstruction::UndelegationCallback => {
            debug_log!("Instruction: UndelegationCallback");
            process_undelegation_callback(accounts, data)
        }
        ESplInternalInstruction::SettleAndCloseShuttleIntent => {
            debug_log!("Instruction: SettleAndCloseShuttleIntent");

            process_close_shuttle_ata_intent(accounts, data)
        }
        ESplInternalInstruction::ExecuteReadyQueuedTransfer => {
            debug_log!("Instruction: ExecuteReadyQueuedTransfer");

            process_execute_ready_queued_transfer(accounts, data)
        }
        ESplInternalInstruction::ProcessTransferQueueTick => {
            debug_log!("Instruction: ProcessTransferQueueTick");

            process_transfer_queue_tick(accounts, data)
        }
        ESplInternalInstruction::DelegateShuttleFeePayer => shuttle_fee::delegate(accounts, data),
        ESplInternalInstruction::SponsoredWithdrawClose => {
            let (close_accounts, fee) = shuttle_fee::SponsoredClose::parse(accounts, data)?;
            process_async_shuttle_close(close_accounts, &[], Some(fee))
        }
        ESplInternalInstruction::TransferLamportsPda => {
            debug_log!("Instruction: TransferLamportsPda");

            process_transfer_lamports_pda(accounts, data)
        }
        ESplInternalInstruction::UndelegateLamportsPda => {
            debug_log!("Instruction: UndelegateLamportsPda");

            process_undelegate_lamports_pda(accounts, data)
        }
        ESplInternalInstruction::CloseLamportsPdaIntent => {
            debug_log!("Instruction: CloseLamportsPdaIntent");

            process_close_lamports_pda_intent(accounts, data)
        }
        ESplInternalInstruction::MarkTransferQueueRefillPending => {
            debug_log!("Instruction: MarkTransferQueueRefillPending");

            process_mark_transfer_queue_refill_pending(accounts, data)
        }
        ESplInternalInstruction::ExecuteTransferCallback => {
            debug_log!("Instruction: ExecuteTransferCallback");

            process_execute_transfer_callback(accounts, data)
        }
        ESplInternalInstruction::RefundOnFailureCallback => {
            debug_log!("Instruction: RefundOnFailureCallback");

            process_refund_on_failure_callback(accounts, data)
        }
    }
}
