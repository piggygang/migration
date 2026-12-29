//! Piggies for the tests: clones of mainnet's, from the fixtures, and what
//! isn't a Piggy SOL Gang. Token Metadata is the program mainnet runs, and
//! its instructions come from the crate's builders.

use {
    crate::harness::{fixture_account, try_fixture_account, Test},
    anchor_lang::{
        prelude::Pubkey,
        solana_program::{instruction::Instruction, program_option::COption, program_pack::Pack},
    },
    anchor_spl::{
        associated_token::{self, get_associated_token_address},
        metadata::mpl_token_metadata::{
            self,
            accounts::{MasterEdition, Metadata},
            instructions::{
                CreateV1Builder, FreezeDelegatedAccountBuilder, MintV1Builder,
                SetAndVerifySizedCollectionItemBuilder,
            },
            types::{CollectionDetails, Creator, PrintSupply, TokenStandard},
        },
        token::spl_token,
    },
    solana_account::Account,
    solana_keypair::Keypair,
    solana_signer::Signer,
};

/// A piggy among the fixtures: its files' prefix, and its number.
pub struct Fixture {
    pub name: &'static str,
    /// A Piggy SOL Gang's number, which its row in the mint table has. For
    /// anything else, the number of its own collection, which the table
    /// lists under another mint.
    pub number: u16,
}

/// Piggy SOL Gang #1 and #3: each has new art.
pub const SOL_GANG_1: Fixture = Fixture {
    name: "sol_gang_1",
    number: 1,
};
pub const SOL_GANG_3: Fixture = Fixture {
    name: "sol_gang_3",
    number: 3,
};
/// Piggy SOL Gang #195: one of the 16 live piggies whose metadata names no
/// token standard. It has new art.
pub const SOL_GANG_195: Fixture = Fixture {
    name: "sol_gang_195",
    number: 195,
};
/// Piggy SOL Gang #804: one of the 79 piggies without new art, and one of
/// the 14 of them that are live.
pub const SOL_GANG_804: Fixture = Fixture {
    name: "sol_gang_804",
    number: 804,
};
/// Piggy Girl Gang #1310: the team's other collection of the same years,
/// under the same creator and update authority. Not a Piggy SOL Gang.
pub const GIRL_GANG_1310: Fixture = Fixture {
    name: "girl_gang_1310",
    number: 1310,
};
/// Pig Mud #2: the team's third collection. Not a Piggy SOL Gang.
pub const PIG_MUD_2: Fixture = Fixture {
    name: "pig_mud_2",
    number: 2,
};

/// A piggy in a wallet: what a migration names of it.
#[derive(Clone, Copy, Debug)]
pub struct Piggy {
    pub number: u16,
    pub mint: Pubkey,
    /// The token account that holds it.
    pub token: Pubkey,
    pub metadata: Pubkey,
    pub edition: Pubkey,
}

impl Piggy {
    /// The piggy's four accounts: what a burn changes or closes.
    pub fn accounts(&self) -> [Pubkey; 4] {
        [self.mint, self.token, self.metadata, self.edition]
    }
}

/// A piggy as mainnet has it, among the fixtures: its mint, its metadata and
/// its master edition go into the VM at their mainnet addresses, byte for
/// byte. Nobody here can sign for the wallet that holds it on mainnet, so
/// its one token is in `owner`'s associated token account here.
pub fn mainnet_piggy(test: &mut Test, fixture: &Fixture, owner: Pubkey) -> Piggy {
    let (mint, account) = fixture_account(&format!("{}_mint", fixture.name));
    assert_eq!(account.owner, spl_token::ID);
    test.svm.set_account(mint, account).unwrap();
    assert_eq!(supply(test, &mint), 1);

    let (metadata, account) = fixture_account(&format!("{}_metadata", fixture.name));
    assert_eq!(metadata, Metadata::find_pda(&mint).0);
    assert_eq!(account.owner, mpl_token_metadata::ID);
    test.svm.set_account(metadata, account).unwrap();

    // An old NFT can be without a master edition: the address then holds
    // nothing, here as on mainnet.
    let edition = MasterEdition::find_pda(&mint).0;
    if let Some((address, account)) = try_fixture_account(&format!("{}_edition", fixture.name)) {
        assert_eq!(address, edition);
        assert_eq!(account.owner, mpl_token_metadata::ID);
        test.svm.set_account(edition, account).unwrap();
    }

    Piggy {
        number: fixture.number,
        mint,
        token: hold(test, mint, owner),
        metadata,
        edition,
    }
}

/// Puts the one token of `mint` into `owner`'s associated token account,
/// which the VM gets as the Token program would have made it. Returns the
/// token account.
pub fn hold(test: &mut Test, mint: Pubkey, owner: Pubkey) -> Pubkey {
    let token = get_associated_token_address(&owner, &mint);
    token_account_at(test, token, mint, owner, 1);
    token
}

/// A token account of `owner` for `mint` at `address`, with `amount` tokens:
/// initialized, neither delegated nor frozen, and exempt from rent.
pub fn token_account_at(
    test: &mut Test,
    address: Pubkey,
    mint: Pubkey,
    owner: Pubkey,
    amount: u64,
) {
    let mut data = vec![0; spl_token::state::Account::LEN];
    spl_token::state::Account {
        mint,
        owner,
        amount,
        delegate: COption::None,
        state: spl_token::state::AccountState::Initialized,
        is_native: COption::None,
        delegated_amount: 0,
        close_authority: COption::None,
    }
    .pack_into_slice(&mut data);
    let account = Account {
        lamports: test.svm.minimum_balance_for_rent_exemption(data.len()),
        data,
        owner: spl_token::ID,
        executable: false,
        rent_epoch: 0,
    };
    test.svm.set_account(address, account).unwrap();
}

/// What the mint at `address` has issued: 1 for a live piggy, 0 for a burned
/// one.
pub fn supply(test: &Test, address: &Pubkey) -> u64 {
    let account = test.svm.get_account(address).unwrap();
    assert_eq!(account.owner, spl_token::ID);
    spl_token::state::Mint::unpack(&account.data)
        .unwrap()
        .supply
}

/// The token account at `address` as the Token program holds it, or `None`
/// once it is closed.
pub fn token_account(test: &Test, address: &Pubkey) -> Option<spl_token::state::Account> {
    let account = test.account(address)?;
    assert_eq!(account.owner, spl_token::ID);
    Some(spl_token::state::Account::unpack(&account.data).unwrap())
}

/// The metadata of `mint` as Token Metadata reads it, or `None` once a burn
/// has closed it.
pub fn metadata(test: &Test, mint: &Pubkey) -> Option<Metadata> {
    let account = test.account(&Metadata::find_pda(mint).0)?;
    assert_eq!(account.owner, mpl_token_metadata::ID);
    // A burn can leave one byte behind.
    (account.data.len() > 1).then(|| Metadata::safe_deserialize(&account.data).unwrap())
}

/// Whether `piggy` is as a burn leaves it: nothing issued, and its token
/// account, its metadata and its edition closed.
pub fn is_burned(test: &Test, piggy: &Piggy) -> bool {
    supply(test, &piggy.mint) == 0
        && test.account(&piggy.token).is_none()
        && metadata(test, &piggy.mint).is_none()
        && test.account(&piggy.edition).is_none()
}

/// A copy of a Piggy SOL Gang that anyone can make: an NFT of its own mint
/// with the piggy's name `#number`, its symbol, and its creator and update
/// authority named as unverified creators. The payer mints it to `owner`.
pub fn copy(test: &mut Test, number: u16, owner: Pubkey) -> Piggy {
    let payer = test.payer.pubkey();
    let mint = Keypair::new();
    let metadata = Metadata::find_pda(&mint.pubkey()).0;
    let edition = MasterEdition::find_pda(&mint.pubkey()).0;
    let token = get_associated_token_address(&owner, &mint.pubkey());
    // The real piggy's own, as its metadata among the fixtures names them.
    let original = fixture_account("sol_gang_1_metadata").1;
    let original = Metadata::safe_deserialize(&original.data).unwrap();
    let creators = original
        .creators
        .unwrap()
        .into_iter()
        .map(|creator| Creator {
            // Only its own signature verifies a creator.
            verified: false,
            ..creator
        })
        .collect();
    let create = CreateV1Builder::new()
        .metadata(metadata)
        .master_edition(Some(edition))
        .mint(mint.pubkey(), true)
        .authority(payer)
        .payer(payer)
        .update_authority(payer, true)
        .spl_token_program(Some(spl_token::ID))
        .name(format!("#{number}"))
        .symbol(original.symbol.trim_end_matches('\0').to_owned())
        .uri(original.uri.trim_end_matches('\0').to_owned())
        .seller_fee_basis_points(original.seller_fee_basis_points)
        .creators(creators)
        .token_standard(TokenStandard::NonFungible)
        .print_supply(PrintSupply::Zero)
        .instruction();
    let mint_to = MintV1Builder::new()
        .token(token)
        .token_owner(Some(owner))
        .metadata(metadata)
        .master_edition(Some(edition))
        .mint(mint.pubkey())
        .authority(payer)
        .payer(payer)
        .spl_token_program(spl_token::ID)
        .spl_ata_program(associated_token::ID)
        .amount(1)
        .instruction();
    test.send(&[create, mint_to], &[&mint]);
    Piggy {
        number,
        mint: mint.pubkey(),
        token,
        metadata,
        edition,
    }
}

/// The Token program's `Approve`: `owner` lets `delegate` move the one token
/// in its token account at `token`. A listing that leaves an NFT in its
/// owner's wallet starts this way.
pub fn approve(token: Pubkey, owner: Pubkey, delegate: Pubkey) -> Instruction {
    spl_token::instruction::approve(&spl_token::ID, &token, &delegate, &owner, &[], 1).unwrap()
}

/// The Token program's `SetAuthority`: `owner` names `other` as the one that
/// closes its token account at `token`. From then on the owner can't.
pub fn set_close_authority(token: Pubkey, owner: Pubkey, other: Pubkey) -> Instruction {
    spl_token::instruction::set_authority(
        &spl_token::ID,
        &token,
        Some(&other),
        spl_token::instruction::AuthorityType::CloseAccount,
        &owner,
        &[],
    )
    .unwrap()
}

/// Token Metadata's `FreezeDelegatedAccount`: the delegate of the token
/// account that holds `piggy` freezes it. An NFT's freeze authority is its
/// master edition, so only Token Metadata freezes one, and only for the
/// account's delegate: how an NFT is staked or locked in its owner's wallet.
pub fn freeze_delegated(piggy: &Piggy, delegate: Pubkey) -> Instruction {
    FreezeDelegatedAccountBuilder::new()
        .delegate(delegate)
        .token_account(piggy.token)
        .edition(piggy.edition)
        .mint(piggy.mint)
        .token_program(spl_token::ID)
        .instruction()
}

/// The NFT of a Metaplex Certified Collection that counts its members, under
/// the payer as its update authority: what the team verifies every live
/// Piggy SOL Gang into. Returns its mint.
pub fn certified_collection(test: &mut Test) -> Pubkey {
    let payer = test.payer.pubkey();
    let mint = Keypair::new();
    let metadata = Metadata::find_pda(&mint.pubkey()).0;
    let edition = MasterEdition::find_pda(&mint.pubkey()).0;
    let create = CreateV1Builder::new()
        .metadata(metadata)
        .master_edition(Some(edition))
        .mint(mint.pubkey(), true)
        .authority(payer)
        .payer(payer)
        .update_authority(payer, true)
        .spl_token_program(Some(spl_token::ID))
        .name("Piggy SOL Gang".into())
        .symbol("PSG".into())
        .uri("https://example.com/collection.json".into())
        .seller_fee_basis_points(0)
        .token_standard(TokenStandard::NonFungible)
        .print_supply(PrintSupply::Zero)
        .collection_details(CollectionDetails::V1 { size: 0 })
        .instruction();
    let mint_to = MintV1Builder::new()
        .token(get_associated_token_address(&payer, &mint.pubkey()))
        .token_owner(Some(payer))
        .metadata(metadata)
        .master_edition(Some(edition))
        .mint(mint.pubkey())
        .authority(payer)
        .payer(payer)
        .spl_token_program(spl_token::ID)
        .spl_ata_program(associated_token::ID)
        .amount(1)
        .instruction();
    test.send(&[create, mint_to], &[&mint]);
    mint.pubkey()
}

/// How many members the certified collection `collection` counts.
pub fn collection_size(test: &Test, collection: &Pubkey) -> u64 {
    match metadata(test, collection).unwrap().collection_details {
        Some(CollectionDetails::V1 { size }) => size,
        other => panic!("no sized collection: {other:?}"),
    }
}

/// Verifies `piggy` into the certified collection `collection`, with Token
/// Metadata's `SetAndVerifySizedCollectionItem`, which the piggy's update
/// authority signs. On mainnet that is the team's key, which nobody here
/// signs for: the clone's metadata names the payer instead, and is otherwise
/// what mainnet has.
pub fn verify_into(test: &mut Test, piggy: &Piggy, collection: Pubkey) {
    let payer = test.payer.pubkey();
    let mut account = test.svm.get_account(&piggy.metadata).unwrap();
    // A metadata account names its update authority after its key.
    account.data[1..33].copy_from_slice(payer.as_ref());
    test.svm.set_account(piggy.metadata, account).unwrap();

    let verify = SetAndVerifySizedCollectionItemBuilder::new()
        .metadata(piggy.metadata)
        .collection_authority(payer)
        .payer(payer)
        .update_authority(payer)
        .collection_mint(collection)
        .collection(Metadata::find_pda(&collection).0)
        .collection_master_edition_account(MasterEdition::find_pda(&collection).0)
        .instruction();
    test.send(&[verify], &[]);
    let verified = metadata(test, &piggy.mint).unwrap().collection.unwrap();
    assert!(verified.verified);
    assert_eq!(verified.key, collection);
}
