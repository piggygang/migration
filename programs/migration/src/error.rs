use anchor_lang::prelude::*;

/// What a migration is refused with, before anything is burned. A new error
/// goes at the end: clients match on the number, so never reorder or remove
/// one.
#[error_code]
pub enum MigrationError {
    /// C2: a number outside 1 to 10,000.
    #[msg("A piggy's number is 1 to 10,000")]
    NumberOutOfRange,
    /// C2: one piggy in both roles.
    #[msg("The piggy to burn and the piggy to upgrade are the same one")]
    SamePiggy,
    /// C3: the mint isn't the one the table lists under the number.
    #[msg("The mint isn't the Piggy SOL Gang with that number")]
    WrongMint,
    /// C4: the piggy to upgrade is one of those without new art.
    #[msg("The piggy to upgrade has no new art: it can only be the one that is burned")]
    NoArt,
    /// C5: the token account is somebody else's.
    #[msg("The token account isn't the holder's")]
    NotTheHolders,
    /// C5: the token account is for another mint.
    #[msg("The token account isn't for the piggy's mint")]
    TokenOfAnotherMint,
    /// C5: the token account doesn't hold the piggy.
    #[msg("The token account doesn't hold exactly one token")]
    NotOneToken,
    /// C6: the collection isn't Piggy Gang's.
    #[msg("The collection isn't Piggy Gang's")]
    WrongCollection,
}
