//! A migration that goes through: what it burns, what it creates, what it
//! leaves alone, and what it costs.

use {
    crate::{
        core,
        harness::{
            self, asset_with_bump, compute_budget, custom_error, delegate, failed_program, migrate,
            migrate_accounts, migrate_with, Sent, Test, LAMPORTS_PER_SOL,
        },
        piggies::{
            certified_collection, collection_size, is_burned, mainnet_piggy, metadata,
            token_account, token_account_at, verify_into, Fixture, Piggy, SOL_GANG_1, SOL_GANG_195,
            SOL_GANG_3, SOL_GANG_804,
        },
    },
    anchor_lang::{prelude::Pubkey, solana_program::instruction::Instruction},
    anchor_spl::metadata::mpl_token_metadata::{
        self, accounts::Metadata, errors::MplTokenMetadataError,
    },
    litesvm::types::FailedTransactionMetadata,
    migration::{cluster::COLLECTION, constants::DELEGATE_SEED, error::MigrationError},
    mpl_core::types::UpdateAuthority,
    solana_account::Account,
    solana_keypair::Keypair,
    solana_signer::Signer,
    std::collections::BTreeMap,
};

/// What a transaction's one signature costs.
pub const FEE: u64 = 5_000;
/// What Metaplex charges for a new Core asset, in lamports: mpl-core takes it
/// from the payer with the asset's rent, and keeps it in the asset's account.
pub const CORE_CREATE_FEE: u64 = 1_500_000;
/// The bytes of the new piggy `#1`: an asset without plugins, whose name is
/// two bytes and whose URI is 70. Each further digit of a number is a byte.
pub const NEW_PIGGY_BYTES: usize = 147;

/// The bytes of a migration as a wallet sends it, with its compute limit and
/// its priority fee, while neither piggy is verified into a collection
/// (docs/migrate.md, "Size and compute").
pub const MIGRATION_BYTES: usize = 772;
/// The same once a piggy is verified into its collection, or both are: the
/// collection's metadata is one more account.
pub const VERIFIED_MIGRATION_BYTES: usize = 804;

/// A migration's compute when each of its two addresses is found at the first
/// try (docs/migrate.md, "Size and compute").
pub const MIGRATION_UNITS: u64 = 90_336;
/// More compute than a migration uses, with room for the tries its two
/// addresses can take (docs/migrate.md, "Size and compute"). A transaction
/// with one such instruction gets 200,000 units without asking.
pub const MIGRATION_UNITS_BOUND: u64 = 125_000;
/// What `find_program_address` costs for every address it tries after the
/// first: it tries the bump 255 first, and half of all addresses need a
/// further try.
pub const UNITS_PER_TRY: u64 = 1_500;

/// A holder with two Piggy SOL Gang as mainnet has them, one to burn and one
/// to upgrade, once migrations are open.
pub struct Pair {
    pub test: Test,
    pub holder: Keypair,
    pub burn: Piggy,
    pub upgrade: Piggy,
}

/// #3 to burn and #1 to upgrade: each a Piggy SOL Gang with new art.
pub fn pair() -> Pair {
    pair_of(&SOL_GANG_3, &SOL_GANG_1)
}

/// A holder with `burn` and `upgrade` among the fixtures, once migrations are
/// open.
pub fn pair_of(burn: &Fixture, upgrade: &Fixture) -> Pair {
    Pair::in_test(Test::open(), burn, upgrade)
}

impl Pair {
    /// A holder with the two piggies in `test`.
    pub fn in_test(mut test: Test, burn: &Fixture, upgrade: &Fixture) -> Self {
        let holder = test.wallet();
        let burn = mainnet_piggy(&mut test, burn, holder.pubkey());
        let upgrade = mainnet_piggy(&mut test, upgrade, holder.pubkey());
        Self {
            test,
            holder,
            burn,
            upgrade,
        }
    }

    /// The holder's migration of its two piggies, as the app builds it.
    pub fn migrate(&self, nonce: u64) -> Instruction {
        migrate(self.holder.pubkey(), &self.burn, &self.upgrade, nonce)
    }

    /// The accounts of that migration, for a test that changes one.
    pub fn accounts(&self, nonce: u64) -> migration::accounts::Migrate {
        migrate_accounts(self.holder.pubkey(), &self.burn, &self.upgrade, nonce)
    }

    /// The migration with `accounts`, under the piggies' own numbers.
    pub fn migrate_with(&self, accounts: &migration::accounts::Migrate, nonce: u64) -> Instruction {
        migrate_with(accounts, self.burn.number, self.upgrade.number, nonce)
    }

    /// Sends `instructions` as the holder does: it pays the fee, and is the
    /// only signer.
    pub fn send(&mut self, instructions: &[Instruction]) -> Sent {
        self.test
            .try_send_paid_by(&self.holder, instructions, &[])
            .unwrap_or_else(|failed| panic!("{}\n{}", failed.err, failed.meta.pretty_logs()))
    }

    /// The new piggy at `nonce`'s address, as mpl-core reads it.
    pub fn new_piggy(&self, nonce: u64) -> Option<Box<mpl_core::Asset>> {
        core::asset_at(&self.test, &harness::asset(&self.upgrade.mint, nonce))
    }

    /// Everything a migration with `nonce` could change: both piggies'
    /// accounts, the collection, the new piggy's address and the holder's
    /// balance.
    pub fn state(&self, nonce: u64) -> BTreeMap<Pubkey, Option<Account>> {
        let addresses: Vec<Pubkey> = self
            .burn
            .accounts()
            .into_iter()
            .chain(self.upgrade.accounts())
            .chain([
                COLLECTION,
                harness::asset(&self.upgrade.mint, nonce),
                self.holder.pubkey(),
            ])
            .collect();
        self.test.snapshot(&addresses)
    }

    /// Sends `instruction`, signed by the holder, which has to fail, and
    /// holds the failure to having changed nothing: both piggies are as they
    /// were, and so are the collection, the new piggy's address and the
    /// holder's balance. The payer pays the fee, so the holder's balance is
    /// the same to the lamport.
    pub fn refuse(
        &mut self,
        instruction: Instruction,
        nonce: u64,
    ) -> Box<FailedTransactionMetadata> {
        let holder = self.holder.insecure_clone();
        self.refuse_signed_by(instruction, nonce, &[&holder])
    }

    /// `refuse` for a transaction that `signers` sign next to the payer.
    pub fn refuse_signed_by(
        &mut self,
        instruction: Instruction,
        nonce: u64,
        signers: &[&Keypair],
    ) -> Box<FailedTransactionMetadata> {
        let before = self.state(nonce);
        let failed = self.test.fail(&[instruction], signers);
        assert_eq!(
            self.state(nonce),
            before,
            "a refused migration changed something"
        );
        failed
    }

    /// `refuse` for a migration that the program itself refuses with `error`,
    /// before it calls any other program.
    pub fn refuse_with(&mut self, instruction: Instruction, nonce: u64, error: MigrationError) {
        let failed = self.refuse(instruction, nonce);
        assert_refused_with(&failed, error);
    }
}

/// `failed` is the program's own refusal with `error`: it started in the
/// program, which had called no other program by then.
pub fn assert_refused_with(failed: &FailedTransactionMetadata, error: MigrationError) {
    let logs = failed.meta.pretty_logs();
    assert_eq!(custom_error(failed), harness::code(error), "{logs}");
    assert_eq!(failed_program(failed), migration::ID, "{logs}");
    assert_no_program_called(failed);
}

/// The program had called no other program when `failed` failed: nothing was
/// burned, not even for the transaction to undo.
pub fn assert_no_program_called(failed: &FailedTransactionMetadata) {
    assert!(
        failed.meta.inner_instructions.iter().all(Vec::is_empty),
        "the program called another before it refused:\n{}",
        failed.meta.pretty_logs()
    );
}

/// The lamports that `addresses` hold together.
fn lamports(test: &Test, addresses: &[Pubkey]) -> u64 {
    addresses.iter().map(|address| test.lamports(address)).sum()
}

#[test]
fn a_migration_burns_two_piggies_and_creates_one() {
    let mut pair = pair();
    let (holder, nonce) = (pair.holder.pubkey(), 7);
    assert!(pair.new_piggy(nonce).is_none());

    pair.send(&[pair.migrate(nonce)]);

    // Both piggies are burned: nothing issued, and the token account, the
    // metadata and the edition of each closed.
    assert!(is_burned(&pair.test, &pair.burn));
    assert!(is_burned(&pair.test, &pair.upgrade));

    // The new piggy is the holder's, of Piggy Gang's collection, named after
    // the upgraded piggy, #1, with that piggy's art, and without a plugin of
    // its own.
    let piggy = pair.new_piggy(nonce).unwrap();
    assert_eq!(piggy.base.owner, holder);
    assert_eq!(
        piggy.base.update_authority,
        UpdateAuthority::Collection(COLLECTION)
    );
    assert_eq!(piggy.base.name, "#1");
    assert_eq!(
        piggy.base.uri,
        "https://assets.piggygang.net/piggy-gang/json/0154c7a7c07a0c4efaa8.json"
    );
    assert!(piggy.plugin_header.is_none());
}

/// The burned piggy only goes: the new piggy has the upgraded one's number
/// and art, whichever way round the two are.
#[test]
fn the_new_piggy_is_the_upgraded_one() {
    // The same two piggies, the other way round: #1 burned, #3 upgraded.
    let mut pair = pair_of(&SOL_GANG_1, &SOL_GANG_3);
    pair.send(&[pair.migrate(1)]);
    let piggy = pair.new_piggy(1).unwrap();
    assert_eq!(piggy.base.name, "#3");
    assert_eq!(
        piggy.base.uri,
        "https://assets.piggygang.net/piggy-gang/json/ad1e10d4f51c0fc4e1fa.json"
    );
}

/// Design §3: the holder's signature is the only one, and the holder pays
/// for the new piggy and gets the rent of what the burns close.
#[test]
fn the_holder_signs_alone_and_every_lamport_is_accounted_for() {
    let mut pair = pair();
    let (holder, nonce) = (pair.holder.pubkey(), 7);
    let closed: Vec<Pubkey> = [pair.burn, pair.upgrade]
        .iter()
        .flat_map(|piggy| [piggy.token, piggy.metadata, piggy.edition])
        .collect();
    let refund = lamports(&pair.test, &closed);
    let mints = lamports(&pair.test, &[pair.burn.mint, pair.upgrade.mint]);
    let (before, collection) = (pair.test.lamports(&holder), pair.test.lamports(&COLLECTION));

    // The holder is the migration's one signer, and `send` signs with the
    // holder alone: the delegate and the new piggy's address are the
    // program's, which signs for them inside.
    let instruction = pair.migrate(nonce);
    let signers: Vec<Pubkey> = instruction
        .accounts
        .iter()
        .filter(|meta| meta.is_signer)
        .map(|meta| meta.pubkey)
        .collect();
    assert_eq!(signers, [holder]);
    pair.send(&[instruction]);
    let asset = harness::asset(&pair.upgrade.mint, nonce);
    let rent = pair.test.lamports(&asset);

    // The six accounts that the burns close hold nothing, and the mints
    // keep what they held.
    assert_eq!(lamports(&pair.test, &closed), 0);
    assert_eq!(
        lamports(&pair.test, &[pair.burn.mint, pair.upgrade.mint]),
        mints
    );
    // The collection and the delegate gain and lose nothing.
    assert_eq!(pair.test.lamports(&COLLECTION), collection);
    assert_eq!(pair.test.lamports(&delegate()), 0);
    // The holder gets all of the refund, and pays the new piggy's rent and
    // the fee. Token Metadata takes no fee from a burn.
    assert_eq!(pair.test.lamports(&holder), before + refund - rent - FEE);
    // The new piggy holds its rent and Metaplex's fee for a Core asset,
    // which mpl-core leaves in the asset's account: 0.0015 SOL.
    let size = pair.test.svm.get_account(&asset).unwrap().data.len();
    assert_eq!(size, NEW_PIGGY_BYTES);
    assert_eq!(
        rent,
        pair.test.svm.minimum_balance_for_rent_exemption(size) + CORE_CREATE_FEE
    );

    // What a pair comes to at mainnet's rent of 2026-12-29. The metadata
    // and the editions hold what mainnet's do. The token accounts here hold
    // that day's rent: one that a holder opened earlier holds more.
    println!(
        "a pair: {refund} lamports back, {rent} for the new piggy of {size} bytes, a fee of \
         {FEE}: {} lamports ahead",
        refund - rent - FEE
    );
    assert!(refund - rent - FEE < LAMPORTS_PER_SOL / 100);
}

/// Design §7: the transaction fits, with a compute limit and a priority fee.
#[test]
fn a_migration_fits_a_transaction() {
    let mut pair = pair();
    let [limit, price] = compute_budget(200_000, 10_000);
    let sent = pair.send(&[limit, price, pair.migrate(1)]);
    assert_eq!(sent.bytes, MIGRATION_BYTES);
    assert!(pair.new_piggy(1).is_some());
}

/// Design §7: what a migration's compute comes to. `--nocapture` prints it.
#[test]
fn a_migrations_compute() {
    let mut pair = pair();
    let nonce = 1;
    let sent = pair.send(&[pair.migrate(nonce)]);
    // The program searches for two addresses, the delegate's and the new
    // piggy's, and each bump below 255 is a further try. The delegate's is
    // the same in every run. The new piggy's is this mint's and this
    // nonce's, so this test's figure is the same in every run too.
    let (_, delegate_bump) = Pubkey::find_program_address(&[DELEGATE_SEED], &migration::ID);
    let (_, asset_bump) = asset_with_bump(&pair.upgrade.mint, nonce);
    let tries = u64::from(255 - delegate_bump) + u64::from(255 - asset_bump);
    let units = sent.units();
    println!(
        "a migration: {units} units, {} of them for {tries} further tries of its two addresses",
        tries * UNITS_PER_TRY
    );
    // Without the further tries: both burns, the create and the program's
    // own checks. Anchor compares the two token accounts' addresses, which
    // are the holder's of this run: a few dozen units either way.
    let base = units - tries * UNITS_PER_TRY;
    assert!(
        (MIGRATION_UNITS..MIGRATION_UNITS + 100).contains(&base),
        "{base} units"
    );
    // With more tries than a migration is ever likely to need: one address in a
    // million takes twenty.
    assert!(base + 20 * UNITS_PER_TRY < MIGRATION_UNITS_BOUND);
}

/// Design §9: "Upgrade one of the 79 without art: refused. Burning it works."
/// This is the second half.
#[test]
fn a_piggy_without_new_art_can_be_the_one_burned() {
    let mut pair = pair_of(&SOL_GANG_804, &SOL_GANG_1);
    pair.send(&[pair.migrate(1)]);
    assert!(is_burned(&pair.test, &pair.burn));
    assert!(is_burned(&pair.test, &pair.upgrade));
    assert_eq!(pair.new_piggy(1).unwrap().base.name, "#1");
}

/// Design §9: "One of the 16 live PSG with no token standard set: works."
#[test]
fn a_piggy_without_a_token_standard_migrates_in_either_role() {
    for (burn, upgrade, name) in [
        (&SOL_GANG_3, &SOL_GANG_195, "#195"),
        (&SOL_GANG_195, &SOL_GANG_1, "#1"),
    ] {
        let mut pair = pair_of(burn, upgrade);
        // Mainnet's metadata for #195 names no token standard.
        let without = [pair.burn, pair.upgrade]
            .iter()
            .filter(|piggy| {
                metadata(&pair.test, &piggy.mint)
                    .unwrap()
                    .token_standard
                    .is_none()
            })
            .count();
        assert_eq!(without, 1);

        pair.send(&[pair.migrate(1)]);
        assert!(is_burned(&pair.test, &pair.burn));
        assert!(is_burned(&pair.test, &pair.upgrade));
        assert_eq!(pair.new_piggy(1).unwrap().base.name, name);
    }
}

/// The pair, with its piggies verified into a certified collection that
/// counts its members, as the team verifies every live Piggy SOL Gang: the
/// one to burn if `burn` says so, and the one to upgrade if `upgrade` does.
/// Returns the collection's mint.
fn verified_pair(burn: bool, upgrade: bool) -> (Pair, Pubkey) {
    let mut pair = pair();
    let collection = certified_collection(&mut pair.test);
    if burn {
        verify_into(&mut pair.test, &pair.burn, collection);
    }
    if upgrade {
        verify_into(&mut pair.test, &pair.upgrade, collection);
    }
    let members = u64::from(burn) + u64::from(upgrade);
    assert_eq!(collection_size(&pair.test, &collection), members);
    (pair, collection)
}

/// Design §9: "PSG verified into its collection, and not yet verified: both
/// work." A pair can hold both states while the team verifies in batches.
#[test]
fn verified_and_unverified_piggies_migrate() {
    for (burn, upgrade) in [(true, true), (true, false), (false, true), (false, false)] {
        let (mut pair, collection) = verified_pair(burn, upgrade);
        let collection_metadata = Metadata::find_pda(&collection).0;
        let mut accounts = pair.accounts(1);
        accounts.burn_collection_metadata = burn.then_some(collection_metadata);
        accounts.upgrade_collection_metadata = upgrade.then_some(collection_metadata);

        let [limit, price] = compute_budget(200_000, 10_000);
        let sent = pair.send(&[limit, price, pair.migrate_with(&accounts, 1)]);

        assert!(is_burned(&pair.test, &pair.burn));
        assert!(is_burned(&pair.test, &pair.upgrade));
        assert_eq!(pair.new_piggy(1).unwrap().base.name, "#1");
        // The collection counts neither piggy any more.
        assert_eq!(collection_size(&pair.test, &collection), 0);
        // The collection's metadata is one more account, whether one piggy
        // is verified or both.
        let bytes = if burn || upgrade {
            VERIFIED_MIGRATION_BYTES
        } else {
            MIGRATION_BYTES
        };
        assert_eq!(sent.bytes, bytes);
    }
}

/// Token Metadata asks for the collection's metadata when a piggy is
/// verified into one. A migration that leaves it out, or brings another,
/// fails in Token Metadata, and burns nothing.
#[test]
fn a_verified_piggy_needs_its_collections_metadata() {
    // Without it, for a verified piggy in either role, and for both.
    for (burn, upgrade) in [(true, false), (false, true), (true, true)] {
        let (mut pair, _) = verified_pair(burn, upgrade);
        let failed = pair.refuse(pair.migrate(1), 1);
        assert_eq!(
            custom_error(&failed),
            MplTokenMetadataError::MissingCollectionMetadata as u32
        );
        assert_eq!(failed_program(&failed), mpl_token_metadata::ID);
    }
    // With another collection's metadata, and with an account that is no
    // metadata at all: the holder's wallet.
    let (mut pair, _) = verified_pair(true, true);
    let other = Metadata::find_pda(&certified_collection(&mut pair.test)).0;
    for wrong in [other, pair.holder.pubkey()] {
        let mut accounts = pair.accounts(1);
        accounts.burn_collection_metadata = Some(wrong);
        accounts.upgrade_collection_metadata = Some(wrong);
        let failed = pair.refuse(pair.migrate_with(&accounts, 1), 1);
        assert_eq!(
            custom_error(&failed),
            MplTokenMetadataError::NotAMemberOfCollection as u32
        );
        assert_eq!(failed_program(&failed), mpl_token_metadata::ID);
    }
}

/// Token Metadata ignores the collection's metadata for a piggy that isn't
/// verified. So the app can pass it for both piggies once the collection
/// exists, whichever of them is verified by then, and a piggy that isn't a
/// member doesn't count the collection down.
#[test]
fn the_collections_metadata_is_ignored_for_an_unverified_piggy() {
    // One piggy verified, and the collection's metadata for both.
    for (burn, upgrade) in [(true, false), (false, true)] {
        let (mut pair, collection) = verified_pair(burn, upgrade);
        let collection_metadata = Metadata::find_pda(&collection).0;
        let mut accounts = pair.accounts(1);
        accounts.burn_collection_metadata = Some(collection_metadata);
        accounts.upgrade_collection_metadata = Some(collection_metadata);
        pair.send(&[pair.migrate_with(&accounts, 1)]);
        assert!(is_burned(&pair.test, &pair.burn));
        assert!(is_burned(&pair.test, &pair.upgrade));
        assert_eq!(collection_size(&pair.test, &collection), 0);
    }

    // Neither piggy verified, and a collection with another member: it
    // counts that member before the migration, and after.
    let (mut pair, collection) = verified_pair(false, false);
    let member = mainnet_piggy(&mut pair.test, &SOL_GANG_804, pair.holder.pubkey());
    verify_into(&mut pair.test, &member, collection);
    assert_eq!(collection_size(&pair.test, &collection), 1);
    let collection_metadata = Metadata::find_pda(&collection).0;
    let mut accounts = pair.accounts(1);
    accounts.burn_collection_metadata = Some(collection_metadata);
    accounts.upgrade_collection_metadata = Some(collection_metadata);
    pair.send(&[pair.migrate_with(&accounts, 1)]);
    assert!(is_burned(&pair.test, &pair.burn));
    assert!(is_burned(&pair.test, &pair.upgrade));
    assert_eq!(collection_size(&pair.test, &collection), 1);
}

/// Design §5: a piggy can't be migrated twice with two nonces, because the
/// first migration burns it.
#[test]
fn a_piggy_migrates_once() {
    let mut pair = pair();
    pair.send(&[pair.migrate(1)]);
    // The same migration again, to the same address and to another: the token
    // accounts are gone, so Anchor finds no account of the Token program's.
    for nonce in [1, 2] {
        let failed = pair.refuse(pair.migrate(nonce), nonce);
        assert_eq!(
            custom_error(&failed),
            harness::anchor_code(anchor_lang::error::ErrorCode::AccountNotInitialized)
        );
        assert_no_program_called(&failed);
    }
    assert!(pair.new_piggy(2).is_none());

    // Nobody mints a burned piggy's token again, so a token account that
    // somebody opens for its mint stays empty: C5.
    let holder = pair.holder.pubkey();
    for piggy in [pair.burn, pair.upgrade] {
        token_account_at(&mut pair.test, piggy.token, piggy.mint, holder, 0);
    }
    pair.refuse_with(pair.migrate(2), 2, MigrationError::NotOneToken);
}

/// Design §5: the new piggy's address is the upgraded piggy's mint and the
/// nonce, under the program.
#[test]
fn the_nonce_decides_the_new_piggys_address() {
    let mut pair = pair();
    let addresses = [0, 1, u64::MAX].map(|nonce| harness::asset(&pair.upgrade.mint, nonce));
    assert!(addresses[0] != addresses[1] && addresses[1] != addresses[2]);
    // Another piggy's address for the same nonce is another one.
    assert_ne!(harness::asset(&pair.burn.mint, 0), addresses[0]);

    pair.send(&[pair.migrate(u64::MAX)]);
    assert!(pair.test.account(&addresses[0]).is_none());
    assert!(pair.test.account(&addresses[1]).is_none());
    assert!(pair.new_piggy(u64::MAX).is_some());
}

/// Design §9: "Any use of the program to change the collection's root, name
/// or royalties: impossible. The collection is byte-for-byte the same after
/// a migration, except its two counters."
#[test]
fn a_migration_changes_only_the_collections_two_counters() {
    let mut pair = pair();
    let before = pair.test.svm.get_account(&COLLECTION).unwrap();
    let counted = core::collection(&pair.test).base;
    pair.send(&[pair.migrate(1)]);
    let after = pair.test.svm.get_account(&COLLECTION).unwrap();

    // mpl-core counts the new piggy twice: among those ever created, and
    // among those there are.
    let base = core::collection(&pair.test).base;
    assert_eq!(base.num_minted, counted.num_minted + 1);
    assert_eq!(base.current_size, counted.current_size + 1);
    // The two counters are the eight bytes after the collection's name and
    // its URI. Everything else is the same byte: the root, the name, the
    // URI, the royalties, the delegate, and the account's balance and owner.
    let counters = 1 + 32 + (4 + base.name.len()) + (4 + base.uri.len());
    let mut expected = before.clone();
    expected.data[counters..counters + 4].copy_from_slice(&base.num_minted.to_le_bytes());
    expected.data[counters + 4..counters + 8].copy_from_slice(&base.current_size.to_le_bytes());
    assert_eq!(after, expected);
    assert_ne!(after, before);
}

/// Any token account of the holder's that holds the piggy will do: the app
/// names the associated one, and the program doesn't ask for it.
#[test]
fn a_piggy_in_another_token_account_of_the_holders_migrates() {
    let mut pair = pair();
    // The piggy to burn, in a token account at an address of its own.
    let elsewhere = Keypair::new().pubkey();
    let held = pair.test.svm.get_account(&pair.burn.token).unwrap();
    pair.test
        .svm
        .set_account(pair.burn.token, Account::default())
        .unwrap();
    pair.test.svm.set_account(elsewhere, held).unwrap();
    pair.burn.token = elsewhere;
    let account = token_account(&pair.test, &elsewhere).unwrap();
    assert_eq!((account.owner, account.amount), (pair.holder.pubkey(), 1));

    pair.send(&[pair.migrate(1)]);
    assert!(is_burned(&pair.test, &pair.burn));
    assert!(pair.new_piggy(1).is_some());
}
