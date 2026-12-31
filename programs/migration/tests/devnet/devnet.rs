//! Devnet from an empty set-up to a migration, as docs/devnet.md has it: the
//! root mints the test piggies, opens migrations with the program in the place
//! of the app's old key, and a holder migrates.

use {
    crate::{
        core,
        harness::{
            self, anchor_code, code, custom_error, failed_program, sha256, wire_size, Sent, Test,
            LAMPORTS_PER_SOL, MAX_TRANSACTION_BYTES, ROOT as REPOSITORY,
        },
        piggies::{self, is_burned, mainnet_piggy, metadata, token_account, SOL_GANG_1},
    },
    anchor_lang::{
        error::ErrorCode,
        prelude::Pubkey,
        solana_program::{
            instruction::{error::InstructionError, Instruction},
            program_pack::Pack,
        },
    },
    anchor_spl::{metadata::mpl_token_metadata::types::TokenStandard, token::spl_token},
    litesvm::types::FailedTransactionMetadata,
    migration::{cluster, error::MigrationError},
    migration_table::{
        devnet::{self, APP_KEY, COLLECTION, PIGGIES, PROGRAM, ROOT},
        table::Table,
    },
    mpl_core::{errors::MplCoreError, types::UpdateAuthority},
    serde_json::Value,
    solana_account::Account,
    solana_keypair::Keypair,
    solana_message::Message,
    solana_signer::Signer,
    solana_transaction::{Transaction, TransactionError},
};

/// mpl-core's `NoApprovals`: the signer has no say over the collection.
const NO_APPROVALS: u32 = MplCoreError::NoApprovals as u32;
/// What the root pays for all of the test piggies: their accounts' rent, Token
/// Metadata's fees and the transactions' (docs/devnet.md).
const MINTING_LAMPORTS: u64 = 542_958_000;

fn read(path: &str) -> Vec<u8> {
    std::fs::read(format!("{REPOSITORY}/{path}"))
        .unwrap_or_else(|err| panic!("reading {path}: {err}"))
}

fn json(path: &str) -> Value {
    serde_json::from_slice(&read(path)).unwrap()
}

/// Mainnet's table, which has the originals of the test piggies.
fn mainnet() -> Table {
    let csv = String::from_utf8(read("programs/migration/table/mainnet.csv")).unwrap();
    Table::from_csv(&csv).unwrap().whole().unwrap()
}

/// Sends `instructions` as `payer` would, whose key no test has: the VM takes
/// this one transaction without checking its signatures. `signatures` is how
/// many it asks for.
fn try_send_as(
    test: &mut Test,
    payer: Pubkey,
    signatures: u8,
    instructions: &[Instruction],
) -> Result<Sent, Box<FailedTransactionMetadata>> {
    test.svm.expire_blockhash();
    let blockhash = test.svm.latest_blockhash();
    let message = Message::new_with_blockhash(instructions, Some(&payer), &blockhash);
    assert_eq!(message.header.num_required_signatures, signatures);
    let bytes = wire_size(&message);
    assert!(bytes <= MAX_TRANSACTION_BYTES);

    test.svm = std::mem::take(&mut test.svm).with_sigverify(false);
    let result = test
        .svm
        .send_transaction(Transaction::new_unsigned(message));
    test.svm = std::mem::take(&mut test.svm).with_sigverify(true);
    match result {
        Ok(meta) => Ok(Sent { meta, bytes }),
        Err(failed) => Err(Box::new(failed)),
    }
}

/// Sends `instructions` as the root, which signs alone and pays.
fn send_as_root(test: &mut Test, instructions: &[Instruction]) -> Sent {
    try_send_as(test, ROOT, 1, instructions)
        .unwrap_or_else(|failed| panic!("{}\n{}", failed.err, failed.meta.pretty_logs()))
}

/// Devnet with the program deployed and the root funded: the collection's one
/// delegate is still the app's old key.
fn deployed() -> Test {
    let mut test = Test::new();
    test.svm.airdrop(&ROOT, 5 * LAMPORTS_PER_SOL).unwrap();
    test
}

/// The test piggy `number`, minted to `owner` as the tool mints it.
fn mint(test: &mut Test, mainnet: &Table, number: u16, owner: Pubkey) -> devnet::Piggy {
    let rent = test
        .svm
        .minimum_balance_for_rent_exemption(devnet::MINT_LEN as usize);
    let instructions = devnet::create_piggy(mainnet, number, owner, rent).unwrap();
    send_as_root(test, &instructions);
    devnet::Piggy::new(number, devnet::mint(number).unwrap())
}

/// A test piggy as the integration suite's helpers take one.
fn held(piggy: &devnet::Piggy, owner: &Pubkey) -> piggies::Piggy {
    piggies::Piggy {
        number: piggy.number,
        mint: piggy.mint,
        token: piggy.token(owner),
        metadata: piggy.metadata,
        edition: piggy.edition,
    }
}

/// A nonce as the app and the tool draw one: at random. It picks the new
/// piggy's address and nothing else, so no test depends on which it is.
fn draw_nonce() -> u64 {
    let random = Keypair::new().pubkey().to_bytes();
    u64::from_le_bytes(random[..8].try_into().unwrap())
}

/// Devnet with migrations open, and a holder with test piggies #1 and #2.
struct Open {
    test: Test,
    holder: Keypair,
    burn: devnet::Piggy,
    upgrade: devnet::Piggy,
    nonce: u64,
}

fn open() -> Open {
    let mut test = deployed();
    let holder = test.wallet();
    let mainnet = mainnet();
    let burn = mint(&mut test, &mainnet, 1, holder.pubkey());
    let upgrade = mint(&mut test, &mainnet, 2, holder.pubkey());
    send_as_root(&mut test, &[devnet::open(true)]);
    Open {
        test,
        holder,
        burn,
        upgrade,
        nonce: draw_nonce(),
    }
}

impl Open {
    /// The holder's migration as the tool sends it: one instruction, which
    /// the holder signs alone and pays for.
    fn migrate(&mut self) -> Result<Sent, Box<FailedTransactionMetadata>> {
        let instruction =
            devnet::migrate(self.holder.pubkey(), &self.burn, &self.upgrade, self.nonce);
        let holder = self.holder.insecure_clone();
        self.test.try_send_paid_by(&holder, &[instruction], &[])
    }

    /// Sends a migration that the program has to refuse with `error`, and
    /// holds it to having changed nothing.
    fn refuse(&mut self, burn: &piggies::Piggy, upgrade: &piggies::Piggy, error: u32) {
        let holder = self.holder.insecure_clone();
        let instruction = harness::migrate(holder.pubkey(), burn, upgrade, self.nonce);
        let mut addresses = vec![COLLECTION, harness::asset(&upgrade.mint, self.nonce)];
        addresses.extend(burn.accounts());
        addresses.extend(upgrade.accounts());
        let before = self.test.snapshot(&addresses);
        let failed = self
            .test
            .try_send_paid_by(&holder, &[instruction], &[])
            .unwrap_err();
        assert_eq!(custom_error(&failed), error);
        assert_eq!(failed_program(&failed), PROGRAM);
        // A burn before the refusal would be undone with it, and leave no
        // other trace than the call.
        assert!(
            failed.meta.inner_instructions.iter().all(Vec::is_empty),
            "the program called another before it refused:\n{}",
            failed.meta.pretty_logs()
        );
        assert_eq!(self.test.snapshot(&addresses), before);
    }
}

/// The devnet build is a build of its own: its address, its collection and its
/// table are devnet's, and the tool that sets devnet up has the same ones.
#[test]
fn the_tool_and_the_build_agree() {
    assert_eq!(PROGRAM, migration::ID);
    assert_eq!(COLLECTION, cluster::COLLECTION);
    assert_eq!(devnet::delegate(), harness::delegate());

    // The table lists what the tool mints, and nothing else.
    let mints = devnet::mints().unwrap();
    assert_eq!(mints.len(), usize::from(PIGGIES));
    for (number, mint) in &mints {
        assert!(migration::table::row(*number).unwrap().is(mint));
    }
    let table = devnet::table(&mainnet(), &mints).unwrap();
    assert_eq!(table.to_bytes(), cluster::TABLE);

    // The instruction that the tool builds by hand is the program's own.
    let holder = Pubkey::new_unique();
    let [burn, upgrade] =
        [mints[0], mints[1]].map(|(number, mint)| devnet::Piggy::new(number, mint));
    let nonce = draw_nonce();
    assert_eq!(
        devnet::migrate(holder, &burn, &upgrade, nonce),
        harness::migrate(
            holder,
            &held(&burn, &holder),
            &held(&upgrade, &holder),
            nonce
        )
    );
    assert_eq!(
        devnet::asset(&upgrade, nonce),
        harness::asset(&upgrade.mint, nonce)
    );
}

/// The build that the tests load is devnet's: it has devnet's table, and not
/// mainnet's.
#[test]
fn the_devnet_build_has_devnets_table() {
    let build = read("target/deploy/migration.so");
    for (table, times) in [("devnet", 1), ("mainnet", 0)] {
        let table = read(&format!("programs/migration/table/{table}.bin"));
        let found = build
            .windows(table.len())
            .filter(|window| *window == table.as_slice())
            .count();
        assert_eq!(
            found, times,
            "run `anchor build --ignore-keys -- --features devnet`"
        );
    }
}

/// The IDL that a devnet client reads is the one the devnet build wrote, and
/// it is mainnet's but for the program's address and the collection's. After a
/// change of the interface: `cp target/idl/migration.json
/// idls/migration-devnet.json`.
#[test]
fn the_devnet_idl_of_record_is_the_built_one() {
    let record = json("idls/migration-devnet.json");
    assert_eq!(
        record,
        json("target/idl/migration.json"),
        "idls/migration-devnet.json isn't the devnet build's IDL: copy the built one over it"
    );
    assert_eq!(record["address"], PROGRAM.to_string());

    let mainnet = json("idls/migration.json");
    let collection = |idl: &Value| {
        let accounts = idl["instructions"][0]["accounts"].as_array().unwrap();
        let at = accounts
            .iter()
            .position(|account| account["name"] == "collection")
            .unwrap();
        (at, accounts[at]["address"].clone())
    };
    let (at, address) = collection(&record);
    assert_eq!(address, COLLECTION.to_string());
    let mut expected = mainnet.clone();
    expected["address"] = record["address"].clone();
    expected["instructions"][0]["accounts"][at]["address"] = address;
    assert_ne!(mainnet, record);
    assert_eq!(expected, record);
}

/// Design §8: "Each cluster has its own program address, so a devnet build
/// put at the mainnet address refuses every call."
#[test]
fn the_devnet_build_refuses_every_call_at_mainnets_address() {
    let mut open = open();
    let address = json("idls/migration.json")["address"].clone();
    let address: Pubkey = address.as_str().unwrap().parse().unwrap();
    assert_ne!(address, PROGRAM);
    open.test
        .svm
        .add_program(address, &read("target/deploy/migration.so"))
        .unwrap();

    let mut instruction =
        devnet::migrate(open.holder.pubkey(), &open.burn, &open.upgrade, open.nonce);
    instruction.program_id = address;
    let holder = open.holder.insecure_clone();
    let failed = open
        .test
        .try_send_paid_by(&holder, &[instruction], &[])
        .unwrap_err();
    assert_eq!(
        custom_error(&failed),
        anchor_code(ErrorCode::DeclaredProgramIdMismatch)
    );
    assert_eq!(failed_program(&failed), address);
    // The same call at the program's own address goes through.
    open.migrate().unwrap();
}

/// Every test piggy, minted by the root alone: an NFT like the Piggy SOL Gang
/// of its number, at the mint that the table lists, in the owner's wallet.
#[test]
fn the_root_alone_mints_every_test_piggy() {
    let mut test = deployed();
    let owner = Pubkey::new_unique();
    let mainnet = mainnet();
    let before = test.lamports(&ROOT);
    for number in 1..=PIGGIES {
        let piggy = mint(&mut test, &mainnet, number, owner);
        assert!(migration::table::row(number).unwrap().is(&piggy.mint));
        assert_eq!(piggies::supply(&test, &piggy.mint), 1);
        let token = token_account(&test, &piggy.token(&owner)).unwrap();
        assert_eq!((token.owner, token.amount), (owner, 1));

        let metadata = metadata(&test, &piggy.mint).unwrap();
        assert_eq!(metadata.name.trim_end_matches('\0'), format!("#{number}"));
        assert_eq!(metadata.token_standard, Some(TokenStandard::NonFungible));
        assert_eq!(metadata.update_authority, ROOT);
        assert!(metadata.collection.is_none());
        let creators = metadata.creators.unwrap();
        assert_eq!(creators.len(), 1);
        assert_eq!((creators[0].address, creators[0].verified), (ROOT, true));
        // Its master edition holds the mint: there is never a second one.
        assert!(test.account(&piggy.edition).is_some());
    }
    assert_eq!(before - test.lamports(&ROOT), MINTING_LAMPORTS);
}

/// A test piggy has the name, the symbol, the royalties and the metadata of
/// mainnet's piggy of its number.
#[test]
fn a_test_piggy_is_like_mainnets_of_its_number() {
    let mut test = deployed();
    let owner = Pubkey::new_unique();
    let original = mainnet_piggy(&mut test, &SOL_GANG_1, owner);
    let copy = mint(&mut test, &mainnet(), 1, owner);
    assert_ne!(copy.mint, original.mint);
    let [copy, original] = [copy.mint, original.mint].map(|mint| metadata(&test, &mint).unwrap());
    let shown = |text: &str| text.trim_end_matches('\0').to_owned();
    assert_eq!(shown(&copy.name), shown(&original.name));
    assert_eq!(shown(&copy.symbol), shown(&original.symbol));
    assert_eq!(shown(&copy.uri), shown(&original.uri));
    assert_eq!(
        copy.seller_fee_basis_points,
        original.seller_fee_basis_points
    );
}

/// Opening puts the program's delegate in the place of the app's old key, in
/// the one transaction: the key could create before, and can't after.
#[test]
fn opening_takes_the_apps_key_off_the_collection() {
    let mut test = deployed();
    assert_eq!(core::delegates(&test).unwrap(), [APP_KEY]);
    let asset = Pubkey::new_unique();
    let create = devnet::create_by_app_key(asset);
    try_send_as(&mut test, ROOT, 3, &[create]).unwrap();
    assert!(core::asset_at(&test, &asset).is_some());

    let before = core::collection(&test);
    send_as_root(&mut test, &[devnet::open(true)]);
    assert_eq!(core::delegates(&test).unwrap(), [devnet::delegate()]);
    // The root, the name and the rest of the collection are what they were.
    assert_eq!(core::collection(&test).base, before.base);

    let asset = Pubkey::new_unique();
    let create = devnet::create_by_app_key(asset);
    let failed = try_send_as(&mut test, ROOT, 3, &[create]).unwrap_err();
    assert_eq!(custom_error(&failed), NO_APPROVALS);
    assert_eq!(failed_program(&failed), mpl_core::ID);
    assert!(core::asset_at(&test, &asset).is_none());
}

/// A migration that the holder alone signs: two burns and one new piggy, in
/// the test collection and with the real art.
#[test]
fn a_holder_alone_migrates_two_test_piggies() {
    let mut open = open();
    let minted = core::collection(&open.test).base.num_minted;
    open.migrate().unwrap();

    let holder = open.holder.pubkey();
    for piggy in [&open.burn, &open.upgrade] {
        assert!(is_burned(&open.test, &held(piggy, &holder)));
    }
    let new = core::asset_at(&open.test, &devnet::asset(&open.upgrade, open.nonce)).unwrap();
    assert_eq!(new.base.owner, holder);
    assert_eq!(
        new.base.update_authority,
        UpdateAuthority::Collection(COLLECTION)
    );
    assert_eq!(new.base.name, "#2");
    assert_eq!(
        new.base.uri,
        "https://assets.piggygang.net/piggy-gang/json/399c170e2c8378b474f7.json"
    );
    assert_eq!(core::collection(&open.test).base.num_minted, minted + 1);
}

/// Before the root opens migrations, the program is no delegate: a migration
/// fails, and burns nothing. After the root has closed them it fails again,
/// and opening them once more is adding the plugin back.
#[test]
fn migrations_close_and_open_again() {
    let mut open = open();
    send_as_root(&mut open.test, &[devnet::close()]);
    assert!(core::delegates(&open.test).is_none());

    let failed = open.migrate().unwrap_err();
    assert_eq!(custom_error(&failed), NO_APPROVALS);
    assert_eq!(failed_program(&failed), mpl_core::ID);
    let holder = open.holder.pubkey();
    for piggy in [&open.burn, &open.upgrade] {
        assert!(!is_burned(&open.test, &held(piggy, &holder)));
    }

    send_as_root(&mut open.test, &[devnet::open(false)]);
    assert_eq!(core::delegates(&open.test).unwrap(), [devnet::delegate()]);
    open.migrate().unwrap();
}

/// Mainnet's own piggies are nobody's on devnet: the table there lists other
/// mints under their numbers.
#[test]
fn a_mainnet_piggy_is_refused() {
    let mut open = open();
    let holder = open.holder.pubkey();
    let real = mainnet_piggy(&mut open.test, &SOL_GANG_1, holder);
    let test_piggy = held(&open.upgrade, &holder);
    open.refuse(&real, &test_piggy, code(MigrationError::WrongMint));
    open.refuse(&test_piggy, &real, code(MigrationError::WrongMint));
}

/// A number that no test piggy has is a row of zeros. A real piggy isn't its
/// mint, and the address of zeros, which is, has no token account: one that
/// was never initialized names that mint too, and isn't one.
#[test]
fn a_number_without_a_test_piggy_is_refused() {
    let mut open = open();
    let holder = open.holder.pubkey();
    let upgrade = held(&open.upgrade, &holder);
    let mut nobody = held(&open.burn, &holder);
    nobody.number = PIGGIES + 1;
    open.refuse(&nobody, &upgrade, code(MigrationError::WrongMint));

    let blank = Pubkey::new_unique();
    let account = Account {
        lamports: LAMPORTS_PER_SOL,
        data: vec![0; spl_token::state::Account::LEN],
        owner: spl_token::ID,
        executable: false,
        rent_epoch: 0,
    };
    open.test.svm.set_account(blank, account).unwrap();
    nobody.mint = Pubkey::default();
    nobody.token = blank;
    let instruction = harness::migrate(holder, &nobody, &upgrade, open.nonce);
    let key = open.holder.insecure_clone();
    let failed = open
        .test
        .try_send_paid_by(&key, &[instruction], &[])
        .unwrap_err();
    assert_eq!(
        failed.err,
        TransactionError::InstructionError(0, InstructionError::UninitializedAccount)
    );
    assert_eq!(failed_program(&failed), PROGRAM);
    assert!(!is_burned(&open.test, &upgrade));
}

/// docs/devnet.md has the addresses and what the test piggies cost, and
/// docs/table.md the hashes of the build's table.
#[test]
fn the_devnet_page_has_the_addresses_and_the_figures() {
    let page = String::from_utf8(read("docs/devnet.md")).unwrap();
    for address in [PROGRAM, devnet::delegate(), COLLECTION, ROOT, APP_KEY] {
        assert!(page.contains(&format!("`{address}`")), "{address}");
    }
    assert!(page.contains(&format!("test piggies #1 to #{PIGGIES},")));
    let hundredths = (MINTING_LAMPORTS * 100).div_ceil(LAMPORTS_PER_SOL);
    let cost = format!("0.{hundredths:02} for the test piggies");
    assert!(page.contains(&cost), "docs/devnet.md has no `{cost}`");

    let table = String::from_utf8(read("docs/table.md")).unwrap();
    assert!(table.contains(&format!("`{}`", sha256(&cluster::TABLE))));
}
