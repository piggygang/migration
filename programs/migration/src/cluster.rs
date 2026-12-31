//! Everything that differs from one cluster to the next, and nothing else:
//! the program's address, the collection it creates in, the mint table and
//! where the new piggies' metadata is. The build is mainnet's, unless it is
//! made with the `devnet` feature (docs/devnet.md): nothing else in the
//! program knows which it is.
//!
//! Anchor refuses every call to a build that runs at another address than
//! its own, so a build for one cluster does nothing on another.

use {
    crate::table::{ROWS, ROW_LEN},
    anchor_lang::prelude::*,
};

// Mainnet's address isn't chosen yet. This one is off the curve, so no key
// signs for it and nothing can be deployed to it: the address of the mainnet
// program's own key takes its place before the outside review (README,
// "Program ID").
#[cfg(not(feature = "devnet"))]
declare_id!("56EgTyZg2AauQRRvYyAaBDwGYJYWwk9tQsiRhYJ167x9");
#[cfg(feature = "devnet")]
declare_id!("HNfFXyCjMubT2Jr4kuQJDFnWd5G1kgLVEXWk6yHnkjK7");

/// Piggy Gang's Core collection, which every new piggy is created in.
#[cfg(not(feature = "devnet"))]
pub const COLLECTION: Pubkey = pubkey!("J3nHgSDJj6CPj2ypuDWNuvuiYii965RcSmFAPQVDWA18");
/// The test collection that stands in for Piggy Gang on devnet.
#[cfg(feature = "devnet")]
pub const COLLECTION: Pubkey = pubkey!("H4N4W6nXBSqHES2Airwe3XNauWji9U6Rr3BZ6MswF5UB");

/// The mint table: for each Piggy SOL Gang number, 1 to 10,000, the mint
/// that has it and the id of the art it becomes (docs/table.md). The array's
/// length holds the file to 10,000 whole rows.
#[cfg(not(feature = "devnet"))]
pub static TABLE: [u8; ROWS * ROW_LEN] = *include_bytes!("../table/mainnet.bin");
/// Devnet's table: the test piggies' mints under their numbers, with the art
/// that mainnet's table gives those numbers. The row of a number that no test
/// piggy has is zeros, and no token account is for such a mint.
#[cfg(feature = "devnet")]
pub static TABLE: [u8; ROWS * ROW_LEN] = *include_bytes!("../table/devnet.bin");

/// Where the new piggies' metadata is. A new piggy's address for it is this,
/// its art id in hex, and `.json`. The same on devnet, whose test piggies
/// become the real art.
pub const METADATA_BASE: &str = "https://assets.piggygang.net/piggy-gang/json/";
