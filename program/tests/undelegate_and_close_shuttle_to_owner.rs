use ephemeral_spl_interface::{
    instruction,
    state::{shuttle_ephemeral_ata::ShuttleMetadata, stash::StashPda},
    ID as PROGRAM,
};
use serial_test::serial;
use solana_account::AccountSharedData;
use solana_instruction::{AccountMeta, Instruction};
use solana_program_pack::Pack;
use solana_program_test::{tokio, ProgramTestContext};
use solana_pubkey::Pubkey;
use solana_signer::Signer;
use solana_transaction::{InstructionError, Transaction, TransactionError};
use spl_token_interface::state::{Account as SplAccount, AccountState};

mod common;
mod utils;

use common::magic_mock::{self, take_captured_intent_bundles};

const DECIMALS: u8 = 6;
const SHUTTLE_ID: u32 = u32::MAX;

struct Fixture {
    context: ProgramTestContext,
    payer_kp: solana_keypair::Keypair,
    mint: Pubkey,
    owner: Pubkey,
    shuttle_metadata: Pubkey,
    shuttle_eata: Pubkey,
    shuttle_wallet_ata: Pubkey,
    refund_token: Pubkey,
}

async fn setup_with_owner(label: &str, off_curve: bool) -> Fixture {
    let mut context = utils::start_program_test_with(PROGRAM, magic_mock::add_mock).await;
    let payer_kp = utils::fixed_payer_keypair();
    let payer = payer_kp.pubkey();
    let mint_kp = utils::test_keypair(&format!("{label}::mint"));
    let mint = mint_kp.pubkey();

    let tokens = utils::setup_mint_and_token_accounts(&mut context, &payer_kp, &mint_kp, DECIMALS, 0, 1).await;
    let owner = if off_curve {
        StashPda::find_pda(&payer, &mint).0
    } else {
        payer
    };
    let (shuttle_metadata, _) = ShuttleMetadata::find_pda(&owner, &mint, SHUTTLE_ID);
    let (shuttle_eata, _) = utils::derive_shuttle_eata(PROGRAM, shuttle_metadata, mint);
    let shuttle_wallet_ata = utils::derive_associated_token_address(shuttle_metadata, mint);

    let mut data = instruction::ESplInstruction::InitializeShuttle.to_vec();
    data.extend_from_slice(&SHUTTLE_ID.to_le_bytes());
    let init = Instruction {
        program_id: PROGRAM,
        accounts: vec![
            AccountMeta::new_readonly(payer, true),
            AccountMeta::new(shuttle_metadata, false),
            AccountMeta::new(shuttle_eata, false),
            AccountMeta::new(shuttle_wallet_ata, false),
            AccountMeta::new_readonly(owner, false),
            AccountMeta::new_readonly(mint, false),
            AccountMeta::new_readonly(spl_token_interface::ID, false),
            AccountMeta::new_readonly(utils::associated_token_program_id(), false),
            AccountMeta::new_readonly(solana_system_interface::program::ID, false),
        ],
        data,
    };
    let tx = Transaction::new_signed_with_payer(&[init], Some(&payer), &[&payer_kp], context.last_blockhash);
    context.banks_client.process_transaction(tx).await.unwrap();

    Fixture {
        context,
        payer_kp,
        mint,
        owner,
        shuttle_metadata,
        shuttle_eata,
        shuttle_wallet_ata,
        refund_token: tokens.user_tokens[0],
    }
}

async fn setup(label: &str) -> Fixture {
    setup_with_owner(label, false).await
}

fn undelegate_and_close_ix(fixture: &Fixture, shuttle_eata: Pubkey) -> Instruction {
    let payer = fixture.payer_kp.pubkey();
    Instruction {
        program_id: PROGRAM,
        accounts: vec![
            AccountMeta::new_readonly(payer, true),
            AccountMeta::new_readonly(payer, false),
            AccountMeta::new_readonly(fixture.shuttle_metadata, false),
            AccountMeta::new_readonly(shuttle_eata, false),
            AccountMeta::new(fixture.shuttle_wallet_ata, false),
            AccountMeta::new_readonly(fixture.refund_token, false),
            AccountMeta::new_readonly(spl_token_interface::ID, false),
            AccountMeta::new(utils::magic_context_id(), false),
            AccountMeta::new_readonly(utils::magic_program_id(), false),
        ],
        data: instruction::ESplInstruction::AsyncShuttleClose.to_vec(),
    }
}

async fn send(fixture: &mut Fixture, ix: Instruction) -> Result<(), TransactionError> {
    let payer = fixture.payer_kp.pubkey();
    let blockhash = fixture.context.banks_client.get_latest_blockhash().await.unwrap();
    let tx = Transaction::new_signed_with_payer(&[ix], Some(&payer), &[&fixture.payer_kp], blockhash);
    fixture
        .context
        .banks_client
        .process_transaction(tx)
        .await
        .map_err(|e| e.unwrap())
}

/// A reused shuttle address can reach the ER while it still holds the previous
/// round's closed shuttle EATA. The undelegation must not depend on that copy.
#[tokio::test]
#[serial]
async fn undelegate_and_close_shuttle_ignores_a_stale_closed_shuttle_eata() {
    let mut fixture = setup("undelegate_and_close_shuttle_stale_eata").await;
    fixture
        .context
        .set_account(&fixture.shuttle_eata, &AccountSharedData::default());
    take_captured_intent_bundles(utils::magic_program_id());

    let ix = undelegate_and_close_ix(&fixture, fixture.shuttle_eata);
    send(&mut fixture, ix).await.unwrap();

    let bundles = take_captured_intent_bundles(utils::magic_program_id());
    assert_eq!(bundles.len(), 1, "expected exactly one intent bundle");
    let undelegate = bundles[0]
        .args
        .commit_and_undelegate
        .as_ref()
        .expect("the shuttle wallet ATA must be committed and undelegated");
    let committed: Vec<Pubkey> = undelegate
        .committed_accounts_indices()
        .iter()
        .map(|&i| bundles[0].schedule_accounts[i as usize])
        .collect();
    assert_eq!(committed, vec![fixture.shuttle_wallet_ata]);
}

/// Without reading the shuttle EATA, its address stays bound to the shuttle and the
/// mint of the shuttle wallet ATA.
#[tokio::test]
#[serial]
async fn undelegate_and_close_shuttle_rejects_a_foreign_shuttle_eata() {
    let mut fixture = setup("undelegate_and_close_shuttle_foreign_eata").await;
    take_captured_intent_bundles(utils::magic_program_id());

    let foreign = utils::test_pubkey("undelegate_and_close_shuttle_foreign_eata::eata");
    let ix = undelegate_and_close_ix(&fixture, foreign);
    assert_eq!(
        send(&mut fixture, ix).await.unwrap_err(),
        TransactionError::InstructionError(0, InstructionError::InvalidSeeds)
    );
    assert!(take_captured_intent_bundles(utils::magic_program_id()).is_empty());
}

/// For an off-curve shuttle owner (such as a stash PDA), AsyncShuttleClose must
/// require the canonical ATA before committing/undelegating the shuttle.
#[tokio::test]
#[serial]
async fn undelegate_and_close_shuttle_requires_canonical_ata_for_off_curve_owner() {
    let mut fixture = setup_with_owner("undelegate_off_curve", true).await;
    let canonical_ata = utils::derive_associated_token_address(fixture.owner, fixture.mint);
    let non_canonical = utils::test_pubkey("undelegate_off_curve::non_canonical_token");

    for token_acc in [canonical_ata, non_canonical] {
        let mut buf = vec![0u8; SplAccount::LEN];
        SplAccount {
            mint: fixture.mint,
            owner: fixture.owner,
            state: AccountState::Initialized,
            ..SplAccount::default()
        }
        .pack_into_slice(&mut buf);
        fixture.context.set_account(
            &token_acc,
            &AccountSharedData::from(solana_account::Account {
                lamports: 1_000_000_000,
                data: buf,
                owner: spl_token_interface::ID,
                executable: false,
                rent_epoch: 0,
            }),
        );
    }

    take_captured_intent_bundles(utils::magic_program_id());
    fixture.refund_token = non_canonical;
    let bad_ix = undelegate_and_close_ix(&fixture, fixture.shuttle_eata);
    assert_eq!(
        send(&mut fixture, bad_ix).await.unwrap_err(),
        TransactionError::InstructionError(0, InstructionError::InvalidSeeds)
    );
    assert!(take_captured_intent_bundles(utils::magic_program_id()).is_empty());

    fixture.refund_token = canonical_ata;
    let good_ix = undelegate_and_close_ix(&fixture, fixture.shuttle_eata);
    send(&mut fixture, good_ix).await.unwrap();
    assert_eq!(take_captured_intent_bundles(utils::magic_program_id()).len(), 1);
}
