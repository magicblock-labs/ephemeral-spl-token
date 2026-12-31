import { readFileSync } from "node:fs";

import {
  DELEGATION_PROGRAM_ID,
  EPHEMERAL_SPL_TOKEN_PROGRAM_ID as program,
  delegateBufferPdaFromDelegatedAccountAndOwnerProgram,
  delegationMetadataPdaFromDelegatedAccount,
  delegationRecordPdaFromDelegatedAccount,
} from "@magicblock-labs/ephemeral-rollups-sdk";
import {
  Connection, Keypair, PublicKey, SystemProgram, Transaction, TransactionInstruction, sendAndConfirmTransaction,
} from "@solana/web3.js";

const [baseUrl, validatorId, keypairFile, funding] = process.argv.slice(2);
if (!funding || process.argv.length !== 6) {
  console.error("Usage: node scripts/provision-shuttle-fee-payer.js BASE_RPC VALIDATOR OPERATOR_KEYPAIR LAMPORTS");
  process.exit(baseUrl === "--help" ? 0 : 1);
}

const connection = new Connection(baseUrl, "confirmed");
const validator = new PublicKey(validatorId);
const [payer] = PublicKey.findProgramAddressSync([Buffer.from("shuttle-close-fee"), validator.toBuffer()], program);
const lamports = BigInt(funding);
const reserve = await connection.getMinimumBalanceForRentExemption(0);
if (lamports <= BigInt(reserve) || lamports > 0xffffffffffffffffn) {
  throw new Error(`LAMPORTS must exceed the ${reserve}-lamport rent reserve and fit a u64`);
}
const operator = Keypair.fromSecretKey(Uint8Array.from(JSON.parse(readFileSync(keypairFile, "utf8"))));
const writable = pubkey => ({ pubkey, isWritable: true, isSigner: false });
const readonly = pubkey => ({ pubkey, isWritable: false, isSigner: false });
const delegate = new TransactionInstruction({
  programId: program,
  keys: [
    { pubkey: operator.publicKey, isWritable: true, isSigner: true },
    writable(payer), readonly(program),
    writable(delegateBufferPdaFromDelegatedAccountAndOwnerProgram(payer, program)),
    writable(delegationRecordPdaFromDelegatedAccount(payer)),
    writable(delegationMetadataPdaFromDelegatedAccount(payer)),
    readonly(DELEGATION_PROGRAM_ID), readonly(SystemProgram.programId),
  ],
  data: Buffer.concat([Buffer.from([210]), validator.toBuffer()]),
});
const tx = new Transaction().add(SystemProgram.transfer({ fromPubkey: operator.publicKey, toPubkey: payer, lamports }), delegate);
const signature = await sendAndConfirmTransaction(connection, tx, [operator], { commitment: "confirmed" });
console.log(`Shuttle close fee payer ${payer.toBase58()} delegated to ${validatorId} in ${signature}`);
