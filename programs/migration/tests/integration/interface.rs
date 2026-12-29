//! The program's whole interface: one instruction, at one address, which
//! calls two instructions of other programs. The IDL of record, the build
//! and the sources are held to it.

use {
    crate::{
        harness::{anchor_code, custom_error, failed_program, sha256, ROOT},
        migrate::pair,
    },
    anchor_lang::{error::ErrorCode, prelude::Pubkey, solana_program::instruction::Instruction},
    serde_json::Value,
    solana_keypair::Keypair,
    solana_signer::Signer,
};

/// The IDL of record: a committed copy of what `anchor build` writes.
const IDL_OF_RECORD: &str = "idls/migration.json";
/// What the last `anchor build` wrote.
const BUILT_IDL: &str = "target/idl/migration.json";

fn read(path: &str) -> String {
    std::fs::read_to_string(format!("{ROOT}/{path}"))
        .unwrap_or_else(|err| panic!("reading {path}: {err}"))
}

fn idl() -> Value {
    serde_json::from_str(&read(IDL_OF_RECORD)).unwrap()
}

/// The first eight bytes of the SHA-256 of `global:<name>`: how Anchor
/// tells an instruction.
fn discriminator(name: &str) -> Vec<u8> {
    let hex = sha256(format!("global:{name}").as_bytes());
    (0..8)
        .map(|byte| u8::from_str_radix(&hex[2 * byte..2 * byte + 2], 16).unwrap())
        .collect()
}

/// The IDL that the app and the indexer read is the one this build wrote.
/// After a change of the interface: `cp target/idl/migration.json idls/`.
#[test]
fn the_idl_of_record_is_the_built_one() {
    let (record, built): (Value, Value) = (
        idl(),
        serde_json::from_str(&read(BUILT_IDL))
            .unwrap_or_else(|err| panic!("{BUILT_IDL} ({err}); run `anchor build --ignore-keys`")),
    );
    assert_eq!(
        record, built,
        "{IDL_OF_RECORD} isn't {BUILT_IDL}: copy the built one over it"
    );
    assert_eq!(record["address"], migration::ID.to_string());
}

/// Design §1: "One instruction, `migrate`. The program has no other
/// instruction, no settings account and no admin."
#[test]
fn the_program_has_one_instruction_and_keeps_no_account() {
    let idl = idl();
    let instructions = idl["instructions"].as_array().unwrap();
    let names: Vec<&str> = instructions
        .iter()
        .map(|instruction| instruction["name"].as_str().unwrap())
        .collect();
    assert_eq!(names, ["migrate"]);
    assert_eq!(
        instructions[0]["discriminator"],
        serde_json::json!(discriminator("migrate"))
    );

    // The two numbers and the nonce, in that order.
    let arguments: Vec<(&str, &str)> = instructions[0]["args"]
        .as_array()
        .unwrap()
        .iter()
        .map(|argument| {
            (
                argument["name"].as_str().unwrap(),
                argument["type"].as_str().unwrap(),
            )
        })
        .collect();
    assert_eq!(
        arguments,
        [
            ("burn_number", "u16"),
            ("upgrade_number", "u16"),
            ("nonce", "u64")
        ]
    );

    // The accounts, in the order a client passes them: one signer.
    let accounts = instructions[0]["accounts"].as_array().unwrap();
    let names: Vec<&str> = accounts
        .iter()
        .map(|account| account["name"].as_str().unwrap())
        .collect();
    assert_eq!(
        names,
        [
            "holder",
            "burn_mint",
            "burn_token",
            "burn_metadata",
            "burn_edition",
            "burn_collection_metadata",
            "upgrade_mint",
            "upgrade_token",
            "upgrade_metadata",
            "upgrade_edition",
            "upgrade_collection_metadata",
            "collection",
            "delegate",
            "asset",
            "mpl_core_program",
            "token_metadata_program",
            "token_program",
            "system_program",
            "sysvar_instructions",
        ]
    );
    let signers: Vec<&str> = accounts
        .iter()
        .filter(|account| account["signer"] == true)
        .map(|account| account["name"].as_str().unwrap())
        .collect();
    assert_eq!(signers, ["holder"]);
    // The IDL derives the two addresses that the program signs for, and
    // fixes the collection, the programs and the sysvar.
    for derived in ["delegate", "asset"] {
        let account = accounts.iter().find(|account| account["name"] == derived);
        assert!(account.unwrap()["pda"].is_object(), "{derived}");
    }
    for fixed in [
        "collection",
        "mpl_core_program",
        "token_metadata_program",
        "token_program",
        "system_program",
        "sysvar_instructions",
    ] {
        let account = accounts.iter().find(|account| account["name"] == fixed);
        assert!(account.unwrap()["address"].is_string(), "{fixed}");
    }

    // No account of its own, no event, and no type: the program keeps
    // nothing, so it has no settings and no admin.
    for absent in ["accounts", "events", "types"] {
        let listed = idl.get(absent).and_then(Value::as_array);
        assert!(listed.is_none_or(Vec::is_empty), "the IDL has {absent}");
    }
}

/// Whatever else a caller sends, the program doesn't know it: there is no
/// instruction but `migrate`, by any name.
#[test]
fn any_other_instruction_is_unknown() {
    let mut pair = pair();
    let accounts = pair.migrate(1).accounts;
    for name in [
        "update_collection",
        "update",
        "create",
        "burn",
        "pause",
        "set_authority",
        "initialize",
        "close",
        "Migrate",
    ] {
        let instruction = Instruction {
            program_id: migration::ID,
            accounts: accounts.clone(),
            data: [discriminator(name), vec![0; 12]].concat(),
        };
        let failed = pair.refuse(instruction, 1);
        assert_eq!(
            custom_error(&failed),
            anchor_code(ErrorCode::InstructionFallbackNotFound),
            "{name}"
        );
    }
    // No data, and less than a discriminator.
    for data in [vec![], vec![0; 7]] {
        let instruction = Instruction {
            program_id: migration::ID,
            accounts: accounts.clone(),
            data,
        };
        let failed = pair.refuse(instruction, 1);
        assert_eq!(
            custom_error(&failed),
            anchor_code(ErrorCode::InstructionFallbackNotFound)
        );
    }
    // `migrate` without all of its arguments.
    let mut instruction = pair.migrate(1);
    instruction.data.truncate(8 + 2 + 2 + 7);
    let failed = pair.refuse(instruction, 1);
    assert_eq!(
        custom_error(&failed),
        anchor_code(ErrorCode::InstructionDidNotDeserialize)
    );
}

/// Design §8: "Each cluster has its own program address, so a devnet build
/// put at the mainnet address refuses every call." A build runs at the one
/// address it was built for.
#[test]
fn a_build_at_another_address_refuses_every_call() {
    let mut pair = pair();
    let elsewhere = Keypair::new().pubkey();
    let build = format!("{ROOT}/target/deploy/migration.so");
    pair.test
        .svm
        .add_program_from_file(elsewhere, build)
        .unwrap();

    let mut instruction = pair.migrate(1);
    instruction.program_id = elsewhere;
    let failed = pair.refuse(instruction, 1);
    assert_eq!(
        custom_error(&failed),
        anchor_code(ErrorCode::DeclaredProgramIdMismatch)
    );
    assert_eq!(failed_program(&failed), elsewhere);
}

/// The program's address is the placeholder that no key signs for, until the
/// mainnet program's own key exists (README, "Program ID"): nothing can be
/// deployed to it by mistake.
#[test]
fn the_declared_address_has_no_key() {
    assert!(!migration::ID.is_on_curve());
    let (placeholder, _) = Pubkey::find_program_address(
        &[b"migration", b"mainnet"],
        &anchor_lang::system_program::ID,
    );
    assert_eq!(migration::ID, placeholder);
}

/// Every Rust source of the program, by its path under `src`.
fn sources() -> Vec<(String, String)> {
    fn walk(dir: &std::path::Path, found: &mut Vec<(String, String)>) {
        for entry in std::fs::read_dir(dir).unwrap() {
            let path = entry.unwrap().path();
            if path.is_dir() {
                walk(&path, found);
            } else if path.extension().is_some_and(|extension| extension == "rs") {
                let text = std::fs::read_to_string(&path).unwrap();
                found.push((path.display().to_string(), text));
            }
        }
    }
    let mut found = Vec::new();
    walk(
        std::path::Path::new(concat!(env!("CARGO_MANIFEST_DIR"), "/src")),
        &mut found,
    );
    assert!(found.len() >= 6);
    found
}

/// Design §3: "What it never does: call any other mpl-core instruction,
/// accept a collection, name or metadata address from the caller, or pass a
/// caller's instruction through."
#[test]
fn the_program_calls_two_instructions_and_passes_nothing_on() {
    let sources = sources();
    let count = |needle: &str| -> usize {
        sources
            .iter()
            .map(|(_, text)| text.matches(needle).count())
            .sum()
    };
    // The two calls, each once: Token Metadata's burn, which runs for each
    // piggy, and mpl-core's create.
    assert_eq!(count("BurnV1Cpi::new("), 1);
    assert_eq!(count("CreateV2Cpi::new("), 1);
    assert_eq!(count("Cpi::new("), 2);
    // Each is invoked once, and only the create with the program's
    // signature.
    assert_eq!(count(".invoke()"), 1);
    assert_eq!(count(".invoke_signed("), 1);
    assert_eq!(count("invoke"), 2);
    // No other way to call a program, no builder that could add an account,
    // and none of the caller's accounts beyond the instruction's own.
    for absent in [
        "CpiBuilder",
        "CpiContext",
        "remaining_accounts",
        "solana_program::program::",
        "Instruction {",
        "invoke_unchecked",
    ] {
        assert_eq!(count(absent), 0, "the program has `{absent}`");
    }
    // The program signs with two seeds, its own.
    assert_eq!(count("DELEGATE_SEED"), 4);
    assert_eq!(count("ASSET_SEED"), 4);
}

/// The program's tests run against a build of the sources they are next to:
/// the table in the build is the table in the repository.
#[test]
fn the_build_has_the_table() {
    let build = std::fs::read(format!("{ROOT}/target/deploy/migration.so")).unwrap();
    let table = std::fs::read(format!("{}/table/mainnet.bin", env!("CARGO_MANIFEST_DIR"))).unwrap();
    assert_eq!(table.len(), 420_000);
    let found = build
        .windows(table.len())
        .filter(|window| *window == table.as_slice())
        .count();
    assert_eq!(found, 1, "run `anchor build --ignore-keys`");
}
