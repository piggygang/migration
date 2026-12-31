//! What the two tools of this directory share: the mint table (`table`), what
//! they read and send over the network (`chain`), and the program's devnet
//! stand-ins (`devnet`).

pub mod chain;
pub mod devnet;
pub mod table;

pub type Result<T> = std::result::Result<T, Box<dyn std::error::Error>>;
