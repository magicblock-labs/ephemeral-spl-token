#[cfg(feature = "logging")]
use alloc::string::ToString;

use dlp_api::compact::ClearText;
use ephemeral_rollups_pinocchio::consts::MAGIC_PROGRAM_ID;
use ephemeral_spl_interface::{
    args::{AsyncShuttleWithdrawArgs, AsyncShuttleWithdrawWithFeeArgs},
    debug_log,
    error::EphemeralSplError,
    require, require_eq_keys,
    state::{
        ephemeral_ata::EphemeralAta,
        load,
        transfer_queue::{queue_views, TransferQueue},
    },
};
use pinocchio::{error::ProgramError, AccountView, ProgramResult};
use solana_address::Address;
use solana_instruction::{AccountMeta, Instruction};
use wheels::layout::Decodable as _;

const TRANSFER_CHECKED_DISCRIMINATOR: u8 = 12;
/// Magic Program `CloseMagicAta` (bincode enum discriminant).
const CLOSE_MAGIC_ATA_DISCRIMINATOR: u32 = 26;

use crate::processor::internal::{
    get_associated_token_address, read_mint_decimals,
    shuttle_delegation::{
        build_async_shuttle_close_instruction, delegate_sponsored_shuttle_with_post_actions,
        prepare_sponsored_shuttle_delegation, AsyncShuttleCommonArgs, ShuttleClose,
    },
    validate_token_account,
};

struct AsyncShuttleWithdrawAccounts<'a> {
    pub(crate) payer_info: &'a AccountView,
    pub(crate) rent_pda_info: &'a AccountView,
    pub(crate) shuttle_info: &'a AccountView,
    pub(crate) shuttle_eata_info: &'a AccountView,
    pub(crate) shuttle_wallet_ata_info: &'a AccountView,
    pub(crate) owner_info: &'a AccountView,
    pub(crate) owner_program: &'a AccountView,
    pub(crate) buffer_acc: &'a AccountView,
    pub(crate) delegation_record: &'a AccountView,
    pub(crate) delegation_metadata: &'a AccountView,
    pub(crate) system_program: &'a AccountView,
    pub(crate) owner_token_info: &'a AccountView,
    pub(crate) mint_info: &'a AccountView,
    pub(crate) token_program_info: &'a AccountView,
}

///
/// Executes on:
///
/// Accounts:
///
///  0: [signer]            - Keypair : Payer.
///  1: [writable]          - PDA     : Rent PDA account.
///  2: [writable]          - PDA     : Shuttle metadata account.
///  3: [writable]          - PDA     : Shuttle EATA account.
///  4: [writable]          - SPL     : Shuttle wallet ATA account.
///  5: [signer]            - Keypair : Shuttle owner.
///  6: []                  - Program : Owner program.
///  7: [writable]          - PDA     : Buffer account.
///  8: [writable]          - PDA     : Delegation record account.
///  9: [writable]          - PDA     : Delegation metadata account.
/// 10: []                  - Program : Delegation program.
/// 11: []                  - SPL     : Associated token program.
/// 12: []                  - Builtin : System program.
/// 13: [writable]          - SPL     : Owner token account.
/// 14: []                  - SPL     : Mint account.
/// 15: []                  - SPL     : Token program.
/// 16: []                  - PDA     : Delegated transfer queue (`with_fee` only).
///
/// Instruction Data: AsyncShuttleWithdrawArgs (ix 26) or AsyncShuttleWithdrawWithFeeArgs (ix 37).
/// The fee goes to the queue vault ATA in the same ER transaction.
///
#[inline(never)]
pub fn process_async_shuttle_withdraw(
    accounts: &[AccountView],
    instruction_data: &[u8],
    with_fee: bool,
) -> ProgramResult {
    let [
        payer_info, // force multi-line
        rent_pda_info,
        shuttle_info,
        shuttle_eata_info,
        shuttle_wallet_ata_info,
        owner_info,
        owner_program,
        buffer_acc,
        delegation_record,
        delegation_metadata,
        _delegation_program,
        _associated_token_program,
        system_program,
        owner_token_info,
        mint_info,
        token_program_info,
        fee_accounts @ ..,
    ] = accounts else {
        return Err(ProgramError::NotEnoughAccountKeys);
    };

    let (shuttle_id, amount, validator, fee) = match (with_fee, fee_accounts) {
        (false, []) => {
            let args = AsyncShuttleWithdrawArgs::decode(instruction_data)?;
            (args.shuttle_id(), args.amount(), args.validator().copied(), None)
        }
        (true, [queue_info]) => {
            // A missing fee word historically returns InvalidInstructionData before layout decoding.
            require!(
                instruction_data.len() >= core::mem::size_of::<u64>(),
                ProgramError::InvalidInstructionData
            );
            let args = AsyncShuttleWithdrawWithFeeArgs::decode(instruction_data)?;
            (
                args.shuttle_id(),
                args.amount(),
                args.validator().copied(),
                Some((args.fee(), queue_info)),
            )
        }
        (true, []) => return Err(ProgramError::NotEnoughAccountKeys),
        _ => return Err(EphemeralSplError::TooManyAccountKeys.into()),
    };
    let fee = match fee {
        Some((fee, queue_info)) => {
            require!(fee > 0 && fee < amount, ProgramError::InvalidArgument);
            require!(
                queue_info.owned_by(&ephemeral_spl_interface::program::DELEGATION_PROGRAM_ID),
                ProgramError::InvalidAccountOwner
            );
            let (header, _) = queue_views(unsafe { queue_info.borrow_unchecked() })?;
            let queue = TransferQueue::derive_pda(mint_info.address(), &header.validator, header.bump)?;
            require_eq_keys!(&queue, queue_info.address(), ProgramError::InvalidSeeds);
            Some((
                fee,
                get_associated_token_address(&queue, mint_info.address(), token_program_info.address()),
            ))
        }
        None => None,
    };
    let shuttled_amount = amount - fee.map_or(0, |(fee, _)| fee);

    let accounts = AsyncShuttleWithdrawAccounts {
        payer_info,
        rent_pda_info,
        shuttle_info,
        shuttle_eata_info,
        shuttle_wallet_ata_info,
        owner_info,
        owner_program,
        buffer_acc,
        delegation_record,
        delegation_metadata,
        system_program,
        owner_token_info,
        mint_info,
        token_program_info,
    };

    let prepared = prepare_sponsored_shuttle_delegation(
        accounts.payer_info,
        accounts.rent_pda_info,
        accounts.shuttle_info,
        accounts.shuttle_eata_info,
        accounts.shuttle_wallet_ata_info,
        accounts.owner_info,
        accounts.mint_info,
        accounts.token_program_info,
        accounts.system_program,
        shuttle_id,
        0,
    )?;

    debug_log!(
        "Shuttle wallet ata: {}",
        accounts.shuttle_wallet_ata_info.address().to_string().as_str()
    );

    debug_log!("Shuttle: {}", accounts.shuttle_info.address().to_string().as_str());

    if prepared.already_delegated {
        // Revert duplicates so the sponsor pays setup only once.
        require!(fee.is_none(), ProgramError::AccountAlreadyInitialized);
        return Ok(());
    }

    validate_token_account(
        accounts.owner_token_info,
        &prepared.mint,
        Some(accounts.owner_info.address()),
        Some(accounts.token_program_info.address()),
    )?;
    validate_token_account(
        accounts.shuttle_wallet_ata_info,
        &prepared.mint,
        Some(accounts.shuttle_info.address()),
        Some(accounts.token_program_info.address()),
    )?;

    let decimals = read_mint_decimals(accounts.mint_info, accounts.token_program_info)?;
    // The close must come after the shuttle undelegation instruction: the
    // actions run as one ER transaction and the undelegation still validates
    // the owner token account, which the close removes once drained.
    let mut post_actions = alloc::vec![];
    if let Some((fee, queue_vault_token)) = fee {
        post_actions.push(transfer_owner_tokens_action(
            &accounts,
            &queue_vault_token,
            fee,
            decimals,
        ));
    }
    post_actions.extend([
        transfer_owner_tokens_action(
            &accounts,
            accounts.shuttle_wallet_ata_info.address(),
            shuttled_amount,
            decimals,
        ),
        build_async_shuttle_close_instruction(
            accounts.payer_info.address(),
            accounts.rent_pda_info.address(),
            accounts.shuttle_info.address(),
            accounts.shuttle_eata_info.address(),
            accounts.shuttle_wallet_ata_info.address(),
            accounts.owner_token_info.address(),
            accounts.token_program_info.address(),
            ShuttleClose::SponsoredWithdrawal {
                validator: validator.as_ref(),
            },
        ),
        close_magic_ata_source_action(&accounts),
    ]);

    // Shuttle has been initialized above
    let shuttle_eata = load::<EphemeralAta>(unsafe { accounts.shuttle_eata_info.borrow_unchecked() })?;

    delegate_sponsored_shuttle_with_post_actions(
        accounts.payer_info,
        accounts.rent_pda_info,
        accounts.shuttle_info,
        accounts.shuttle_eata_info,
        accounts.owner_info,
        accounts.owner_program,
        accounts.buffer_acc,
        accounts.delegation_record,
        accounts.delegation_metadata,
        accounts.system_program,
        AsyncShuttleCommonArgs {
            shuttle_id,
            total_amount: shuttled_amount,
            validator: validator.as_ref(),
        },
        &prepared.mint,
        shuttle_eata.bump,
        post_actions.cleartext(),
    )
}

/// Closes the owner's ER-side source account when it is a fully drained
/// Magic ATA; the Magic Program no-ops in every other case, so this
/// action is safe on eATA-backed and partial withdrawals alike.
fn close_magic_ata_source_action(accounts: &AsyncShuttleWithdrawAccounts<'_>) -> Instruction {
    Instruction {
        program_id: MAGIC_PROGRAM_ID,
        accounts: alloc::vec![
            AccountMeta::new_readonly(*accounts.owner_info.address(), true),
            AccountMeta::new(*accounts.owner_token_info.address(), false),
        ],
        data: CLOSE_MAGIC_ATA_DISCRIMINATOR.to_le_bytes().to_vec(),
    }
}

fn transfer_owner_tokens_action(
    accounts: &AsyncShuttleWithdrawAccounts<'_>,
    destination: &Address,
    amount: u64,
    decimals: u8,
) -> Instruction {
    let mut data = alloc::vec![TRANSFER_CHECKED_DISCRIMINATOR];
    data.extend_from_slice(&amount.to_le_bytes());
    data.push(decimals);

    Instruction {
        program_id: *accounts.token_program_info.address(),
        accounts: alloc::vec![
            AccountMeta::new(*accounts.owner_token_info.address(), false),
            AccountMeta::new_readonly(*accounts.mint_info.address(), false),
            AccountMeta::new(*destination, false),
            AccountMeta::new_readonly(*accounts.owner_info.address(), true),
        ],
        data,
    }
}
