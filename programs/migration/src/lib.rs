//! Piggy Migration: one instruction, which burns two Piggy SOL Gang and
//! creates one Piggy Gang, or does nothing. The program keeps no account, and
//! has no settings and no admin (docs/design.md).

// The unit tests may index, compute and match freely: the workspace lints
// that forbid it are for program code, and so is the pedantic group. The
// build without `cfg(test)` holds the program's code to all of them.
#![cfg_attr(
    test,
    allow(
        clippy::pedantic,
        clippy::arithmetic_side_effects,
        clippy::indexing_slicing,
        clippy::wildcard_enum_match_arm
    )
)]

pub mod cluster;
pub mod constants;
pub mod error;
pub mod instructions;
pub mod table;

use anchor_lang::prelude::*;

// The program's address is the cluster's (src/cluster.rs), and Anchor reads
// it from the crate's root.
pub use cluster::{check_id, id, ID};
pub use instructions::*;

#[program]
pub mod migration {
    // Anchor's own way in: the handler names the accounts struct.
    #[allow(clippy::wildcard_imports)]
    use super::*;

    /// Burns the holder's two Piggy SOL Gang, numbers `burn_number` and
    /// `upgrade_number`, and creates one Piggy Gang named after the second,
    /// with that piggy's new art, which the holder owns. All of it or none.
    ///
    /// `nonce` picks the new piggy's address, which a caller draws at random:
    /// an address that somebody sent lamports to can't be created at, and
    /// another nonce is another address.
    pub fn migrate(
        ctx: Context<Migrate>,
        burn_number: u16,
        upgrade_number: u16,
        nonce: u64,
    ) -> Result<()> {
        instructions::migrate::handle_migrate(ctx, burn_number, upgrade_number, nonce)
    }
}
