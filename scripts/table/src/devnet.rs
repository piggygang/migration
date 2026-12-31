//! The program's devnet side: its addresses there, the test piggies that its
//! devnet table lists, and every instruction that sets the program up or tries
//! it. Nothing here reads a network or a key, so the program's devnet tests
//! send the same instructions as the `devnet` tool (docs/devnet.md).

use {
    crate::{
        table::{Row, Table, ROWS},
        Result,
    },
    mpl_core::{
        instructions::{
            AddCollectionPluginV1Builder, CreateV2Builder, RemoveCollectionPluginV1Builder,
            UpdateCollectionPluginV1Builder,
        },
        types::{Plugin, PluginType, UpdateDelegate},
    },
    mpl_token_metadata::{
        accounts::{MasterEdition, Metadata},
        instructions::{CreateV1Builder, MintV1Builder},
        types::{Creator, PrintSupply, TokenStandard},
    },
    solana_instruction::{AccountMeta, Instruction},
    solana_pubkey::Pubkey,
    spl_associated_token_account_interface::address::get_associated_token_address,
    std::str::FromStr,
};

/// The program's address on devnet: `declare_id!` of the devnet build.
pub const PROGRAM: Pubkey = Pubkey::from_str_const("HNfFXyCjMubT2Jr4kuQJDFnWd5G1kgLVEXWk6yHnkjK7");
/// The Core collection that stands in for Piggy Gang.
pub const COLLECTION: Pubkey =
    Pubkey::from_str_const("H4N4W6nXBSqHES2Airwe3XNauWji9U6Rr3BZ6MswF5UB");
/// The collection's root authority. It makes the test piggies too, and holds
/// the program's upgrade authority, as the vault does on mainnet.
pub const ROOT: Pubkey = Pubkey::from_str_const("GQnjReheMYWLqWqDU9jCiubUK6Ys42WntMNqDeDsGTHQ");
/// The key of the app's that was the collection's update delegate before the
/// program was.
pub const APP_KEY: Pubkey = Pubkey::from_str_const("9HxijCegAXUu9b23vpP8qKDvcfrFx9BXF8Wx8cXGiofL");

/// The test piggies are numbers 1 to this. Two of them, #37 and #38, have no
/// new art, as on mainnet.
pub const PIGGIES: u16 = 40;
/// Which set of test piggies the table lists. A migration burns two, and a
/// burned piggy's mint can't be used again: the next number here gives every
/// test piggy a new mint (docs/devnet.md, "New test piggies").
pub const BATCH: u8 = 1;

/// The Instructions sysvar, which Token Metadata's instructions take.
const SYSVAR_INSTRUCTIONS: Pubkey =
    Pubkey::from_str_const("Sysvar1nstructions1111111111111111111111111");
/// The bytes of a mint account of the Token program.
pub const MINT_LEN: u64 = 82;
/// Where a Piggy SOL Gang's metadata is on mainnet, by its mint there: a test
/// piggy has the metadata of the piggy whose number it has.
const PIGGY_METADATA: &str = "https://pub-b1a45763f0a64d8fa271f66f5514a561.r2.dev/old/metadata/";

/// The address that only the program signs for, which the collection names as
/// its one update delegate while migrations are open.
pub fn delegate() -> Pubkey {
    Pubkey::find_program_address(&[b"delegate"], &PROGRAM).0
}

/// A test piggy's addresses.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Piggy {
    pub number: u16,
    pub mint: Pubkey,
    pub metadata: Pubkey,
    pub edition: Pubkey,
}

impl Piggy {
    pub fn new(number: u16, mint: Pubkey) -> Self {
        Self {
            number,
            mint,
            metadata: Metadata::find_pda(&mint).0,
            edition: MasterEdition::find_pda(&mint).0,
        }
    }

    /// The token account that holds the piggy while `owner` does.
    pub fn token(&self, owner: &Pubkey) -> Pubkey {
        get_associated_token_address(owner, &self.mint)
    }
}

/// What the mint of test piggy `number` is derived with.
fn mint_seed(number: u16) -> String {
    format!("piggy/{BATCH}/{number}")
}

/// The mint of the test piggy `number`: an address that the root's key alone
/// can make an account at. So the table can list the piggies before they are
/// minted, and no key but the root's is kept for them.
pub fn mint(number: u16) -> Result<Pubkey> {
    Pubkey::create_with_seed(&ROOT, &mint_seed(number), &spl_token_interface::ID)
        .map_err(|err| format!("the mint of #{number}: {err}").into())
}

/// The numbers and the mints of the test piggies.
pub fn mints() -> Result<Vec<(u16, Pubkey)>> {
    (1..=PIGGIES)
        .map(|number| Ok((number, mint(number)?)))
        .collect()
}

/// Devnet's table of `mints`: each number with its test piggy's mint, and with
/// the art that `mainnet`, the whole table, gives the number.
pub fn table(mainnet: &Table, mints: &[(u16, Pubkey)]) -> Result<Table> {
    let rows = mints
        .iter()
        .map(|(number, mint)| {
            let original = original(mainnet, *number)?;
            if mainnet.rows().iter().any(|row| row.mint == *mint) {
                return Err(format!("{mint} is a mint of mainnet's table").into());
            }
            Ok(Row {
                number: *number,
                mint: *mint,
                art: original.art,
            })
        })
        .collect::<Result<Vec<_>>>()?;
    Table::new(rows)
}

/// The numbers and the mints in `text`: a line `number,mint` for each piggy.
/// It is how another set of test piggies gets into the table.
pub fn parse_mints(text: &str) -> Result<Vec<(u16, Pubkey)>> {
    text.lines()
        .zip(1..)
        .map(|(line, at)| {
            let parsed = line.split_once(',').and_then(|(number, mint)| {
                Some((number.parse().ok()?, Pubkey::from_str(mint).ok()?))
            });
            parsed.ok_or_else(|| format!("line {at} isn't `number,mint`").into())
        })
        .collect()
}

/// Mainnet's row for `number`.
fn original(mainnet: &Table, number: u16) -> Result<&Row> {
    mainnet
        .rows()
        .iter()
        .find(|row| row.number == number)
        .ok_or_else(|| {
            format!("mainnet's table has no #{number}: the numbers are 1 to {ROWS}").into()
        })
}

/// Makes the test piggy `number` and mints it to `owner`, signed and paid for
/// by the root alone: an NFT with a Piggy SOL Gang's name, symbol and
/// royalties and with the metadata of mainnet's piggy of that number, whose
/// one creator, verified, is the root. `rent` is what `MINT_LEN` bytes cost.
pub fn create_piggy(
    mainnet: &Table,
    number: u16,
    owner: Pubkey,
    rent: u64,
) -> Result<Vec<Instruction>> {
    let piggy = Piggy::new(number, mint(number)?);
    let uri = format!("{PIGGY_METADATA}{}.json", original(mainnet, number)?.mint);
    let account = solana_system_interface::instruction::create_account_with_seed(
        &ROOT,
        &piggy.mint,
        &ROOT,
        &mint_seed(number),
        rent,
        MINT_LEN,
        &spl_token_interface::ID,
    );
    let initialize = spl_token_interface::instruction::initialize_mint2(
        &spl_token_interface::ID,
        &piggy.mint,
        &ROOT,
        Some(&ROOT),
        0,
    )?;
    let create = CreateV1Builder::new()
        .metadata(piggy.metadata)
        .master_edition(Some(piggy.edition))
        .mint(piggy.mint, false)
        .authority(ROOT)
        .payer(ROOT)
        .update_authority(ROOT, true)
        .spl_token_program(Some(spl_token_interface::ID))
        .name(format!("#{number}"))
        .symbol("PSG".into())
        .uri(uri)
        .seller_fee_basis_points(500)
        .creators(vec![Creator {
            address: ROOT,
            verified: true,
            share: 100,
        }])
        .token_standard(TokenStandard::NonFungible)
        .print_supply(PrintSupply::Zero)
        .instruction();
    let mint_to = MintV1Builder::new()
        .token(piggy.token(&owner))
        .token_owner(Some(owner))
        .metadata(piggy.metadata)
        .master_edition(Some(piggy.edition))
        .mint(piggy.mint)
        .authority(ROOT)
        .payer(ROOT)
        .spl_token_program(spl_token_interface::ID)
        .spl_ata_program(spl_associated_token_account_interface::program::ID)
        .amount(1)
        .instruction();
    Ok(vec![account, initialize, create, mint_to])
}

/// Opens migrations, as the collection's root: the program's delegate address
/// becomes the collection's one update delegate. A collection that already has
/// the UpdateDelegate plugin, `has_plugin`, has its list replaced in the one
/// transaction, so whoever was a delegate before no longer is. The plugin's own
/// authority stays the root's.
pub fn open(has_plugin: bool) -> Instruction {
    let plugin = Plugin::UpdateDelegate(UpdateDelegate {
        additional_delegates: vec![delegate()],
    });
    if has_plugin {
        UpdateCollectionPluginV1Builder::new()
            .collection(COLLECTION)
            .payer(ROOT)
            .authority(Some(ROOT))
            .plugin(plugin)
            .instruction()
    } else {
        AddCollectionPluginV1Builder::new()
            .collection(COLLECTION)
            .payer(ROOT)
            .authority(Some(ROOT))
            .plugin(plugin)
            .instruction()
    }
}

/// Closes migrations, as the collection's root: the plugin goes, and the
/// delegate with it.
pub fn close() -> Instruction {
    RemoveCollectionPluginV1Builder::new()
        .collection(COLLECTION)
        .payer(ROOT)
        .authority(Some(ROOT))
        .plugin_type(PluginType::UpdateDelegate)
        .instruction()
}

/// A new piggy in the collection at `asset`, on the word of the app's old key:
/// what it could do as the collection's delegate, and can't once the program
/// has taken its place. The root only pays, so that the answer is about the
/// key and not about what is left in its wallet.
pub fn create_by_app_key(asset: Pubkey) -> Instruction {
    CreateV2Builder::new()
        .asset(asset)
        .collection(Some(COLLECTION))
        .authority(Some(APP_KEY))
        .payer(ROOT)
        .owner(Some(APP_KEY))
        .name("Delegate test".into())
        .uri(String::new())
        .instruction()
}

/// The address of the new piggy that a migration of `upgrade` with `nonce`
/// creates.
pub fn asset(upgrade: &Piggy, nonce: u64) -> Pubkey {
    let seeds: [&[u8]; 3] = [b"asset", upgrade.mint.as_ref(), &nonce.to_le_bytes()];
    Pubkey::find_program_address(&seeds, &PROGRAM).0
}

/// The program's `migrate` (docs/migrate.md): `holder` burns `burn` and
/// upgrades `upgrade`, both in its associated token accounts and neither
/// verified into a collection.
pub fn migrate(holder: Pubkey, burn: &Piggy, upgrade: &Piggy, nonce: u64) -> Instruction {
    // The first eight bytes of the SHA-256 of `global:migrate`.
    let name = solana_sha256_hasher::hash(b"global:migrate").to_bytes();
    let mut data = name[..8].to_vec();
    data.extend_from_slice(&burn.number.to_le_bytes());
    data.extend_from_slice(&upgrade.number.to_le_bytes());
    data.extend_from_slice(&nonce.to_le_bytes());

    let mut accounts = vec![AccountMeta::new(holder, true)];
    for piggy in [burn, upgrade] {
        accounts.extend([
            AccountMeta::new(piggy.mint, false),
            AccountMeta::new(piggy.token(&holder), false),
            AccountMeta::new(piggy.metadata, false),
            AccountMeta::new(piggy.edition, false),
            // No collection's metadata: the program's own address says so.
            AccountMeta::new_readonly(PROGRAM, false),
        ]);
    }
    accounts.extend([
        AccountMeta::new(COLLECTION, false),
        AccountMeta::new_readonly(delegate(), false),
        AccountMeta::new(asset(upgrade, nonce), false),
        AccountMeta::new_readonly(mpl_core::ID, false),
        AccountMeta::new_readonly(mpl_token_metadata::ID, false),
        AccountMeta::new_readonly(spl_token_interface::ID, false),
        AccountMeta::new_readonly(solana_system_interface::program::ID, false),
        AccountMeta::new_readonly(SYSVAR_INSTRUCTIONS, false),
    ]);
    Instruction {
        program_id: PROGRAM,
        accounts,
        data,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_test_piggy_has_a_mint_of_its_own() {
        let mints = mints().unwrap();
        assert_eq!(mints.len(), usize::from(PIGGIES));
        let distinct: std::collections::BTreeSet<Pubkey> =
            mints.iter().map(|(_, mint)| *mint).collect();
        assert_eq!(distinct.len(), mints.len());
    }

    #[test]
    fn a_list_of_mints_is_a_line_for_each() {
        let mint = Pubkey::new_from_array([7; 32]);
        assert_eq!(
            parse_mints(&format!("1,{mint}\n40,{mint}\n")).unwrap(),
            [(1, mint), (40, mint)]
        );
        for text in [
            "1",
            "x,y",
            "1,not-an-address",
            "-1,11111111111111111111111111111111",
        ] {
            assert!(parse_mints(text).is_err(), "{text}");
        }
    }
}
