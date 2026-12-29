//! The seeds of the two addresses that the program signs for.

use anchor_lang::prelude::*;

/// The seed of the delegate: the one address that the collection's root names
/// as an update delegate, and that only this program signs for. It signs the
/// creation of a new piggy and nothing else.
#[constant]
pub const DELEGATE_SEED: &[u8] = b"delegate";

/// The first seed of a new piggy's address. The mint of the piggy that is
/// upgraded and the migration's nonce follow it.
#[constant]
pub const ASSET_SEED: &[u8] = b"asset";
