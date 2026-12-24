# Ephemeral SPL Interface

`ephemeral-spl-interface` is the `no_std` Rust interface for the Ephemeral SPL
Token program. It provides the program ID, instruction discriminants and
arguments, account state types, and shared errors used by clients and programs.

Add the crate to a Rust project:

```toml
[dependencies]
ephemeral-spl-interface = "0.1"
```

For example, clients can use the program ID and instruction discriminants:

```rust
use ephemeral_spl_interface::{instruction::ESplInstruction, ID};

fn main() {
    let _program_id = ID;
    let _deposit_instruction_tag = ESplInstruction::DepositSplTokens as u8;
}
```

The `logging` and `no-fees` features expose the same configuration switches used
by the on-chain program.
