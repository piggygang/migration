//! The devnet build's tests, on LiteSVM: the program that
//! `anchor build --ignore-keys -- --features devnet` produced, next to Token
//! Metadata and mpl-core as mainnet runs them, and the test collection as
//! devnet had it (docs/devnet.md). They send the instructions that the
//! `devnet` tool sends, from its own library.
//!
//! A binary of their own, since `target/deploy` has one build at a time: with
//! the `devnet` feature `cargo test` runs these, and the integration suite
//! without it. What the program does in every other case is that suite's: the
//! two builds differ in `src/cluster.rs` alone.

#![cfg(feature = "devnet")]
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

// The integration suite's own helpers, of which these tests need a part.
#[allow(dead_code)]
#[path = "../integration/core.rs"]
mod core;
#[allow(dead_code)]
#[path = "../integration/harness.rs"]
mod harness;
#[allow(dead_code)]
#[path = "../integration/piggies.rs"]
mod piggies;
#[allow(dead_code)]
#[path = "../integration/squads.rs"]
mod squads;

mod devnet;
