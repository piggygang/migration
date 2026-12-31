use {
    crate::{piggies::Piggy, squads::Vault},
    anchor_lang::{
        prelude::Pubkey,
        solana_program::instruction::{error::InstructionError, Instruction},
        system_program, InstructionData, ToAccountMetas,
    },
    anchor_spl::{metadata::mpl_token_metadata, token::spl_token},
    base64::{engine::general_purpose::STANDARD as BASE64, Engine},
    litesvm::{
        types::{FailedTransactionMetadata, TransactionMetadata},
        LiteSVM,
    },
    migration::constants::{ASSET_SEED, DELEGATE_SEED},
    solana_account::Account,
    solana_keypair::Keypair,
    solana_message::{Message, VersionedMessage},
    solana_signer::Signer,
    solana_transaction::{versioned::VersionedTransaction, TransactionError},
    std::{
        collections::BTreeMap,
        sync::{Arc, LazyLock, Mutex},
    },
};

/// Written by `anchor build`; the tests never build the program themselves.
const MIGRATION_SO: &str = concat!(env!("CARGO_TARGET_TMPDIR"), "/../deploy/migration.so");
/// The accounts that `scripts/dump-fixtures.sh` wrote, and the programs of
/// other projects that `scripts/fetch-programs.sh` fetched.
pub const FIXTURES: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/tests/fixtures");
/// The fixture of the collection that the build creates in: Piggy Gang's as
/// mainnet has it, or the test collection as devnet had it before the program
/// was its delegate.
const COLLECTION_FIXTURE: &str = if cfg!(feature = "devnet") {
    "devnet/collection"
} else {
    "piggy_gang_collection"
};
/// The repository's root.
pub const ROOT: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/../..");

/// What mainnet charged for an account's rent on 2026-12-29, a byte: an
/// account of no bytes held 329,600 lamports, for its 128 bytes of overhead.
/// LiteSVM's own rate is an older one.
pub const MAINNET_LAMPORTS_PER_BYTE: u64 = 2_575;

pub const LAMPORTS_PER_SOL: u64 = 1_000_000_000;

/// The most bytes a cluster takes as one transaction: what fits a packet.
/// `Test::try_send` holds every transaction of the tests to it.
pub const MAX_TRANSACTION_BYTES: usize = 1232;

/// The compute budget program, whose two instructions a wallet's transaction
/// starts with.
pub const COMPUTE_BUDGET: Pubkey =
    Pubkey::from_str_const("ComputeBudget111111111111111111111111111111");

/// The Instructions sysvar, which Token Metadata's burn takes.
pub const SYSVAR_INSTRUCTIONS: Pubkey =
    Pubkey::from_str_const("Sysvar1nstructions1111111111111111111111111");

/// What makes the build that the tests load.
const BUILD_COMMAND: &str = if cfg!(feature = "devnet") {
    "anchor build --ignore-keys -- --features devnet"
} else {
    "anchor build --ignore-keys"
};

/// The program that `anchor build` wrote. `target/deploy` has one build at a
/// time, mainnet's or devnet's, and one refuses every call of the other's
/// tests: a build without this cluster's table fails a test with what to run.
fn build() -> &'static [u8] {
    static BUILD: LazyLock<Result<Vec<u8>, String>> = LazyLock::new(|| {
        let build = std::fs::read(MIGRATION_SO).map_err(|err| {
            format!("loading {MIGRATION_SO} ({err}); run `{BUILD_COMMAND}` first")
        })?;
        // Two rows of the table are enough to tell one from the other.
        let rows = &migration::cluster::TABLE[..2 * migration::table::ROW_LEN];
        if !build.windows(rows.len()).any(|window| window == rows) {
            return Err(format!(
                "{MIGRATION_SO} is another cluster's build; run `{BUILD_COMMAND}`"
            ));
        }
        Ok(build)
    });
    BUILD.as_deref().unwrap_or_else(|err| panic!("{err}"))
}

/// Loads `file`, a program of another project among the fixtures, at `id`.
/// The repository doesn't commit those: `scripts/fetch-programs.sh` dumps
/// each from mainnet, and `programs.json` pins its address and the SHA-256 of
/// the build that the tests were written against. A program that isn't
/// there, or is another build, fails the test with what to run. A run checks
/// each program once: hashing it again for every test, unoptimized, would
/// cost the suite seconds.
pub fn load_program(svm: &mut LiteSVM, id: Pubkey, file: &'static str) {
    load_program_at(svm, id, file, id);
}

/// Loads `file`, the build that `programs.json` pins at `id`, at `address`:
/// at `id` itself, or at another address for a test of a copy that isn't the
/// real program.
pub fn load_program_at(svm: &mut LiteSVM, id: Pubkey, file: &'static str, address: Pubkey) {
    type Checked = BTreeMap<(Pubkey, &'static str), Arc<[u8]>>;
    static CHECKED: Mutex<Checked> = Mutex::new(BTreeMap::new());
    // No test panics holding the lock: one that did would fail all the others.
    let checked = CHECKED.lock().unwrap().get(&(id, file)).cloned();
    let program = checked.unwrap_or_else(|| {
        let program: Arc<[u8]> = pinned_program(id, file).into();
        CHECKED
            .lock()
            .unwrap()
            .insert((id, file), Arc::clone(&program));
        program
    });
    svm.add_program(address, &program)
        .unwrap_or_else(|err| panic!("loading {file}: {err}"));
}

/// The bytes of `file`, once they are the build that `programs.json` pins at
/// `id`.
fn pinned_program(id: Pubkey, file: &str) -> Vec<u8> {
    let pins = std::fs::read_to_string(format!("{FIXTURES}/programs.json")).unwrap();
    let pins: serde_json::Value = serde_json::from_str(&pins).unwrap();
    let pin = &pins[file];
    assert!(pin.is_object(), "programs.json pins no {file}");
    assert_eq!(
        pin["program"].as_str(),
        Some(id.to_string().as_str()),
        "programs.json pins {file} at another address"
    );

    let path = format!("{FIXTURES}/{file}");
    let program = std::fs::read(&path)
        .unwrap_or_else(|err| panic!("reading {path} ({err}); run scripts/fetch-programs.sh"));
    assert_eq!(
        Some(sha256(&program).as_str()),
        pin["sha256"].as_str(),
        "{path} isn't the build that programs.json pins; run scripts/fetch-programs.sh"
    );
    program
}

/// The SHA-256 of `bytes`, in hex.
pub fn sha256(bytes: &[u8]) -> String {
    solana_sha256_hasher::hash(bytes)
        .to_bytes()
        .iter()
        .map(|byte| format!("{byte:02x}"))
        .collect()
}

/// A mainnet account among the fixtures, `{name}.json`, as
/// `scripts/dump-fixtures.sh` wrote it with `solana account --output json`:
/// its address there, and the account.
pub fn fixture_account(name: &str) -> (Pubkey, Account) {
    try_fixture_account(name).unwrap_or_else(|| panic!("no fixture {name}.json"))
}

/// `fixture_account`, or `None` for an account that mainnet doesn't have and
/// the dump therefore left out.
pub fn try_fixture_account(name: &str) -> Option<(Pubkey, Account)> {
    let json = std::fs::read_to_string(format!("{FIXTURES}/{name}.json")).ok()?;
    let json: serde_json::Value = serde_json::from_str(&json).unwrap();
    let account = &json["account"];
    let data = BASE64.decode(account["data"][0].as_str().unwrap()).unwrap();
    Some((
        json["pubkey"].as_str().unwrap().parse().unwrap(),
        Account {
            lamports: account["lamports"].as_u64().unwrap(),
            data,
            owner: account["owner"].as_str().unwrap().parse().unwrap(),
            executable: account["executable"].as_bool().unwrap(),
            rent_epoch: account["rentEpoch"].as_u64().unwrap(),
        },
    ))
}

/// The address that only the program signs for: the one the collection's
/// root names as its update delegate while migrations are open.
pub fn delegate() -> Pubkey {
    Pubkey::find_program_address(&[DELEGATE_SEED], &migration::ID).0
}

/// The address of the new piggy that a migration of `upgrade_mint` with `nonce`
/// creates.
pub fn asset(upgrade_mint: &Pubkey, nonce: u64) -> Pubkey {
    asset_with_bump(upgrade_mint, nonce).0
}

/// `asset`, with the bump the program finds it at.
pub fn asset_with_bump(upgrade_mint: &Pubkey, nonce: u64) -> (Pubkey, u8) {
    Pubkey::find_program_address(
        &[ASSET_SEED, upgrade_mint.as_ref(), &nonce.to_le_bytes()],
        &migration::ID,
    )
}

/// The accounts of a migration by `holder` that burns `burn` and upgrades
/// `upgrade`, neither verified into a collection, to the new piggy at
/// `nonce`'s address.
pub fn migrate_accounts(
    holder: Pubkey,
    burn: &Piggy,
    upgrade: &Piggy,
    nonce: u64,
) -> migration::accounts::Migrate {
    migration::accounts::Migrate {
        holder,
        burn_mint: burn.mint,
        burn_token: burn.token,
        burn_metadata: burn.metadata,
        burn_edition: burn.edition,
        burn_collection_metadata: None,
        upgrade_mint: upgrade.mint,
        upgrade_token: upgrade.token,
        upgrade_metadata: upgrade.metadata,
        upgrade_edition: upgrade.edition,
        upgrade_collection_metadata: None,
        collection: migration::cluster::COLLECTION,
        delegate: delegate(),
        asset: asset(&upgrade.mint, nonce),
        mpl_core_program: mpl_core::ID,
        token_metadata_program: mpl_token_metadata::ID,
        token_program: spl_token::ID,
        system_program: system_program::ID,
        sysvar_instructions: SYSVAR_INSTRUCTIONS,
    }
}

/// The `migrate` instruction with `accounts`.
pub fn migrate_with(
    accounts: &migration::accounts::Migrate,
    burn_number: u16,
    upgrade_number: u16,
    nonce: u64,
) -> Instruction {
    Instruction {
        program_id: migration::ID,
        accounts: accounts.to_account_metas(None),
        data: migration::instruction::Migrate {
            burn_number,
            upgrade_number,
            nonce,
        }
        .data(),
    }
}

/// The `migrate` instruction as the app builds it for `holder`: each piggy
/// under its own number.
pub fn migrate(holder: Pubkey, burn: &Piggy, upgrade: &Piggy, nonce: u64) -> Instruction {
    migrate_with(
        &migrate_accounts(holder, burn, upgrade, nonce),
        burn.number,
        upgrade.number,
        nonce,
    )
}

/// The two compute budget instructions that a wallet's transaction starts
/// with: its compute limit, and the price of a unit, which is its priority
/// fee.
pub fn compute_budget(units: u32, micro_lamports: u64) -> [Instruction; 2] {
    let limit = [&[2_u8][..], &units.to_le_bytes()].concat();
    let price = [&[3_u8][..], &micro_lamports.to_le_bytes()].concat();
    [
        Instruction::new_with_bytes(COMPUTE_BUDGET, &limit, Vec::new()),
        Instruction::new_with_bytes(COMPUTE_BUDGET, &price, Vec::new()),
    ]
}

/// A fresh LiteSVM with the program at its declared address, Token Metadata
/// and mpl-core as mainnet runs them, mainnet's rent, the build's collection as
/// its cluster has it, and a funded payer.
pub struct Test {
    pub svm: LiteSVM,
    /// Pays every transaction's fee, and signs each one.
    pub payer: Keypair,
}

impl Test {
    /// The cluster as it is before migrations open: mainnet's collection names
    /// no delegate, and devnet's the app's old key.
    pub fn new() -> Self {
        let mut svm = LiteSVM::new();
        svm.add_program(migration::ID, build()).unwrap();
        load_program(&mut svm, mpl_token_metadata::ID, "mpl_token_metadata.so");
        load_program(&mut svm, mpl_core::ID, "mpl_core.so");
        svm.set_sysvar(&solana_rent::Rent::with_lamports_per_byte(
            MAINNET_LAMPORTS_PER_BYTE,
        ));
        assert_eq!(svm.minimum_balance_for_rent_exemption(0), 329_600);

        let (collection, account) = fixture_account(COLLECTION_FIXTURE);
        assert_eq!(collection, migration::cluster::COLLECTION);
        assert_eq!(account.owner, mpl_core::ID);
        svm.set_account(collection, account).unwrap();

        let payer = Keypair::new();
        svm.airdrop(&payer.pubkey(), 10 * LAMPORTS_PER_SOL).unwrap();
        Self { svm, payer }
    }

    /// Mainnet once migrations are open: the collection's root, the Squads
    /// vault, has named the program's delegate, with the transaction that
    /// opens migrations on mainnet (`Vault::open_migrations`).
    pub fn open() -> Self {
        let mut test = Self::new();
        Vault::new(&mut test).open_migrations(&mut test);
        test
    }

    /// Sends `instructions` paid for by the payer and also signed by
    /// `signers`. Panics with the program logs if the transaction fails.
    pub fn send(&mut self, instructions: &[Instruction], signers: &[&Keypair]) -> Sent {
        self.try_send(instructions, signers)
            .unwrap_or_else(|failed| panic!("{}\n{}", failed.err, failed.meta.pretty_logs()))
    }

    /// `send`, for a transaction that may fail: the error comes back with the
    /// logs. It is boxed, because LiteSVM's is a few hundred bytes.
    pub fn try_send(
        &mut self,
        instructions: &[Instruction],
        signers: &[&Keypair],
    ) -> Result<Sent, Box<FailedTransactionMetadata>> {
        let payer = self.payer.insecure_clone();
        self.try_send_paid_by(&payer, instructions, signers)
    }

    /// `try_send` with `payer` as the fee payer, which signs with `signers`:
    /// a holder that pays its own fee is the transaction's only signer.
    pub fn try_send_paid_by(
        &mut self,
        payer: &Keypair,
        instructions: &[Instruction],
        signers: &[&Keypair],
    ) -> Result<Sent, Box<FailedTransactionMetadata>> {
        // A fresh blockhash, so that a test can send the same transaction
        // twice: the second would otherwise be the first one again.
        self.svm.expire_blockhash();
        let message = Message::new_with_blockhash(
            instructions,
            Some(&payer.pubkey()),
            &self.svm.latest_blockhash(),
        );
        // The payer signs once, also where a caller names it among `signers`.
        let signers: Vec<&Keypair> = std::iter::once(payer)
            .chain(
                signers
                    .iter()
                    .copied()
                    .filter(|signer| signer.pubkey() != payer.pubkey()),
            )
            .collect();
        // LiteSVM takes a transaction of any size, and a cluster doesn't.
        let bytes = wire_size(&message);
        assert!(
            bytes <= MAX_TRANSACTION_BYTES,
            "a transaction of {bytes} bytes: a cluster takes {MAX_TRANSACTION_BYTES}"
        );
        let transaction =
            VersionedTransaction::try_new(VersionedMessage::Legacy(message), &signers).unwrap();
        match self.svm.send_transaction(transaction) {
            Ok(meta) => Ok(Sent { meta, bytes }),
            Err(failed) => Err(Box::new(failed)),
        }
    }

    /// `try_send` for a transaction that has to fail, with the failure.
    pub fn fail(
        &mut self,
        instructions: &[Instruction],
        signers: &[&Keypair],
    ) -> Box<FailedTransactionMetadata> {
        match self.try_send(instructions, signers) {
            Ok(sent) => panic!("the transaction went through:\n{}", sent.meta.pretty_logs()),
            Err(failed) => failed,
        }
    }

    pub fn lamports(&self, address: &Pubkey) -> u64 {
        self.svm
            .get_account(address)
            .map_or(0, |account| account.lamports)
    }

    /// The account at `address`, or `None` where the VM has none: an address
    /// without lamports has no account.
    pub fn account(&self, address: &Pubkey) -> Option<Account> {
        self.svm
            .get_account(address)
            .filter(|account| account.lamports > 0)
    }

    /// A funded wallet that holds nothing else and no authority of any kind.
    pub fn wallet(&mut self) -> Keypair {
        let key = Keypair::new();
        self.svm.airdrop(&key.pubkey(), LAMPORTS_PER_SOL).unwrap();
        key
    }

    /// Every account the VM holds for `addresses`, by address: what a test
    /// compares before and after a transaction that has to change nothing.
    pub fn snapshot(&self, addresses: &[Pubkey]) -> BTreeMap<Pubkey, Option<Account>> {
        addresses
            .iter()
            .map(|address| (*address, self.account(address)))
            .collect()
    }
}

/// The bytes of the transaction that carries `message`, as it goes over the
/// wire: a signature for each signer, then the message. Lengths are one byte
/// up to 127, and two from there on.
pub fn wire_size(message: &Message) -> usize {
    let length = |count: usize| if count < 0x80 { 1 } else { 2 };
    let signatures = usize::from(message.header.num_required_signatures);
    let keys = message.account_keys.len();
    let instructions: usize = message
        .instructions
        .iter()
        .map(|instruction| {
            let (accounts, data) = (instruction.accounts.len(), instruction.data.len());
            // The program's index, then the accounts and the data.
            1 + length(accounts) + accounts + length(data) + data
        })
        .sum();
    // The signatures, the header, the keys, the blockhash, the instructions.
    (length(signatures) + 64 * signatures)
        + 3
        + (length(keys) + 32 * keys)
        + 32
        + (length(message.instructions.len()) + instructions)
}

/// `1232` as the documents write it: `1,232`.
pub fn grouped(number: u64) -> String {
    let digits = number.to_string();
    let mut grouped = String::new();
    for (index, digit) in digits.chars().enumerate() {
        if index > 0 && (digits.len() - index).is_multiple_of(3) {
            grouped.push(',');
        }
        grouped.push(digit);
    }
    grouped
}

/// A transaction that went through.
#[derive(Debug)]
pub struct Sent {
    pub meta: TransactionMetadata,
    /// The transaction's size on the wire.
    pub bytes: usize,
}

impl Sent {
    pub fn units(&self) -> u64 {
        self.meta.compute_units_consumed
    }
}

/// The custom error of a failed transaction's instruction.
pub fn custom_error(failed: &FailedTransactionMetadata) -> u32 {
    match &failed.err {
        TransactionError::InstructionError(_, InstructionError::Custom(code)) => *code,
        other => panic!(
            "no program error, but {other:?}\n{}",
            failed.meta.pretty_logs()
        ),
    }
}

/// The account that a failed transaction's error names, by its name in the
/// instruction's accounts. `None` when the error names no account, or comes
/// from another program. An error's number alone doesn't say which account
/// it is about.
pub fn failed_account(failed: &FailedTransactionMetadata) -> Option<String> {
    failed.meta.logs.iter().find_map(|line| {
        let (_, rest) = line.split_once("AnchorError caused by account: ")?;
        Some(rest.split_once(". Error Code:")?.0.to_owned())
    })
}

/// The program a failed transaction failed in. An error passes up through
/// every program that called the one it started in, and each logs it on the
/// way: the first to log is where it started. Programs number their errors
/// from the same ranges, so the number alone doesn't say whose it is.
pub fn failed_program(failed: &FailedTransactionMetadata) -> Pubkey {
    failed
        .meta
        .logs
        .iter()
        .find_map(|line| {
            let (program, _) = line.strip_prefix("Program ")?.split_once(" failed: ")?;
            program.parse().ok()
        })
        .unwrap_or_else(|| {
            panic!(
                "no program logged a failure:\n{}",
                failed.meta.pretty_logs()
            )
        })
}

/// The number of `error`, as a failed transaction has it.
pub fn code(error: migration::error::MigrationError) -> u32 {
    u32::from(error)
}

/// The number of one of Anchor's own errors.
pub fn anchor_code(error: anchor_lang::error::ErrorCode) -> u32 {
    u32::from(error)
}
