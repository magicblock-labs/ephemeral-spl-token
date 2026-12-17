use ephemeral_rollups_pinocchio::{
    consts::{MAGIC_CONTEXT_ID, MAGIC_PROGRAM_ID},
    pda::magic_fee_vault_pda_from_validator,
};
use ephemeral_spl_interface::{require, require_eq_keys};
use pinocchio::{
    cpi::Seed,
    error::ProgramError,
    sysvars::{rent::Rent, Sysvar},
    AccountView, Address, ProgramResult,
};

use crate::processor::internal::rent_pda::RENT_PDA;

pub(crate) const FEE_PAYER_SEED: &[u8] = b"shuttle-close-fee";

pub(crate) fn fee_payer(validator: &Address) -> (Address, u8) {
    Address::find_program_address(&[FEE_PAYER_SEED, validator.as_ref()], &crate::ID)
}

pub(crate) struct SponsoredClose<'a> {
    pub payer: &'a AccountView,
    pub vault: &'a AccountView,
    validator: Address,
    bump: [u8; 1],
}

impl<'a> SponsoredClose<'a> {
    pub(crate) fn parse(accounts: &'a [AccountView], validator: Address) -> Result<Self, ProgramError> {
        let [_, rent, _, _, _, _, _, context, magic, payer, vault] = accounts else {
            return Err(ProgramError::NotEnoughAccountKeys);
        };
        require_eq_keys!(rent.address(), &RENT_PDA, ProgramError::IncorrectAuthority);
        require!(rent.is_signer(), ProgramError::MissingRequiredSignature);
        require_eq_keys!(magic.address(), &MAGIC_PROGRAM_ID, ProgramError::IncorrectProgramId);
        require_eq_keys!(context.address(), &MAGIC_CONTEXT_ID, ProgramError::InvalidArgument);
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
        Ok(Self {
            payer,
            vault,
            validator,
            bump: [bump],
        })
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
