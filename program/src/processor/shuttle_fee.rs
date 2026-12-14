use ephemeral_rollups_pinocchio::{
    consts::{MAGIC_CONTEXT_ID, MAGIC_PROGRAM_ID},
    instruction::DelegateAccountCpiBuilder,
    pda::magic_fee_vault_pda_from_validator,
    types::DelegateConfig,
};
use ephemeral_spl_interface::{require, require_eq_keys};
use pinocchio::{
    cpi::Seed,
    error::ProgramError,
    sysvars::{rent::Rent, Sysvar},
    AccountView, Address, ProgramResult,
};
use solana_instruction::{AccountMeta, Instruction};

use crate::{instruction::ESplInternalInstruction, processor::internal::rent_pda::RENT_PDA};

const FEE_PAYER_SEED: &[u8] = b"shuttle-close-fee";

fn fee_payer(validator: &Address) -> (Address, u8) {
    Address::find_program_address(&[FEE_PAYER_SEED, validator.as_ref()], &crate::ID)
}

/// The operator funds this zero-data PDA before delegating it. Both operations
/// can be submitted in one base transaction. The PDA can only sign inside eSPL.
pub(crate) fn delegate(accounts: &[AccountView], data: &[u8]) -> ProgramResult {
    let [operator, payer, owner_program, buffer, record, metadata, dlp, system] = accounts else {
        return Err(ProgramError::NotEnoughAccountKeys);
    };
    let validator = Address::new_from_array(data.try_into().map_err(|_| ProgramError::InvalidInstructionData)?);
    let (expected, bump) = fee_payer(&validator);
    require_eq_keys!(payer.address(), &expected, ProgramError::InvalidSeeds);
    require_eq_keys!(owner_program.address(), &crate::ID, ProgramError::IncorrectProgramId);
    require_eq_keys!(
        dlp.address(),
        &ephemeral_spl_interface::program::DELEGATION_PROGRAM_ID,
        ProgramError::IncorrectProgramId
    );
    require_eq_keys!(
        system.address(),
        &pinocchio_system::ID,
        ProgramError::IncorrectProgramId
    );
    require!(operator.is_signer(), ProgramError::MissingRequiredSignature);
    require!(
        payer.owned_by(&pinocchio_system::ID) && payer.data_len() == 0,
        ProgramError::InvalidAccountData
    );
    require!(
        payer.lamports() > Rent::get()?.try_minimum_balance(0)?,
        ProgramError::InsufficientFunds
    );

    DelegateAccountCpiBuilder::new(operator, payer, owner_program, buffer, record, metadata, system)
        .seeds(&[FEE_PAYER_SEED, validator.as_ref()])
        .bump(bump)
        .config(DelegateConfig {
            validator: Some(validator),
            ..DelegateConfig::default()
        })
        .invoke_with_any_validator()
}

/// Only generated withdrawals carry the rent PDA's signature through DLP.
pub(crate) fn authorize_close(mut close: Instruction, validator: Option<&Address>) -> Instruction {
    let default_validator = Address::new_from_array(dlp_api::consts::DEFAULT_VALIDATOR_IDENTITY.to_bytes());
    let validator = validator.unwrap_or(&default_validator);
    close.accounts[1].is_signer = true;
    close.accounts.push(AccountMeta::new(fee_payer(validator).0, false));
    close
        .accounts
        .push(AccountMeta::new(magic_fee_vault_pda_from_validator(validator), false));
    close.data = ESplInternalInstruction::SponsoredWithdrawClose.with_data(validator.as_ref());
    close
}

pub(crate) struct SponsoredClose<'a> {
    pub payer: &'a AccountView,
    pub vault: &'a AccountView,
    validator: Address,
    bump: [u8; 1],
}

impl<'a> SponsoredClose<'a> {
    pub fn parse(accounts: &'a [AccountView], data: &[u8]) -> Result<(&'a [AccountView], Self), ProgramError> {
        let [_, rent, _, _, _, _, _, context, magic, payer, vault] = accounts else {
            return Err(ProgramError::NotEnoughAccountKeys);
        };
        require_eq_keys!(rent.address(), &RENT_PDA, ProgramError::IncorrectAuthority);
        require!(rent.is_signer(), ProgramError::MissingRequiredSignature);
        require_eq_keys!(magic.address(), &MAGIC_PROGRAM_ID, ProgramError::IncorrectProgramId);
        require_eq_keys!(context.address(), &MAGIC_CONTEXT_ID, ProgramError::InvalidArgument);
        let validator = Address::new_from_array(data.try_into().map_err(|_| ProgramError::InvalidInstructionData)?);
        let (expected, bump) = fee_payer(&validator);
        require_eq_keys!(payer.address(), &expected, ProgramError::InvalidSeeds);
        require!(payer.owned_by(&crate::ID), ProgramError::InvalidAccountOwner);
        require_eq_keys!(
            vault.address(),
            &magic_fee_vault_pda_from_validator(&validator),
            ProgramError::InvalidSeeds
        );
        require!(
            payer.is_writable() && vault.is_writable(),
            ProgramError::InvalidArgument
        );
        Ok((
            &accounts[..9],
            Self {
                payer,
                vault,
                validator,
                bump: [bump],
            },
        ))
    }

    /// Roll back the schedule and debit together if the close would consume rent.
    pub fn check_rent_reserve(&self) -> ProgramResult {
        require!(
            self.payer.lamports() >= Rent::get()?.try_minimum_balance(0)?,
            ProgramError::InsufficientFunds
        );
        Ok(())
    }

    pub fn signer_seeds(&self) -> [Seed<'_>; 3] {
        [
            Seed::from(FEE_PAYER_SEED),
            Seed::from(self.validator.as_ref()),
            Seed::from(&self.bump),
        ]
    }
}
