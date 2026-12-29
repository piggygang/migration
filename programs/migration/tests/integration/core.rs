//! mpl-core as the tests need it: reading Piggy Gang's collection and a new
//! piggy the way mpl-core does, and the root's instructions that open and
//! close migrations. The instructions come from the crate's builders, and the
//! program is the one mainnet runs.

use {
    crate::harness::{delegate, Test},
    anchor_lang::{prelude::Pubkey, solana_program::instruction::Instruction},
    migration::cluster::COLLECTION,
    mpl_core::{
        instructions::{
            AddCollectionPluginV1Builder, CreateCollectionV2Builder,
            RemoveCollectionPluginV1Builder, UpdateCollectionV1Builder,
        },
        types::{Plugin, PluginType, UpdateDelegate},
        Asset, Collection,
    },
    solana_keypair::Keypair,
    solana_signer::Signer,
};

/// Piggy Gang's collection as mpl-core reads it, its plugins included.
pub fn collection(test: &Test) -> Box<Collection> {
    collection_at(test, &COLLECTION)
}

/// The Core collection at `address`.
pub fn collection_at(test: &Test, address: &Pubkey) -> Box<Collection> {
    let account = test.svm.get_account(address).unwrap();
    assert_eq!(account.owner, mpl_core::ID);
    Collection::deserialize(&account.data).unwrap()
}

/// The addresses that the collection's UpdateDelegate plugin names as its
/// additional delegates, or `None` while the collection has no such plugin:
/// migrations are open while this is the program's delegate address alone.
pub fn delegates(test: &Test) -> Option<Vec<Pubkey>> {
    collection(test)
        .plugin_list
        .update_delegate
        .map(|plugin| plugin.update_delegate.additional_delegates)
}

/// The Core asset at `address` as mpl-core reads it, or `None` where the VM
/// has no account.
pub fn asset_at(test: &Test, address: &Pubkey) -> Option<Box<Asset>> {
    let account = test.account(address)?;
    assert_eq!(account.owner, mpl_core::ID);
    Some(Asset::deserialize(&account.data).unwrap())
}

/// mpl-core's `AddCollectionPluginV1`, as `root` opens migrations with it: the
/// UpdateDelegate plugin, with the program's delegate address as its one
/// additional delegate. No authority is named for the plugin, so it stays
/// with the collection's update authority. `payer` pays for the collection's
/// growth.
pub fn add_update_delegate(root: Pubkey, payer: Pubkey) -> Instruction {
    add_update_delegate_to(COLLECTION, root, payer, vec![delegate()])
}

/// `add_update_delegate` for any collection and any delegates.
pub fn add_update_delegate_to(
    collection: Pubkey,
    root: Pubkey,
    payer: Pubkey,
    delegates: Vec<Pubkey>,
) -> Instruction {
    AddCollectionPluginV1Builder::new()
        .collection(collection)
        .payer(payer)
        .authority(Some(root))
        .plugin(Plugin::UpdateDelegate(UpdateDelegate {
            additional_delegates: delegates,
        }))
        .instruction()
}

/// mpl-core's `RemoveCollectionPluginV1`, as `root` closes migrations with it:
/// the UpdateDelegate plugin goes, and every delegate with it. `payer` gets
/// the rent that the collection no longer needs.
pub fn remove_update_delegate(root: Pubkey, payer: Pubkey) -> Instruction {
    RemoveCollectionPluginV1Builder::new()
        .collection(COLLECTION)
        .payer(payer)
        .authority(Some(root))
        .plugin_type(PluginType::UpdateDelegate)
        .instruction()
}

/// mpl-core's `UpdateCollectionV1` signed by `authority`: it renames the
/// collection, which only its root or an update delegate may.
pub fn rename_collection(authority: Pubkey, payer: Pubkey, name: &str) -> Instruction {
    UpdateCollectionV1Builder::new()
        .collection(COLLECTION)
        .payer(payer)
        .authority(Some(authority))
        .new_name(name.to_owned())
        .instruction()
}

/// A Core collection that isn't Piggy Gang's, under the payer as its root,
/// which names the program's delegate address as its update delegate: the
/// program would be allowed to create in it, if it took it.
pub fn another_collection(test: &mut Test) -> Pubkey {
    let payer = test.payer.pubkey();
    let collection = Keypair::new();
    let create = CreateCollectionV2Builder::new()
        .collection(collection.pubkey())
        .payer(payer)
        .name("Piggy Gang".into())
        .uri("https://example.com/collection.json".into())
        .instruction();
    let open = add_update_delegate_to(collection.pubkey(), payer, payer, vec![delegate()]);
    test.send(&[create, open], &[&collection]);
    collection.pubkey()
}
