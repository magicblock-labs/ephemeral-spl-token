use ephemeral_rollups_pinocchio::{instruction::DelegateAccountCpiBuilder, types::DelegateConfig};
use ephemeral_spl_interface::{args::DelegateShuttleFeePayerArgs, require, require_eq_keys};
use pinocchio::{
    error::ProgramError,
    sysvars::{rent::Rent, Sysvar},
    AccountView, ProgramResult,
};
use wheels::layout::Decodable as _;

use crate::processor::internal::shuttle_fee::{fee_payer, FEE_PAYER_SEED};

/// The operator funds this zero-data PDA before delegating it. Both operations
/// can be submitted in one base transaction. The PDA can only sign inside eSPL.
pub(crate) fn process_delegate_shuttle_fee_payer(accounts: &[AccountView], data: &[u8]) -> ProgramResult {
    let [operator, payer, owner_program, buffer, record, metadata, dlp, system] = accounts else {
        return Err(ProgramError::NotEnoughAccountKeys);
    };
    let args = DelegateShuttleFeePayerArgs::decode(data).map_err(|_| ProgramError::InvalidInstructionData)?;
    let validator = args.validator();
    let (expected, bump) = fee_payer(validator);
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
            validator: Some(*validator),
            ..DelegateConfig::default()
        })
        .invoke_with_any_validator()
}
