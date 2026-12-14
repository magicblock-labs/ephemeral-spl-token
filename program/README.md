# Ephemeral SPL Token program

The on-chain program manages vault-backed ephemeral balances and coordinates
transfers between Solana and MagicBlock Ephemeral Rollups. It is built with
Pinocchio and exposes its shared Rust types through `ephemeral-spl-interface` in
[`interface`](../interface/src/lib.rs).

**Program ID** · `SPLxh1LVZzEkX99H6rqYizhytLWPZVV296zyYDPagv2`

Declared in [`interface/src/lib.rs`](../interface/src/lib.rs).

## Account model

| Account | Role |
| :-- | :-- |
| [Global vault](../interface/src/state/global_vault.rs) | Per-mint PDA identifying the token account that holds vault funds. |
| [Ephemeral ATA](../interface/src/state/ephemeral_ata.rs) | Owner-and-mint PDA recording an ephemeral balance; distinct from an SPL token account. |
| [Shuttle](../interface/src/state/shuttle_ephemeral_ata.rs) | Temporary state for an owner, mint, and shuttle ID; used with an eATA and wallet ATA to move funds across the delegation boundary. |
| [Transfer queue](../interface/src/state/transfer_queue.rs) | Mint-and-validator PDA holding delayed transfers for automated settlement. |
| [Stealth pool](../interface/src/state/stealth_pool.rs) | Handle-derived destination state whose keys are managed in delegated execution. |
| [Rent PDA](src/processor/internal/rent_pda.rs) | Shared sponsor for account setup and automated flows; receives sponsored rent refunds during cleanup. |

## Transfer lifecycle

### Deposits and withdrawals

A deposit transfers SPL tokens into the vault and credits a program-owned eATA.
A withdrawal debits that balance and releases tokens from the vault. Delegation
makes ephemeral state available for rollup execution; committing and undelegating
returns control to the base chain.

### Shuttle flows

Shuttle flows combine setup, vault deposits or withdrawals, delegation, and
post-delegation actions. A merge moves shuttle wallet tokens into the destination
token account; cleanup and base-chain settlement are separate actions.

Before enabling shuttle withdrawals, provision one close fee payer per validator.
From the repository root, run the following command with the base RPC URL, ER
validator identity, operator keypair path and initial funding in lamports.

```sh
node api/scripts/provision-shuttle-fee-payer.js "$BASE_RPC" "$VALIDATOR" "$OPERATOR_KEYPAIR" "$LAMPORTS"
```

The command funds and delegates the printed address in one transaction. Monitor
its SOL balance on that ER and replenish it by transferring SOL to the same
address on the ER from a funded, delegated wallet. Each withdrawal uses this
account to pay the validator for running its base-chain close action.

### Queued private payments

Encrypted destination and timing parameters pass into delegated execution, where
the payment is queued as one or more transfers. Scheduled queue processing later
triggers delivery on Solana. The selected mint-and-validator queue must already
exist and be delegated. Shuttle cleanup and recipient delivery are separate
completion points.

## Instructions and implementation

| Reference | Where to look |
| :-- | :-- |
| Public instruction discriminators | [Instruction enum](../interface/src/instruction.rs) |
| Argument layouts | [Argument types](../interface/src/args) |
| Bincode wire format for Magic callbacks | [`MagicResponse` Wheels layout](src/processor/internal/callbacks.rs) |
| Account layouts and PDA derivation | [State types](../interface/src/state) |
| Instruction routing and execution | [Dispatcher](src/instruction.rs) and [processors](src/processor) |

The processors coordinate with the delegation, ACL, Magic, and scheduling
programs for account control, permissions, and automated actions.

## Development

See [build and test instructions](../docs/development.md) and the
[program upgrade procedure](../docs/upgrades.md). For application-facing
transaction construction, start with the [HTTP API](../api/README.md).
