//! Integration tests on LiteSVM: the program `anchor build` produced, next to
//! Token Metadata, mpl-core and Squads v4 as mainnet runs them, which
//! `scripts/fetch-programs.sh` dumps into `tests/fixtures`, and the mainnet
//! accounts among the fixtures: Piggy Gang's collection, the multisig whose
//! vault is its root, and piggies.
//!
//! One test binary with modules, so the suite links LiteSVM once. It is about
//! mainnet's build: the devnet build's tests are in `tests/devnet`.

#![cfg(not(feature = "devnet"))]
// Test code may panic, index and compute freely; the workspace lints are for
// program code, the pedantic group's among them.
#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::pedantic,
    clippy::arithmetic_side_effects,
    clippy::indexing_slicing,
    clippy::wildcard_enum_match_arm
)]

mod core;
mod deploy;
mod documents;
mod harness;
mod interface;
mod migrate;
mod opening;
mod piggies;
mod refusals;
mod scripts;
mod squads;
