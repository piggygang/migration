use {
    crate::{
        cluster::COLLECTION,
        constants::{ASSET_SEED, DELEGATE_SEED},
        error::MigrationError,
        table,
    },
    anchor_lang::{prelude::*, solana_program::sysvar::SysvarId},
    anchor_spl::{
        metadata::{
            mpl_token_metadata::instructions::{
                BurnV1Cpi, BurnV1CpiAccounts, BurnV1InstructionArgs,
            },
            Metadata,
        },
        token::{Token, TokenAccount},
    },
    mpl_core::{
        instructions::{CreateV2Cpi, CreateV2CpiAccounts, CreateV2InstructionArgs},
        types::DataState,
    },
};

/// Metaplex Core as an account of the instruction: the program that keeps
/// Piggy Gang's collection, and creates the new piggy in it.
#[derive(Clone)]
pub struct MplCore;

impl Id for MplCore {
    fn id() -> Pubkey {
        mpl_core::ID
    }
}

#[derive(Accounts)]
#[instruction(burn_number: u16, upgrade_number: u16, nonce: u64)]
pub struct Migrate<'info> {
    /// The holder of both piggies, and the only signer (C1). It pays for the
    /// new piggy, owns it, and gets the rent of the accounts that the burns
    /// close.
    #[account(mut)]
    pub holder: Signer<'info>,

    /// The mint of the piggy that is burned and gets no new art.
    /// CHECK: The handler holds its address to the table's row for `burn_number` (C3).
    #[account(mut)]
    pub burn_mint: UncheckedAccount<'info>,
    /// The holder's token account for that mint, which holds the piggy (C5).
    #[account(
        mut,
        constraint = burn_token.owner == holder.key() @ MigrationError::NotTheHolders,
        constraint = burn_token.mint == burn_mint.key() @ MigrationError::TokenOfAnotherMint,
        constraint = burn_token.amount == 1 @ MigrationError::NotOneToken,
    )]
    pub burn_token: Account<'info, TokenAccount>,
    /// Token Metadata's account for that mint.
    /// CHECK: Token Metadata holds it to the mint, or fails the burn.
    #[account(mut)]
    pub burn_metadata: UncheckedAccount<'info>,
    /// That mint's master edition.
    /// CHECK: Token Metadata holds it to the mint, or fails the burn.
    #[account(mut)]
    pub burn_edition: UncheckedAccount<'info>,
    /// The metadata of the collection that the burned piggy is verified
    /// into. Token Metadata asks for it for a piggy that is verified, and
    /// ignores it for one that isn't.
    /// CHECK: Token Metadata holds it to the piggy's metadata, or fails the burn.
    #[account(mut)]
    pub burn_collection_metadata: Option<UncheckedAccount<'info>>,

    /// The mint of the piggy that is upgraded: burned too, and the one whose
    /// number and new art the new piggy gets.
    /// CHECK: The handler holds its address to the table's row for `upgrade_number` (C3).
    #[account(mut)]
    pub upgrade_mint: UncheckedAccount<'info>,
    /// The holder's token account for that mint, which holds the piggy (C5).
    #[account(
        mut,
        constraint = upgrade_token.owner == holder.key() @ MigrationError::NotTheHolders,
        constraint = upgrade_token.mint == upgrade_mint.key() @ MigrationError::TokenOfAnotherMint,
        constraint = upgrade_token.amount == 1 @ MigrationError::NotOneToken,
    )]
    pub upgrade_token: Account<'info, TokenAccount>,
    /// Token Metadata's account for that mint.
    /// CHECK: Token Metadata holds it to the mint, or fails the burn.
    #[account(mut)]
    pub upgrade_metadata: UncheckedAccount<'info>,
    /// That mint's master edition.
    /// CHECK: Token Metadata holds it to the mint, or fails the burn.
    #[account(mut)]
    pub upgrade_edition: UncheckedAccount<'info>,
    /// The metadata of the collection that the upgraded piggy is verified
    /// into, as for the burned one.
    /// CHECK: Token Metadata holds it to the piggy's metadata, or fails the burn.
    #[account(mut)]
    pub upgrade_collection_metadata: Option<UncheckedAccount<'info>>,

    /// Piggy Gang's collection, which the new piggy is created in (C6).
    /// CHECK: The address is the one the program is built with, and mpl-core reads the account.
    #[account(mut, address = COLLECTION @ MigrationError::WrongCollection)]
    pub collection: UncheckedAccount<'info>,
    /// The collection's update delegate while migrations are open: the address
    /// that only this program signs for, and only to create the new piggy.
    /// CHECK: The program's own address for its seed, which holds no account.
    #[account(seeds = [DELEGATE_SEED], bump)]
    pub delegate: UncheckedAccount<'info>,
    /// The new piggy's address, which the upgraded piggy's mint and the
    /// nonce decide.
    /// CHECK: The program's own address for its seeds, where mpl-core creates the asset or fails.
    #[account(
        mut,
        seeds = [ASSET_SEED, upgrade_mint.key().as_ref(), nonce.to_le_bytes().as_ref()],
        bump,
    )]
    pub asset: UncheckedAccount<'info>,

    // C7: the four programs and the sysvar are the real ones.
    pub mpl_core_program: Program<'info, MplCore>,
    pub token_metadata_program: Program<'info, Metadata>,
    pub token_program: Program<'info, Token>,
    pub system_program: Program<'info, System>,
    /// The Instructions sysvar, which Token Metadata's burn takes.
    /// CHECK: The address is the sysvar's.
    #[account(address = Instructions::id())]
    pub sysvar_instructions: UncheckedAccount<'info>,
}

/// One migration: both burns and the create, or nothing (docs/migrate.md).
///
/// Anchor has checked the accounts by now: the holder signed (C1), each token
/// account is the holder's, is for its mint and holds one token (C5), the
/// collection is Piggy Gang's (C6), the programs are the real ones (C7), and
/// the delegate and the new piggy are at the program's own addresses. The
/// numbers are checked here, against the table (C2, C3, C4), before anything
/// is burned.
///
/// The program calls Token Metadata's `BurnV1` twice and mpl-core's
/// `CreateV2` once, and nothing else. It takes no collection, name or
/// metadata address from the caller, and passes none of the caller's accounts
/// on beyond the ones named here.
pub fn handle_migrate(
    ctx: Context<Migrate>,
    burn_number: u16,
    upgrade_number: u16,
    nonce: u64,
) -> Result<()> {
    let accounts = &*ctx.accounts;

    // C2: both numbers are in the table, and they differ.
    let burn = table::row(burn_number).ok_or(MigrationError::NumberOutOfRange)?;
    let upgrade = table::row(upgrade_number).ok_or(MigrationError::NumberOutOfRange)?;
    require!(burn_number != upgrade_number, MigrationError::SamePiggy);
    // C3: each mint is the one with its number. The table has every mint
    // once, so the two mints differ as well.
    require!(
        burn.is(&accounts.burn_mint.key()),
        MigrationError::WrongMint
    );
    require!(
        upgrade.is(&accounts.upgrade_mint.key()),
        MigrationError::WrongMint
    );
    // C4: the upgraded piggy has new art. The burned one needs none.
    let art = upgrade.art().ok_or(MigrationError::NoArt)?;

    accounts.burn(&Burn {
        mint: &accounts.burn_mint,
        token: accounts.burn_token.as_ref(),
        metadata: &accounts.burn_metadata,
        edition: &accounts.burn_edition,
        collection_metadata: accounts.burn_collection_metadata.as_deref(),
    })?;
    accounts.burn(&Burn {
        mint: &accounts.upgrade_mint,
        token: accounts.upgrade_token.as_ref(),
        metadata: &accounts.upgrade_metadata,
        edition: &accounts.upgrade_edition,
        collection_metadata: accounts.upgrade_collection_metadata.as_deref(),
    })?;

    // The new piggy: the upgraded one's number as its name, and its art.
    let upgrade_mint = accounts.upgrade_mint.key();
    let nonce = nonce.to_le_bytes();
    let asset_seeds: &[&[u8]] = &[
        ASSET_SEED,
        upgrade_mint.as_ref(),
        &nonce,
        &[ctx.bumps.asset],
    ];
    let delegate_seeds: &[&[u8]] = &[DELEGATE_SEED, &[ctx.bumps.delegate]];
    CreateV2Cpi::new(
        &accounts.mpl_core_program,
        CreateV2CpiAccounts {
            asset: &accounts.asset,
            collection: Some(&accounts.collection),
            // The delegate signs for the collection, and for nothing else.
            authority: Some(&accounts.delegate),
            payer: &accounts.holder,
            owner: Some(&accounts.holder),
            // An asset of a collection has the collection's.
            update_authority: None,
            system_program: &accounts.system_program,
            log_wrapper: None,
        },
        CreateV2InstructionArgs {
            data_state: DataState::AccountState,
            name: format!("#{upgrade_number}"),
            uri: table::uri(art),
            plugins: None,
            external_plugin_adapters: None,
        },
    )
    .invoke_signed(&[asset_seeds, delegate_seeds])?;
    Ok(())
}

/// The accounts of one piggy's burn, besides the instruction's own.
struct Burn<'a, 'info> {
    mint: &'a AccountInfo<'info>,
    token: &'a AccountInfo<'info>,
    metadata: &'a AccountInfo<'info>,
    edition: &'a AccountInfo<'info>,
    collection_metadata: Option<&'a AccountInfo<'info>>,
}

impl<'info> Migrate<'info> {
    /// Has Token Metadata burn one of the holder's piggies, with the
    /// holder's signature: it burns the token, and closes the token account,
    /// the metadata and the edition, whose rent goes to the holder. Token
    /// Metadata holds the metadata and the edition to the mint, and the
    /// collection's metadata to the piggy's.
    fn burn(&self, piggy: &Burn<'_, 'info>) -> Result<()> {
        BurnV1Cpi::new(
            &self.token_metadata_program,
            BurnV1CpiAccounts {
                authority: &self.holder,
                collection_metadata: piggy.collection_metadata,
                metadata: piggy.metadata,
                edition: Some(piggy.edition),
                mint: piggy.mint,
                token: piggy.token,
                // A piggy is no print of a master edition, and no
                // programmable NFT.
                master_edition: None,
                master_edition_mint: None,
                master_edition_token: None,
                edition_marker: None,
                token_record: None,
                system_program: &self.system_program,
                sysvar_instructions: &self.sysvar_instructions,
                spl_token_program: &self.token_program,
            },
            BurnV1InstructionArgs { amount: 1 },
        )
        .invoke()?;
        Ok(())
    }
}
