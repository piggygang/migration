pub mod migrate;

// Glob re-exports: `#[program]` needs each accounts struct's generated
// `__client_accounts_*` module at the crate root.
pub use migrate::*;
