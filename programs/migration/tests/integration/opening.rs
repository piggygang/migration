//! Opening and closing migrations, which is the root's: the Squads vault
//! names the program's delegate on the collection, and takes it away again.
//! And what a migration does while the delegate isn't there, or when its
//! create fails for another reason: nothing.

use {
    crate::{
        core,
        harness::{custom_error, delegate, failed_program, Test},
        migrate::{pair, Pair},
        piggies::{is_burned, SOL_GANG_1, SOL_GANG_3},
        squads::{self, Vault},
    },
    anchor_lang::{
        prelude::Pubkey,
        solana_program::{instruction::Instruction, system_instruction},
        system_program,
    },
    litesvm::types::FailedTransactionMetadata,
    migration::cluster::COLLECTION,
    mpl_core::{errors::MplCoreError, types::PluginAuthority},
    solana_signer::Signer,
};

/// mpl-core's `NoApprovals`: nothing that may approve the instruction did.
/// A create in a collection is approved by its update authority, or by an
/// update delegate that the collection names.
const NO_APPROVALS: u32 = MplCoreError::NoApprovals as u32;
/// mpl-core's `InvalidAuthority`: the signer isn't the collection's update
/// authority, which alone adds a plugin of the authority's.
const INVALID_AUTHORITY: u32 = MplCoreError::InvalidAuthority as u32;
/// The system program's `AccountAlreadyInUse`: an account can't be created
/// at an address that holds lamports.
const ACCOUNT_ALREADY_IN_USE: u32 = 0;
/// Squads' `NotAMember`.
const NOT_A_MEMBER: u32 = 6005;

/// The bytes of the one transaction that opens migrations.
pub const OPENING_BYTES: usize = 688;
/// What the collection grows by when it names one delegate, and what that
/// costs its payer at mainnet's rent of 2026-12-29.
pub const DELEGATE_BYTES: usize = 47;
pub const DELEGATE_RENT: u64 = 121_025;

/// How many times `failed`'s transaction got as far as Token Metadata's
/// burn, before it failed and undid them.
fn burns(failed: &FailedTransactionMetadata) -> usize {
    failed
        .meta
        .logs
        .iter()
        .filter(|line| line.contains("IX: Burn"))
        .count()
}

/// Design §6: "Open migrations: add the UpdateDelegate plugin naming the
/// program's delegate address. Vault, one transaction."
#[test]
fn the_vault_opens_migrations_with_one_transaction() {
    let mut test = Test::new();
    let vault = Vault::new(&mut test);
    let member = vault.member().pubkey();
    // Mainnet today: the collection has its royalties, and no delegate.
    let before = core::collection(&test);
    assert!(before.plugin_list.update_delegate.is_none());
    assert!(before.plugin_list.royalties.is_some());
    let account = test.svm.get_account(&COLLECTION).unwrap();
    let paid = test.lamports(&member);

    let sent = vault.open_migrations(&mut test);
    println!(
        "opening migrations: {} bytes, {} units",
        sent.bytes,
        sent.units()
    );
    // One transaction, which the member alone signs: the vault transaction,
    // its proposal, the approval and the execution (docs/migrate.md, "Opening
    // and closing").
    assert_eq!(sent.bytes, OPENING_BYTES);
    assert!(sent.units() < 100_000);

    // The delegate list holds exactly the program's address. A list that
    // came out empty would leave migrations closed without an error.
    assert_eq!(core::delegates(&test), Some(vec![delegate()]));
    // The plugin's own authority stays with the root: the delegate can't
    // name another.
    let after = core::collection(&test);
    let plugin = after.plugin_list.update_delegate.as_ref().unwrap();
    assert_eq!(
        plugin.base.authority.authority_type,
        PluginAuthority::UpdateAuthority.into()
    );
    assert_eq!(plugin.base.authority.address, None);
    // The root, the name, the URI, the two counters and the royalties are
    // what they were.
    assert_eq!(after.base, before.base);
    assert_eq!(after.base.update_authority, vault.address);
    assert_eq!(after.plugin_list.royalties, before.plugin_list.royalties);

    // The vault holds nothing, before and after: the member paid the rent
    // of the collection's growth, the fee and Squads' two accounts.
    assert_eq!(test.lamports(&vault.address), 0);
    let grown = test.svm.get_account(&COLLECTION).unwrap();
    let rent = |account: &solana_account::Account| {
        test.svm
            .minimum_balance_for_rent_exemption(account.data.len())
    };
    // The plugin and its record are 47 bytes, and mpl-core has the payer
    // add their rent to what the collection held.
    assert_eq!(grown.data.len(), account.data.len() + DELEGATE_BYTES);
    assert_eq!(
        grown.lamports - account.lamports,
        rent(&grown) - rent(&account)
    );
    assert_eq!(grown.lamports - account.lamports, DELEGATE_RENT);
    assert!(test.lamports(&member) < paid - (grown.lamports - account.lamports));
}

/// Opening migrations is the root's alone: nobody else adds the delegate.
#[test]
fn only_the_root_opens_migrations() {
    let mut test = Test::new();
    let vault = Vault::new(&mut test);
    let before = test.svm.get_account(&COLLECTION).unwrap();
    // A stranger, and a member of the multisig in its own name: each signs
    // mpl-core's instruction as the authority, and is none.
    let stranger = test.wallet();
    for signer in [&stranger, vault.member()] {
        let open = core::add_update_delegate(signer.pubkey(), signer.pubkey());
        let failed = test.fail(&[open], &[signer]);
        assert_eq!(failed_program(&failed), mpl_core::ID);
        assert_eq!(custom_error(&failed), INVALID_AUTHORITY);
    }
    // A stranger that asks the vault: Squads takes a transaction from a
    // member only.
    let open = core::add_update_delegate(vault.address, stranger.pubkey());
    let mut instructions = vault.transaction(&test, &[open]);
    let member = vault.member().pubkey();
    for instruction in &mut instructions {
        for meta in &mut instruction.accounts {
            if meta.pubkey == member {
                meta.pubkey = stranger.pubkey();
            }
        }
    }
    let failed = test.fail(&instructions, &[&stranger]);
    assert_eq!(failed_program(&failed), squads::ID);
    assert_eq!(custom_error(&failed), NOT_A_MEMBER);

    assert_eq!(test.svm.get_account(&COLLECTION).unwrap(), before);
    assert!(core::delegates(&test).is_none());
}

/// Until the root names the delegate, the program has no power over the
/// collection: mainnet today. A migration gets as far as the create, which
/// mpl-core refuses, and both burns are undone.
#[test]
fn before_migrations_open_a_migration_burns_nothing() {
    let mut pair = Pair::in_test(Test::new(), &SOL_GANG_3, &SOL_GANG_1);
    assert!(core::delegates(&pair.test).is_none());
    let failed = pair.refuse(pair.migrate(1), 1);
    assert_eq!(failed_program(&failed), mpl_core::ID);
    assert_eq!(custom_error(&failed), NO_APPROVALS);
    assert_eq!(burns(&failed), 2);
}

/// Design §9: "Delegate removed by the vault: every migration fails, nothing
/// burned." And design §6: closing is one transaction of the vault's, and
/// the real switch.
#[test]
fn the_vault_closes_migrations_and_every_migration_fails() {
    let mut test = Test::new();
    let vault = Vault::new(&mut test);
    let closed = test.svm.get_account(&COLLECTION).unwrap();
    vault.open_migrations(&mut test);
    let mut pair = Pair::in_test(test, &SOL_GANG_3, &SOL_GANG_1);

    vault.close_migrations(&mut pair.test);
    // The plugin is gone, and the delegate with it. The collection is, byte
    // for byte and lamport for lamport, what it was before migrations opened.
    assert!(core::delegates(&pair.test).is_none());
    assert_eq!(pair.test.svm.get_account(&COLLECTION).unwrap(), closed);

    // A migration that was ready before the close, and one built after it.
    for nonce in [1, 2] {
        let failed = pair.refuse(pair.migrate(nonce), nonce);
        assert_eq!(failed_program(&failed), mpl_core::ID);
        assert_eq!(custom_error(&failed), NO_APPROVALS);
        assert_eq!(burns(&failed), 2);
    }

    // The vault opens migrations again, and the same holder migrates the same
    // pair.
    vault.open_migrations(&mut pair.test);
    pair.send(&[pair.migrate(2)]);
    assert!(is_burned(&pair.test, &pair.burn));
    assert!(is_burned(&pair.test, &pair.upgrade));
    assert_eq!(pair.new_piggy(2).unwrap().base.name, "#1");
}

/// The root keeps every power while migrations are open, and uses none of the
/// program's: it renames the collection and names it back, in its own name.
#[test]
fn the_root_stays_in_charge_while_migrations_are_open() {
    let mut test = Test::new();
    let vault = Vault::new(&mut test);
    vault.open_migrations(&mut test);
    let member = vault.member().pubkey();
    let name = core::collection(&test).base.name;

    vault.run(
        &mut test,
        core::rename_collection(vault.address, member, "Renamed"),
    );
    assert_eq!(core::collection(&test).base.name, "Renamed");
    vault.run(
        &mut test,
        core::rename_collection(vault.address, member, &name),
    );
    assert_eq!(core::collection(&test).base.name, name);
    // The delegate is still the program's, and nobody signs for it outside
    // the program: an instruction that names it as its authority needs a
    // signature that no key can give.
    assert_eq!(core::delegates(&test), Some(vec![delegate()]));
    assert!(!delegate().is_on_curve());
}

/// The lamports that make an address unusable for a new account: what an
/// empty account needs to be exempt from rent.
fn fund(test: &mut Test, address: Pubkey) -> Instruction {
    let lamports = test.svm.minimum_balance_for_rent_exemption(0);
    // 0.00033 SOL, at mainnet's rent of 2026-12-29.
    assert_eq!(lamports, 329_600);
    system_instruction::transfer(&test.payer.pubkey(), &address, lamports)
}

/// Design §9: "`create` fails after both burns: both piggies are still
/// there." The burns run first, and a create that fails undoes them: here
/// because the new piggy's address is taken.
#[test]
fn a_create_that_fails_undoes_both_burns() {
    let mut pair = pair();
    let asset = crate::harness::asset(&pair.upgrade.mint, 1);
    let taken = fund(&mut pair.test, asset);
    pair.test.send(&[taken], &[]);

    let failed = pair.refuse(pair.migrate(1), 1);
    // Both burns ran, and Token Metadata ended each without an error.
    assert_eq!(burns(&failed), 2);
    let burned = failed
        .meta
        .logs
        .iter()
        .filter(|line| line.ends_with(&format!("Program {} success", mpl_token_metadata_id())))
        .count();
    assert_eq!(burned, 2);
    // The create failed where mpl-core has the system program make the
    // account.
    assert_eq!(failed_program(&failed), system_program::ID);
    assert_eq!(custom_error(&failed), ACCOUNT_ALREADY_IN_USE);
    // `refuse` found both piggies as they were: live, and the holder's.
    assert!(!is_burned(&pair.test, &pair.burn));
    assert!(!is_burned(&pair.test, &pair.upgrade));
}

fn mpl_token_metadata_id() -> Pubkey {
    anchor_spl::metadata::mpl_token_metadata::ID
}

/// Design §9: "SOL sent to the new piggy's address first: that nonce fails,
/// the next works." Anyone can take an address, and nobody can take them
/// all: the app draws the nonce at random.
#[test]
fn lamports_at_the_new_piggys_address_block_that_nonce_alone() {
    let mut pair = pair();
    // Somebody takes the addresses of the nonces 1 and 2 for this piggy.
    for nonce in [1, 2] {
        let asset = crate::harness::asset(&pair.upgrade.mint, nonce);
        let taken = fund(&mut pair.test, asset);
        pair.test.send(&[taken], &[]);
    }
    for nonce in [1, 2] {
        let failed = pair.refuse(pair.migrate(nonce), nonce);
        assert_eq!(failed_program(&failed), system_program::ID);
        assert_eq!(custom_error(&failed), ACCOUNT_ALREADY_IN_USE);
    }
    // The next nonce's address is free, and the same pair migrates there.
    pair.send(&[pair.migrate(3)]);
    assert!(is_burned(&pair.test, &pair.burn));
    assert!(is_burned(&pair.test, &pair.upgrade));
    assert_eq!(pair.new_piggy(3).unwrap().base.owner, pair.holder.pubkey());
    // What somebody sent to the other addresses stays there, and is nobody's.
    for nonce in [1, 2] {
        let asset = crate::harness::asset(&pair.upgrade.mint, nonce);
        let account = pair.test.account(&asset).unwrap();
        assert_eq!(account.owner, system_program::ID);
        assert!(account.data.is_empty());
    }
}
