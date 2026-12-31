use dlp_api::{
    args::{MaybeEncryptedAccountMeta, MaybeEncryptedPubkey, PostDelegationActions},
    state::DelegationRecord,
};
use ephemeral_rollups_pinocchio::pda::{
    delegate_buffer_pda_from_delegated_account_and_owner_program, delegation_metadata_pda_from_delegated_account,
    delegation_record_pda_from_delegated_account,
};
use ephemeral_spl_interface::{
    args::ExecuteScheduledPrivateTransferArgs,
    consts::{SPONSORED_SHUTTLE_DELEGATION_SETUP_LAMPORTS, SPONSORED_SHUTTLE_PRIVATE_TRANSFER_EXTRA_LAMPORTS},
    instruction::ESplInstruction,
    state::{
        ephemeral_ata::EphemeralAta,
        shuttle_ephemeral_ata::ShuttleMetadata,
        stash::StashPda,
        transfer_queue::{TransferQueue, TransferQueueHeader, HEADER_LEN, TRANSFER_QUEUE_VERSION},
    },
    ID as PROGRAM,
};
use hydra_api::{state::load_crank_mut, CRANK_HEADER_SIZE, CRANK_SEED_PREFIX};
use solana_account::Account;
use solana_instruction::{AccountMeta, Instruction};
use solana_program::rent::Rent;
use solana_program_pack::Pack;
use solana_program_test::tokio;
use solana_pubkey::Pubkey;
use solana_signer::Signer;
use solana_transaction::{InstructionError, Transaction, TransactionError};
use spl_token_interface::state::{Account as SplAccount, AccountState};
use wheels::layout::Encodable as _;

mod utils;

fn crank_account(rent_pda: Pubkey, seed: [u8; 32], scheduled: &Instruction) -> Account {
    let mut data = vec![0; CRANK_HEADER_SIZE];
    data.extend((scheduled.accounts.len() as u16).to_le_bytes());
    for meta in &scheduled.accounts {
        data.push(if meta.is_writable { 2 } else { 0 });
        data.extend(meta.pubkey.to_bytes());
    }
    data.extend(PROGRAM.to_bytes());
    data.extend((scheduled.data.len() as u16).to_le_bytes());
    data.extend(&scheduled.data);
    let region_len = (data.len() - CRANK_HEADER_SIZE) as u16;
    let header = unsafe { load_crank_mut(&mut data).unwrap() };
    header.authority = rent_pda.to_bytes();
    header.seed = seed;
    header.set_region_len(region_len);
    header.authority_signer = 1;
    Account {
        lamports: 1_000_000_000,
        data,
        owner: hydra_api::ID,
        executable: false,
        rent_epoch: 0,
    }
}

/// ix 30 only runs the instruction its crank scheduled.
#[tokio::test]
async fn execute_scheduled_private_transfer_rejects_unscheduled_ix() {
    let (user, mint, shuttle_id) = (utils::test_pubkey("user"), utils::test_pubkey("mint"), 7u32);
    let (stash, stash_bump) = StashPda::find_pda(&user, &mint);
    let (rent_pda, _) = Pubkey::find_program_address(&[b"rent"], &PROGRAM);
    let mut seed = stash.to_bytes();
    seed[..4].copy_from_slice(&shuttle_id.to_le_bytes());
    let (crank, _) = Pubkey::find_program_address(&[CRANK_SEED_PREFIX, &seed], &hydra_api::ID);

    let key = |slot: usize| match slot {
        0 | 5 => stash,
        1 => rent_pda,
        6 => PROGRAM,
        13 => mint,
        14 => spl_token_interface::ID,
        16 => utils::derive_associated_token_address(stash, mint),
        20 => crank,
        _ => utils::test_pubkey(&format!("slot-{slot}")),
    };
    let metas: Vec<_> = (0..21)
        .map(|slot| match slot {
            6 | 10..=15 => AccountMeta::new_readonly(key(slot), false),
            _ => AccountMeta::new(key(slot), false),
        })
        .collect();
    let args = ExecuteScheduledPrivateTransferArgs {
        user,
        stash_bump,
        shuttle_id,
        validator: utils::test_pubkey("validator"),
        encrypted_destination: [1; 80],
        encrypted_data_suffix: vec![2; 16],
    };
    let scheduled = Instruction {
        program_id: PROGRAM,
        accounts: metas,
        data: ESplInstruction::ExecuteScheduledPrivateTransfer.with_data(&args.encode().unwrap()),
    };

    let context = utils::start_program_test_with(PROGRAM, |pt| {
        pt.add_account(crank, crank_account(rent_pda, seed, &scheduled));
    })
    .await;
    let payer = utils::fixed_payer_keypair();
    let send = |ix: Instruction| {
        let tx = Transaction::new_signed_with_payer(&[ix], Some(&payer.pubkey()), &[&payer], context.last_blockhash);
        context.banks_client.process_transaction(tx)
    };

    let mut other_data = scheduled.clone();
    other_data.data = ESplInstruction::ExecuteScheduledPrivateTransfer.with_data(
        &ExecuteScheduledPrivateTransferArgs {
            encrypted_destination: [9; 80],
            ..args
        }
        .encode()
        .unwrap(),
    );
    let mut other_account = scheduled.clone();
    other_account.accounts[18].pubkey = utils::test_pubkey("other-queue");
    for mismatched in [other_data, other_account] {
        assert_eq!(
            send(mismatched).await.unwrap_err().unwrap(),
            TransactionError::InstructionError(0, InstructionError::InvalidInstructionData)
        );
    }

    // The scheduled ix itself still runs (empty stash: closes and returns).
    send(scheduled).await.unwrap();
}

/// A non-empty scheduled private transfer delegates a 16-account
/// `DepositAndQueueTransfer` that records `user` (not `StashPda`) as the
/// receipt/refund source.
#[tokio::test]
async fn execute_scheduled_private_transfer_routes_receipt_and_refund_to_user() {
    let payer = utils::fixed_payer_keypair();
    let user = utils::test_pubkey("sched_refund::user");
    let mint_kp = utils::test_keypair("sched_refund::mint");
    let mint = mint_kp.pubkey();
    let validator = utils::test_pubkey("sched_refund::validator");
    let shuttle_id = 11u32;

    let (stash, stash_bump) = StashPda::find_pda(&user, &mint);
    let (rent_pda, _) = Pubkey::find_program_address(&[b"rent"], &PROGRAM);
    let (shuttle, _) = ShuttleMetadata::find_pda(&stash, &mint, shuttle_id);
    let (shuttle_eata, _) = EphemeralAta::find_pda(&shuttle, &mint);
    let shuttle_wallet_ata = utils::derive_associated_token_address(shuttle, mint);
    let buffer = Pubkey::new_from_array(
        delegate_buffer_pda_from_delegated_account_and_owner_program(
            &shuttle_eata.to_bytes().into(),
            &PROGRAM.to_bytes().into(),
        )
        .to_bytes(),
    );
    let delegation_record = Pubkey::new_from_array(
        delegation_record_pda_from_delegated_account(&shuttle_eata.to_bytes().into()).to_bytes(),
    );
    let delegation_metadata = Pubkey::new_from_array(
        delegation_metadata_pda_from_delegated_account(&shuttle_eata.to_bytes().into()).to_bytes(),
    );
    let vault = utils::derive_pdas(PROGRAM, user, mint).vault;
    let vault_ata = utils::derive_associated_token_address(vault, mint);
    let stash_ata = utils::derive_associated_token_address(stash, mint);
    let user_ata = utils::derive_associated_token_address(user, mint);
    let (queue, queue_bump) = TransferQueue::find_pda(&mint, &validator);

    let mut seed = stash.to_bytes();
    seed[..4].copy_from_slice(&shuttle_id.to_le_bytes());
    let (crank, _) = Pubkey::find_program_address(&[CRANK_SEED_PREFIX, &seed], &hydra_api::ID);

    let mut encrypted_destination = [0u8; 80];
    encrypted_destination[..3].copy_from_slice(&[0x34, 0x12, 0x00]); // group_id = 0x1234
    let group_id = 0x1234u32;

    let accounts = [
        stash,
        rent_pda,
        shuttle,
        shuttle_eata,
        shuttle_wallet_ata,
        stash,
        PROGRAM,
        buffer,
        delegation_record,
        delegation_metadata,
        utils::delegation_program_id(),
        utils::associated_token_program_id(),
        solana_system_interface::program::ID,
        mint,
        spl_token_interface::ID,
        vault,
        stash_ata,
        vault_ata,
        queue,
        user_ata,
        crank,
    ]
    .into_iter()
    .enumerate()
    .map(|(slot, key)| match slot {
        6 | 10..=15 => AccountMeta::new_readonly(key, false),
        _ => AccountMeta::new(key, false),
    })
    .collect();
    let args = ExecuteScheduledPrivateTransferArgs {
        user,
        stash_bump,
        shuttle_id,
        validator,
        encrypted_destination,
        encrypted_data_suffix: vec![2; 16],
    };
    let scheduled = Instruction {
        program_id: PROGRAM,
        accounts,
        data: ESplInstruction::ExecuteScheduledPrivateTransfer.with_data(&args.encode().unwrap()),
    };

    let mut queue_data = vec![0u8; HEADER_LEN];
    let qh = TransferQueueHeader {
        version: TRANSFER_QUEUE_VERSION,
        bump: queue_bump,
        mint,
        validator,
        ..bytemuck::Zeroable::zeroed()
    };
    queue_data[..HEADER_LEN].copy_from_slice(bytemuck::bytes_of(&qh));

    let mut stash_ata_data = vec![0u8; SplAccount::LEN];
    SplAccount {
        mint,
        owner: stash,
        amount: 100_000,
        state: AccountState::Initialized,
        ..SplAccount::default()
    }
    .pack_into_slice(&mut stash_ata_data);

    let mut context = utils::start_program_test_with(PROGRAM, |pt| {
        pt.add_account(crank, crank_account(rent_pda, seed, &scheduled));
        for (addr, lamports, data, owner) in [
            (rent_pda, 1_000_000_000, vec![], solana_system_interface::program::ID),
            (
                stash,
                SPONSORED_SHUTTLE_DELEGATION_SETUP_LAMPORTS + SPONSORED_SHUTTLE_PRIVATE_TRANSFER_EXTRA_LAMPORTS,
                vec![],
                solana_system_interface::program::ID,
            ),
            (queue, 1_000_000_000, queue_data, utils::delegation_program_id()),
            (
                stash_ata,
                Rent::default().minimum_balance(SplAccount::LEN),
                stash_ata_data,
                spl_token_interface::ID,
            ),
        ] {
            pt.add_account(
                addr,
                Account {
                    lamports,
                    data,
                    owner,
                    executable: false,
                    rent_epoch: 0,
                },
            );
        }
    })
    .await;

    utils::setup_mint_and_token_accounts(&mut context, &payer, &mint_kp, 6, 0, 1).await;
    let init_vault = Instruction {
        program_id: PROGRAM,
        accounts: vec![
            AccountMeta::new(vault, false),
            AccountMeta::new(payer.pubkey(), true),
            AccountMeta::new_readonly(mint, false),
            AccountMeta::new(EphemeralAta::find_pda(&vault, &mint).0, false),
            AccountMeta::new(vault_ata, false),
            AccountMeta::new_readonly(spl_token_interface::ID, false),
            AccountMeta::new_readonly(utils::associated_token_program_id(), false),
            AccountMeta::new_readonly(solana_system_interface::program::ID, false),
        ],
        data: ESplInstruction::InitializeGlobalVault.to_vec(),
    };
    let bh = context.banks_client.get_latest_blockhash().await.unwrap();
    let tx = Transaction::new_signed_with_payer(&[init_vault, scheduled], Some(&payer.pubkey()), &[&payer], bh);
    context.banks_client.process_transaction(tx).await.unwrap();

    let rec = context
        .banks_client
        .get_account(delegation_record)
        .await
        .unwrap()
        .unwrap();
    let payload = &rec.data[DelegationRecord::size_with_discriminator()..];
    let actions = <PostDelegationActions as borsh::BorshDeserialize>::deserialize(&mut &payload[..]).unwrap();

    // DepositAndQueueTransfer is inserted at index 1 in the bundle.
    let deposit_ix = &actions.instructions[1];
    assert_eq!(deposit_ix.accounts.len(), 16);

    let key_at = |slot: usize| -> [u8; 32] {
        let MaybeEncryptedAccountMeta::ClearText(meta) = &deposit_ix.accounts[slot] else {
            panic!("slot {slot} must be cleartext");
        };
        let idx = meta.key() as usize;
        if idx < actions.inserted_signers as usize {
            actions.signers[idx]
        } else {
            match &actions.non_signers[idx - actions.inserted_signers as usize] {
                MaybeEncryptedPubkey::ClearText(pk) => *pk,
                MaybeEncryptedPubkey::Encrypted(_) => panic!("slot {slot} must be cleartext pubkey"),
            }
        }
    };

    let (expected_receipt, _) = utils::derive_group_receipt(queue, user, group_id);
    let expected_permission = utils::derive_group_receipt_permission(expected_receipt);
    assert_eq!(key_at(6), stash.to_bytes(), "user_authority must remain stash PDA");
    assert_eq!(
        key_at(9),
        expected_receipt.to_bytes(),
        "group receipt must derive from user"
    );
    assert_eq!(
        key_at(12),
        expected_permission.to_bytes(),
        "permission must derive from user receipt"
    );
    assert_eq!(
        key_at(15),
        user.to_bytes(),
        "slot 15 must carry user as refund/receipt source"
    );
}
