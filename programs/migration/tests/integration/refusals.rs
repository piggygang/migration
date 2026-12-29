//! What the program refuses, check by check (docs/migrate.md, "Checks"): each
//! refusal comes before anything is burned, and leaves everything as it was.

use {
    crate::{
        core,
        harness::{
            anchor_code, custom_error, failed_account, failed_program, load_program_at, Test,
            SYSVAR_INSTRUCTIONS,
        },
        migrate::{assert_no_program_called, assert_refused_with, pair, pair_of, Pair},
        piggies::{
            approve, copy, freeze_delegated, mainnet_piggy, set_close_authority, token_account_at,
            Fixture, GIRL_GANG_1310, PIG_MUD_2, SOL_GANG_1, SOL_GANG_3, SOL_GANG_804,
        },
    },
    anchor_lang::{
        error::ErrorCode, prelude::Pubkey, solana_program::instruction::Instruction, system_program,
    },
    anchor_spl::{
        metadata::mpl_token_metadata::{self, errors::MplTokenMetadataError},
        token::spl_token,
    },
    migration::{cluster::COLLECTION, error::MigrationError},
    solana_keypair::Keypair,
    solana_signer::Signer,
};

/// The Token program's `AccountFrozen`.
const ACCOUNT_FROZEN: u32 = 0x11;
/// The Token program's `OwnerMismatch`: the signer isn't the one that may.
const OWNER_MISMATCH: u32 = 0x4;

/// The pair's migration, refused by one of Anchor's own checks on the account
/// `account`, before the program calls any other.
fn refuse_at(pair: &mut Pair, instruction: Instruction, error: ErrorCode, account: &str) {
    let failed = pair.refuse(instruction, 1);
    let logs = failed.meta.pretty_logs();
    assert_eq!(custom_error(&failed), anchor_code(error), "{logs}");
    assert_eq!(failed_program(&failed), migration::ID, "{logs}");
    assert_eq!(failed_account(&failed).as_deref(), Some(account), "{logs}");
    assert_no_program_called(&failed);
}

/// The pair's migration, refused by the program's own `error` on the account
/// `account`.
fn refuse_as(pair: &mut Pair, instruction: Instruction, error: MigrationError, account: &str) {
    let failed = pair.refuse(instruction, 1);
    assert_refused_with(&failed, error);
    assert_eq!(
        failed_account(&failed).as_deref(),
        Some(account),
        "{}",
        failed.meta.pretty_logs()
    );
}

// C1: the holder signed.

/// C1: a migration that the holder didn't sign is nobody's to send.
#[test]
fn the_holder_has_to_sign() {
    let mut pair = pair();
    let mut instruction = pair.migrate(1);
    assert_eq!(instruction.accounts[0].pubkey, pair.holder.pubkey());
    instruction.accounts[0].is_signer = false;
    // The payer alone signs the transaction.
    let failed = pair.refuse_signed_by(instruction, 1, &[]);
    assert_eq!(
        custom_error(&failed),
        anchor_code(ErrorCode::AccountNotSigner)
    );
    assert_eq!(failed_account(&failed).as_deref(), Some("holder"));
    assert_no_program_called(&failed);
}

/// Design §9: "Migrate someone else's piggies: refused (C1, C5)." Whoever
/// signs as the holder has to hold both piggies.
#[test]
fn a_stranger_cannot_migrate_a_holders_piggies() {
    let mut pair = pair();
    let stranger = pair.test.wallet();
    // The stranger signs as the holder, and names the holder's piggies. One
    // piggy that isn't the signer's is enough, in either role.
    let mut accounts = pair.accounts(1);
    accounts.holder = stranger.pubkey();
    let failed = pair.refuse_signed_by(pair.migrate_with(&accounts, 1), 1, &[&stranger]);
    assert_refused_with(&failed, MigrationError::NotTheHolders);
    assert_eq!(failed_account(&failed).as_deref(), Some("burn_token"));

    // A stranger with a piggy of its own, which tries to burn it next to the
    // holder's, or to upgrade the holder's with it.
    let own = mainnet_piggy(&mut pair.test, &SOL_GANG_804, stranger.pubkey());
    let mut accounts = pair.accounts(1);
    accounts.holder = stranger.pubkey();
    (accounts.burn_mint, accounts.burn_token) = (own.mint, own.token);
    (accounts.burn_metadata, accounts.burn_edition) = (own.metadata, own.edition);
    let instruction = crate::harness::migrate_with(&accounts, own.number, pair.upgrade.number, 1);
    let failed = pair.refuse_signed_by(instruction, 1, &[&stranger]);
    assert_refused_with(&failed, MigrationError::NotTheHolders);
    assert_eq!(failed_account(&failed).as_deref(), Some("upgrade_token"));
}

/// Design §9: "Migrate someone else's piggies, including as an approved
/// delegate: refused (C1, C5)." Token Metadata's burn takes some delegates,
/// and the program takes the token account's owner alone.
#[test]
fn an_approved_delegate_cannot_migrate_a_holders_piggies() {
    let mut pair = pair();
    let (holder, delegate) = (pair.holder.insecure_clone(), pair.test.wallet());
    // The holder lets the delegate move both piggies, as a listing does.
    let approvals = [pair.burn, pair.upgrade]
        .map(|piggy| approve(piggy.token, holder.pubkey(), delegate.pubkey()));
    pair.test.send(&approvals, &[&holder]);

    let mut accounts = pair.accounts(1);
    accounts.holder = delegate.pubkey();
    let failed = pair.refuse_signed_by(pair.migrate_with(&accounts, 1), 1, &[&delegate]);
    assert_refused_with(&failed, MigrationError::NotTheHolders);

    // The holder's own migration still goes through: the approval is the
    // holder's to give, and to end with the piggy.
    pair.send(&[pair.migrate(1)]);
    assert!(pair.new_piggy(1).is_some());
}

// C2: both numbers are 1 to 10,000, and they differ.

/// C2: a number that no piggy has.
#[test]
fn a_number_outside_the_table_is_refused() {
    let mut pair = pair();
    let accounts = pair.accounts(1);
    let (burn, upgrade) = (pair.burn.number, pair.upgrade.number);
    for (burn_number, upgrade_number) in [
        (0, upgrade),
        (10_001, upgrade),
        (u16::MAX, upgrade),
        (burn, 0),
        (burn, 10_001),
        (burn, u16::MAX),
        (0, 0),
    ] {
        let instruction = crate::harness::migrate_with(&accounts, burn_number, upgrade_number, 1);
        pair.refuse_with(instruction, 1, MigrationError::NumberOutOfRange);
    }
}

/// Design §9: "The same piggy in both roles: refused (C2)."
#[test]
fn the_same_piggy_in_both_roles_is_refused() {
    let mut pair = pair();
    // One number for both piggies: the two differ, and the numbers don't.
    let accounts = pair.accounts(1);
    for number in [pair.burn.number, pair.upgrade.number] {
        let instruction = crate::harness::migrate_with(&accounts, number, number, 1);
        pair.refuse_with(instruction, 1, MigrationError::SamePiggy);
    }

    // One piggy's accounts in both roles, under its own number twice.
    let piggy = pair.upgrade;
    let mut accounts = pair.accounts(1);
    (accounts.burn_mint, accounts.burn_token) = (piggy.mint, piggy.token);
    (accounts.burn_metadata, accounts.burn_edition) = (piggy.metadata, piggy.edition);
    let instruction = crate::harness::migrate_with(&accounts, piggy.number, piggy.number, 1);
    // Anchor is first: it takes no account twice that an instruction
    // writes, and the token account is one.
    refuse_at(
        &mut pair,
        instruction,
        ErrorCode::ConstraintDuplicateMutableAccount,
        "upgrade_token",
    );
    // The same under its own number and the other piggy's.
    let instruction = crate::harness::migrate_with(&accounts, pair.burn.number, piggy.number, 1);
    refuse_at(
        &mut pair,
        instruction,
        ErrorCode::ConstraintDuplicateMutableAccount,
        "upgrade_token",
    );

    // Were there two token accounts that each held the piggy, which no
    // cluster has for a mint that issued one token, the numbers would decide
    // it: C2 for the same number, C3 for two.
    let second = Keypair::new().pubkey();
    token_account_at(&mut pair.test, second, piggy.mint, pair.holder.pubkey(), 1);
    accounts.burn_token = second;
    let instruction = crate::harness::migrate_with(&accounts, piggy.number, piggy.number, 1);
    pair.refuse_with(instruction, 1, MigrationError::SamePiggy);
    let instruction = crate::harness::migrate_with(&accounts, pair.burn.number, piggy.number, 1);
    pair.refuse_with(instruction, 1, MigrationError::WrongMint);
}

// C3: each mint is the one the table lists under that number.

/// Design §9: "A real mint under the wrong number: refused (C3)."
#[test]
fn a_real_mint_under_the_wrong_number_is_refused() {
    let mut pair = pair();
    let accounts = pair.accounts(1);
    let (burn, upgrade) = (pair.burn.number, pair.upgrade.number);
    for (burn_number, upgrade_number) in [
        // Each piggy under the other's number.
        (upgrade, burn),
        // The burned piggy under a neighbour's number, and under the last.
        (burn + 1, upgrade),
        (10_000, upgrade),
        // The upgraded piggy under a neighbour's number: the new piggy would
        // be named after a piggy that somebody else holds, or held.
        (burn, upgrade + 1),
        (burn, 10_000),
    ] {
        let instruction = crate::harness::migrate_with(&accounts, burn_number, upgrade_number, 1);
        pair.refuse_with(instruction, 1, MigrationError::WrongMint);
    }
}

/// A holder with `other`, which is no Piggy SOL Gang, and with a real one.
/// It tries `other` in each role, under its own collection's number and
/// under the numbers of real piggies.
fn refuse_what_is_no_piggy(other: &Fixture) {
    for as_burn in [true, false] {
        let mut pair = if as_burn {
            pair_of(other, &SOL_GANG_1)
        } else {
            pair_of(&SOL_GANG_3, other)
        };
        let accounts = pair.accounts(1);
        let (real, fake) = if as_burn {
            (pair.upgrade.number, pair.burn.number)
        } else {
            (pair.burn.number, pair.upgrade.number)
        };
        for number in [fake, 2, 804, 5_000, 10_000] {
            let instruction = if as_burn {
                crate::harness::migrate_with(&accounts, number, real, 1)
            } else {
                crate::harness::migrate_with(&accounts, real, number, 1)
            };
            pair.refuse_with(instruction, 1, MigrationError::WrongMint);
        }
    }
}

/// Design §9: "Burn something that isn't a PSG: Girl Gang: refused (C3)."
/// The old app took any NFT in a piggy's place.
#[test]
fn a_girl_gang_piggy_is_refused() {
    refuse_what_is_no_piggy(&GIRL_GANG_1310);
}

/// Design §9: "Burn something that isn't a PSG: Pig Mud: refused (C3)."
#[test]
fn a_pig_mud_is_refused() {
    refuse_what_is_no_piggy(&PIG_MUD_2);
}

/// Design §9: "Burn something that isn't a PSG: a copy with the same name:
/// refused (C3)." A copy has the piggy's name, symbol and creators, and a
/// mint of its own.
#[test]
fn a_copy_with_a_piggys_name_is_refused() {
    for as_burn in [true, false] {
        let mut pair = pair();
        let holder = pair.holder.pubkey();
        // A copy of the very piggy that it takes the place of.
        let original = if as_burn { pair.burn } else { pair.upgrade };
        let fake = copy(&mut pair.test, original.number, holder);
        let name = crate::piggies::metadata(&pair.test, &fake.mint)
            .unwrap()
            .name;
        assert_eq!(name.trim_end_matches('\0'), format!("#{}", original.number));
        if as_burn {
            pair.burn = fake;
        } else {
            pair.upgrade = fake;
        }
        pair.refuse_with(pair.migrate(1), 1, MigrationError::WrongMint);
    }
}

// C4: the upgraded piggy has new art.

/// Design §9: "Upgrade one of the 79 without art: refused (C4)."
#[test]
fn a_piggy_without_new_art_cannot_be_upgraded() {
    let mut pair = pair_of(&SOL_GANG_3, &SOL_GANG_804);
    pair.refuse_with(pair.migrate(1), 1, MigrationError::NoArt);
}

// C5: each token account belongs to the holder, is for that mint and holds
// exactly 1.

/// Design §9: "A piggy held in escrow: refused, nothing burned." A listed or
/// staked piggy is in a token account that an escrow owns.
#[test]
fn a_piggy_in_escrow_is_refused() {
    for in_escrow in [&SOL_GANG_3, &SOL_GANG_1] {
        let mut pair = pair();
        let escrow = Keypair::new().pubkey();
        let piggy = mainnet_piggy(&mut pair.test, in_escrow, escrow);
        // The holder's own token account for the piggy is empty now.
        let holder = pair.holder.pubkey();
        let account = if in_escrow.number == pair.burn.number {
            token_account_at(&mut pair.test, pair.burn.token, piggy.mint, holder, 0);
            "burn_token"
        } else {
            token_account_at(&mut pair.test, pair.upgrade.token, piggy.mint, holder, 0);
            "upgrade_token"
        };
        // With its own empty account, and with the escrow's.
        let instruction = pair.migrate(1);
        refuse_as(&mut pair, instruction, MigrationError::NotOneToken, account);
        let mut accounts = pair.accounts(1);
        if in_escrow.number == pair.burn.number {
            accounts.burn_token = piggy.token;
        } else {
            accounts.upgrade_token = piggy.token;
        }
        let instruction = pair.migrate_with(&accounts, 1);
        refuse_as(
            &mut pair,
            instruction,
            MigrationError::NotTheHolders,
            account,
        );
    }
}

/// Design §9: "A piggy in a frozen token account: refused, nothing burned."
/// A piggy that is locked in its holder's wallet: the holder's own, and
/// frozen for a delegate. The Token program refuses to burn it, and what the
/// migration burned before it is undone.
#[test]
fn a_piggy_in_a_frozen_token_account_is_refused() {
    for frozen_is_burned in [true, false] {
        let mut pair = pair();
        let (holder, locker) = (pair.holder.insecure_clone(), pair.test.wallet());
        let frozen = if frozen_is_burned {
            pair.burn
        } else {
            pair.upgrade
        };
        pair.test.send(
            &[
                approve(frozen.token, holder.pubkey(), locker.pubkey()),
                freeze_delegated(&frozen, locker.pubkey()),
            ],
            &[&holder, &locker],
        );
        let account = crate::piggies::token_account(&pair.test, &frozen.token).unwrap();
        assert_eq!(account.state, spl_token::state::AccountState::Frozen);

        let failed = pair.refuse(pair.migrate(1), 1);
        assert_eq!(custom_error(&failed), ACCOUNT_FROZEN);
        assert_eq!(failed_program(&failed), spl_token::ID);
        // The other piggy's burn ran first when the upgraded one is frozen,
        // and the failure undid it: `refuse` found both as they were.
        let burns = failed
            .meta
            .logs
            .iter()
            .filter(|line| line.contains("IX: Burn"))
            .count();
        assert_eq!(burns, if frozen_is_burned { 1 } else { 2 });
    }
}

/// C5: a token account for another mint, the holder's own included.
#[test]
fn a_token_account_for_another_mint_is_refused() {
    let mut pair = pair();
    // The token account of a third piggy of the holder's, in each piggy's
    // place.
    let third = mainnet_piggy(&mut pair.test, &SOL_GANG_804, pair.holder.pubkey());
    let mut accounts = pair.accounts(1);
    accounts.burn_token = third.token;
    let instruction = pair.migrate_with(&accounts, 1);
    refuse_as(
        &mut pair,
        instruction,
        MigrationError::TokenOfAnotherMint,
        "burn_token",
    );

    let mut accounts = pair.accounts(1);
    accounts.upgrade_token = third.token;
    let instruction = pair.migrate_with(&accounts, 1);
    refuse_as(
        &mut pair,
        instruction,
        MigrationError::TokenOfAnotherMint,
        "upgrade_token",
    );

    // One piggy's token account for both: Anchor takes no account twice
    // that an instruction writes, and says so before the mint is compared.
    for token in [pair.burn.token, pair.upgrade.token] {
        let mut accounts = pair.accounts(1);
        (accounts.burn_token, accounts.upgrade_token) = (token, token);
        let instruction = pair.migrate_with(&accounts, 1);
        refuse_at(
            &mut pair,
            instruction,
            ErrorCode::ConstraintDuplicateMutableAccount,
            "upgrade_token",
        );
    }
}

/// C5: an account that isn't a token account at all.
#[test]
fn an_account_that_is_no_token_account_is_refused() {
    let mut pair = pair();
    // The piggy's metadata is Token Metadata's account, and the holder's
    // wallet the system program's.
    for other in [pair.burn.metadata, pair.holder.pubkey()] {
        let mut accounts = pair.accounts(1);
        accounts.burn_token = other;
        let instruction = pair.migrate_with(&accounts, 1);
        refuse_at(
            &mut pair,
            instruction,
            ErrorCode::AccountOwnedByWrongProgram,
            "burn_token",
        );
    }
    // An address that holds nothing.
    let mut accounts = pair.accounts(1);
    accounts.upgrade_token = Keypair::new().pubkey();
    let instruction = pair.migrate_with(&accounts, 1);
    refuse_at(
        &mut pair,
        instruction,
        ErrorCode::AccountNotInitialized,
        "upgrade_token",
    );
}

/// A token account that somebody else closes: its holder set a close
/// authority, so the holder's burn can't close it. The Token program refuses
/// inside the burn, and nothing is burned.
#[test]
fn a_token_account_that_its_holder_cannot_close_is_refused() {
    for is_burned in [true, false] {
        let mut pair = pair();
        let (holder, other) = (pair.holder.insecure_clone(), Keypair::new().pubkey());
        let piggy = if is_burned { pair.burn } else { pair.upgrade };
        pair.test.send(
            &[set_close_authority(piggy.token, holder.pubkey(), other)],
            &[&holder],
        );
        let failed = pair.refuse(pair.migrate(1), 1);
        assert_eq!(custom_error(&failed), OWNER_MISMATCH);
        assert_eq!(failed_program(&failed), spl_token::ID);
    }
}

/// The program leaves a piggy's metadata and edition to Token Metadata,
/// which holds each to the mint: another piggy's, or an account that is
/// neither, fails the burn, and nothing is burned.
#[test]
fn token_metadata_holds_the_metadata_and_the_edition_to_the_mint() {
    let mut pair = pair();
    let (burn, upgrade) = (pair.burn, pair.upgrade);
    let wallet = pair.holder.pubkey();

    let mut refuse = |change: &dyn Fn(&mut migration::accounts::Migrate),
                      error: MplTokenMetadataError| {
        let mut accounts = pair.accounts(1);
        change(&mut accounts);
        let failed = pair.refuse(pair.migrate_with(&accounts, 1), 1);
        let logs = failed.meta.pretty_logs();
        assert_eq!(failed_program(&failed), mpl_token_metadata::ID, "{logs}");
        assert_eq!(custom_error(&failed), error as u32, "{logs}");
    };
    // The other piggy's metadata for the piggy that is burned first: it
    // names another mint.
    refuse(
        &|accounts| accounts.burn_metadata = upgrade.metadata,
        MplTokenMetadataError::MintMismatch,
    );
    refuse(
        &|accounts| {
            accounts.burn_metadata = upgrade.metadata;
            accounts.upgrade_metadata = burn.metadata;
        },
        MplTokenMetadataError::MintMismatch,
    );
    // And for the piggy that is burned second: by then the first burn has
    // closed that metadata, and the failure undoes the first burn too.
    refuse(
        &|accounts| accounts.upgrade_metadata = burn.metadata,
        MplTokenMetadataError::IncorrectOwner,
    );
    // The same for the editions: another mint's isn't at this mint's
    // address, and the first piggy's is closed by the time of the second.
    refuse(
        &|accounts| accounts.burn_edition = upgrade.edition,
        MplTokenMetadataError::DerivedKeyInvalid,
    );
    refuse(
        &|accounts| accounts.upgrade_edition = burn.edition,
        MplTokenMetadataError::IncorrectOwner,
    );
    // An account that isn't Token Metadata's, as either.
    refuse(
        &|accounts| accounts.burn_metadata = wallet,
        MplTokenMetadataError::IncorrectOwner,
    );
    refuse(
        &|accounts| accounts.upgrade_edition = wallet,
        MplTokenMetadataError::IncorrectOwner,
    );
}

// C6: the collection is Piggy Gang's address, fixed in the program.

/// Design §9: "Another collection: refused (C6)." Even one that names the
/// program's delegate, so that mpl-core would let the program create in it.
#[test]
fn another_collection_is_refused() {
    let mut pair = pair();
    let other = core::another_collection(&mut pair.test);
    assert_eq!(
        core::collection_at(&pair.test, &other)
            .plugin_list
            .update_delegate
            .unwrap()
            .update_delegate
            .additional_delegates,
        [crate::harness::delegate()]
    );
    // And a copy of Piggy Gang's own, byte for byte, at another address.
    let copy = Keypair::new().pubkey();
    let account = pair.test.svm.get_account(&COLLECTION).unwrap();
    pair.test.svm.set_account(copy, account).unwrap();

    for collection in [other, copy] {
        let mut accounts = pair.accounts(1);
        accounts.collection = collection;
        let instruction = pair.migrate_with(&accounts, 1);
        refuse_as(
            &mut pair,
            instruction,
            MigrationError::WrongCollection,
            "collection",
        );
    }
}

// C7: mpl-core, Token Metadata, SPL Token and the system program are the
// real ones.

/// Design §9: "A fake mpl-core or Token Metadata: refused (C7)." A copy of
/// the real program at another address is somebody else's program, which
/// would get the holder's signature, and for mpl-core the delegate's.
#[test]
fn a_fake_program_is_refused() {
    let mut pair = pair();
    let (fake_core, fake_token_metadata) = (Keypair::new().pubkey(), Keypair::new().pubkey());
    load_program_at(&mut pair.test.svm, mpl_core::ID, "mpl_core.so", fake_core);
    load_program_at(
        &mut pair.test.svm,
        mpl_token_metadata::ID,
        "mpl_token_metadata.so",
        fake_token_metadata,
    );

    let mut accounts = pair.accounts(1);
    accounts.mpl_core_program = fake_core;
    let instruction = pair.migrate_with(&accounts, 1);
    refuse_at(
        &mut pair,
        instruction,
        ErrorCode::InvalidProgramId,
        "mpl_core_program",
    );

    let mut accounts = pair.accounts(1);
    accounts.token_metadata_program = fake_token_metadata;
    let instruction = pair.migrate_with(&accounts, 1);
    refuse_at(
        &mut pair,
        instruction,
        ErrorCode::InvalidProgramId,
        "token_metadata_program",
    );

    // Another program in the Token program's place, and in the system
    // program's: each of the real ones in the other's.
    let mut accounts = pair.accounts(1);
    accounts.token_program = system_program::ID;
    let instruction = pair.migrate_with(&accounts, 1);
    refuse_at(
        &mut pair,
        instruction,
        ErrorCode::InvalidProgramId,
        "token_program",
    );

    let mut accounts = pair.accounts(1);
    accounts.system_program = spl_token::ID;
    let instruction = pair.migrate_with(&accounts, 1);
    refuse_at(
        &mut pair,
        instruction,
        ErrorCode::InvalidProgramId,
        "system_program",
    );

    // The two Metaplex programs in each other's place.
    let mut accounts = pair.accounts(1);
    accounts.mpl_core_program = mpl_token_metadata::ID;
    accounts.token_metadata_program = mpl_core::ID;
    let instruction = pair.migrate_with(&accounts, 1);
    refuse_at(
        &mut pair,
        instruction,
        ErrorCode::InvalidProgramId,
        "mpl_core_program",
    );
}

/// C7: another sysvar in the place of the Instructions sysvar, which Token
/// Metadata's burn takes.
#[test]
fn another_sysvar_is_refused() {
    let mut pair = pair();
    let clock = Pubkey::from_str_const("SysvarC1ock11111111111111111111111111111111");
    assert_ne!(clock, SYSVAR_INSTRUCTIONS);
    let mut accounts = pair.accounts(1);
    accounts.sysvar_instructions = clock;
    let instruction = pair.migrate_with(&accounts, 1);
    refuse_at(
        &mut pair,
        instruction,
        ErrorCode::ConstraintAddress,
        "sysvar_instructions",
    );
}

/// The two addresses that the program signs for are its own, for its own
/// seeds: it signs for no address that a caller chooses.
#[test]
fn the_program_signs_for_its_own_two_addresses_only() {
    let mut pair = pair();
    // Anything else in the delegate's place: the collection's root, the
    // holder, and the new piggy's own address.
    let root = core::collection(&pair.test).base.update_authority;
    for other in [
        root,
        pair.holder.pubkey(),
        crate::harness::asset(&pair.upgrade.mint, 1),
    ] {
        let mut accounts = pair.accounts(1);
        accounts.delegate = other;
        let instruction = pair.migrate_with(&accounts, 1);
        refuse_at(
            &mut pair,
            instruction,
            ErrorCode::ConstraintSeeds,
            "delegate",
        );
    }
    // Anything else in the new piggy's place: another nonce's address, the
    // burned piggy's address for this nonce, the delegate's, and an address
    // with a key, which could sign for itself.
    for other in [
        crate::harness::asset(&pair.upgrade.mint, 2),
        crate::harness::asset(&pair.burn.mint, 1),
        crate::harness::delegate(),
        Keypair::new().pubkey(),
    ] {
        let mut accounts = pair.accounts(1);
        accounts.asset = other;
        let instruction = pair.migrate_with(&accounts, 1);
        refuse_at(&mut pair, instruction, ErrorCode::ConstraintSeeds, "asset");
    }
}

/// A holder with nothing but a wallet has nothing to migrate: the fixtures put
/// every piggy somewhere, and a mint alone is no piggy.
#[test]
fn a_holder_without_the_piggies_is_refused() {
    let mut test = Test::open();
    let (holder, other) = (test.wallet(), Keypair::new().pubkey());
    // Both piggies are in somebody else's wallet.
    let burn = mainnet_piggy(&mut test, &SOL_GANG_3, other);
    let upgrade = mainnet_piggy(&mut test, &SOL_GANG_1, other);
    let mut pair = Pair {
        test,
        holder,
        burn,
        upgrade,
    };
    let failed = pair.refuse(pair.migrate(1), 1);
    assert_refused_with(&failed, MigrationError::NotTheHolders);
}
