//! Everything that differs from one cluster to the next, and nothing else:
//! the program's address, the collection it creates in, the mint table and
//! where the new piggies' metadata is. A build for another cluster changes
//! this file alone.

use {
    crate::table::{ROWS, ROW_LEN},
    anchor_lang::prelude::*,
};

// Mainnet's address isn't chosen yet. This one is off the curve, so no key
// signs for it and nothing can be deployed to it: the address of the mainnet
// program's own key takes its place before the outside review (README,
// "Program ID"). Anchor refuses every call to a build that runs at another
// address than this, so a build for one cluster does nothing on another.
declare_id!("56EgTyZg2AauQRRvYyAaBDwGYJYWwk9tQsiRhYJ167x9");

/// Piggy Gang's Core collection, which every new piggy is created in.
pub const COLLECTION: Pubkey = pubkey!("J3nHgSDJj6CPj2ypuDWNuvuiYii965RcSmFAPQVDWA18");

/// The mint table: for each Piggy SOL Gang number, 1 to 10,000, the mint
/// that has it and the id of the art it becomes (docs/table.md). The array's
/// length holds the file to 10,000 whole rows.
pub static TABLE: [u8; ROWS * ROW_LEN] = *include_bytes!("../table/mainnet.bin");

/// Where the new piggies' metadata is. A new piggy's address for it is this,
/// its art id in hex, and `.json`.
pub const METADATA_BASE: &str = "https://assets.piggygang.net/piggy-gang/json/";
