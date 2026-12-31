//! Sets the migration program up on devnet once it is deployed there, and
//! tries it (docs/devnet.md): mints the test piggies, names the program as the
//! test collection's one update delegate, migrates a pair, and checks all of
//! it. It sends transactions to devnet, or to a validator on this machine, and
//! to nothing else.

use {
    migration_table::{
        chain::{Account, Devnet, Endpoint},
        devnet::{self, Piggy, APP_KEY, COLLECTION, PIGGIES, PROGRAM, ROOT},
        table::{hex, Row, Table},
        Result,
    },
    mpl_core::{errors::MplCoreError, types::UpdateAuthority, Asset, AuthorityType, Collection},
    solana_keypair::Keypair,
    solana_pubkey::Pubkey,
    solana_signer::Signer,
    std::{collections::BTreeMap, process::ExitCode, str::FromStr},
};

const USAGE: &str = "\
Sets the migration program up on devnet, and tries it.

  devnet addresses
      Prints the program's address, its delegate's, the test collection's and
      the root's. Reads no network.

  devnet check
      Reads devnet and sends nothing: the program is there, it is the test
      collection's one update delegate, and the app's old key can't create.
      Prints which test piggies are live, burned or not minted.

  devnet mint --root <keypair> --owner <address>
      Mints every test piggy that isn't there yet to the owner, and gives the
      owner the SOL for a few fees if it has none.

  devnet open --root <keypair>
      Opens migrations: the program's delegate address becomes the test
      collection's one update delegate, in the place of whoever was.

  devnet close --root <keypair>
      Closes migrations: the collection has no update delegate any more.

  devnet migrate --holder <keypair> --burn <number> --upgrade <number>
      Migrates two test piggies of the holder's, signed by the holder alone,
      and reads back the two burns and the new piggy.

  --rpc <url>  A devnet RPC node [$DEVNET_RPC_URL, or the public endpoint].
               Never printed, since it can carry an API key.

A keypair is a solana-keygen file, outside the repository.
";

const PUBLIC_RPC: &str = "https://api.devnet.solana.com";
/// What an owner of test piggies gets, and what it has to have before it gets
/// none: a migration's fee is 5,000 lamports.
const OWNER_LAMPORTS: u64 = 20_000_000;
const OWNER_LOW: u64 = 5_000_000;
/// mpl-core's `NoApprovals`: the signer has no say over the collection.
const NO_APPROVALS: u64 = MplCoreError::NoApprovals as u64;
/// What the program is built with: mainnet's table has the art and the
/// original of each test piggy, and devnet's the test piggies.
const MAINNET_CSV: &str = include_str!("../../../../programs/migration/table/mainnet.csv");
const DEVNET_CSV: &str = include_str!("../../../../programs/migration/table/devnet.csv");
const METADATA_BASE: &str = "https://assets.piggygang.net/piggy-gang/json/";

fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();
    match run(&args) {
        Ok(()) => ExitCode::SUCCESS,
        Err(err) => {
            eprintln!("error: {err}");
            ExitCode::FAILURE
        }
    }
}

/// The command line: a command, then `--name value` pairs.
struct Args(BTreeMap<String, String>);

impl Args {
    fn parse(args: &[String], known: &[&str]) -> Result<Self> {
        let mut values = BTreeMap::new();
        let mut args = args.iter();
        while let Some(arg) = args.next() {
            if arg != "--rpc" && !known.contains(&arg.as_str()) {
                return Err(format!("unknown argument `{arg}`\n\n{USAGE}").into());
            }
            let value = args.next().ok_or_else(|| format!("{arg} takes a value"))?;
            values.insert(arg.clone(), value.clone());
        }
        Ok(Self(values))
    }

    fn required(&self, name: &str) -> Result<&str> {
        self.0
            .get(name)
            .map(String::as_str)
            .ok_or_else(|| format!("{name} is missing\n\n{USAGE}").into())
    }

    fn node(&self) -> Result<Devnet> {
        let url = self
            .0
            .get("--rpc")
            .cloned()
            .or_else(|| std::env::var("DEVNET_RPC_URL").ok())
            .unwrap_or_else(|| PUBLIC_RPC.to_owned());
        Devnet::new(Endpoint::new(&url)?)
    }

    /// The root's key: the collection's root, whose address the test piggies'
    /// mints are derived from.
    fn root(&self) -> Result<Keypair> {
        let root = read_keypair(self.required("--root")?)?;
        if root.pubkey() != ROOT {
            return Err(format!("--root is {}, and the root is {ROOT}", root.pubkey()).into());
        }
        Ok(root)
    }

    fn number(&self, name: &str) -> Result<u16> {
        let number = self.required(name)?;
        number
            .parse()
            .map_err(|_| format!("{name}: `{number}` isn't a number").into())
    }
}

fn run(args: &[String]) -> Result<()> {
    let Some((command, rest)) = args.split_first() else {
        return Err(USAGE.into());
    };
    let args = |known: &[&str]| Args::parse(rest, known);
    match command.as_str() {
        "addresses" => {
            args(&[])?;
            addresses();
            Ok(())
        }
        "check" => check(&args(&[])?.node()?),
        "mint" => mint(&args(&["--root", "--owner"])?),
        "open" => open(&args(&["--root"])?),
        "close" => close(&args(&["--root"])?),
        "migrate" => migrate(&args(&["--holder", "--burn", "--upgrade"])?),
        "help" | "--help" | "-h" => {
            print!("{USAGE}");
            Ok(())
        }
        other => Err(format!("unknown command `{other}`\n\n{USAGE}").into()),
    }
}

/// A solana-keygen file's key. An error names the path and nothing of what the
/// file has.
fn read_keypair(path: &str) -> Result<Keypair> {
    let bytes = std::fs::read(path).map_err(|err| format!("reading {path}: {err}"))?;
    let bytes: Vec<u8> = serde_json::from_slice(&bytes)
        .map_err(|_| format!("{path} isn't a solana-keygen keypair"))?;
    // It refuses a key whose two halves don't match.
    Keypair::try_from(bytes.as_slice())
        .map_err(|_| format!("{path} isn't a solana-keygen keypair").into())
}

fn addresses() {
    println!("program     {PROGRAM}");
    println!("delegate    {}", devnet::delegate());
    println!("collection  {COLLECTION}");
    println!("root        {ROOT}");
}

fn sent(what: &str, signature: &str) {
    println!("{what}\n  https://explorer.solana.com/tx/{signature}?cluster=devnet");
}

/// Devnet's table, as the program is built with it.
fn table() -> Result<Table> {
    Table::from_csv(DEVNET_CSV)
}

fn mint(args: &Args) -> Result<()> {
    let root = args.root()?;
    let owner = args.required("--owner")?;
    let owner = Pubkey::from_str(owner).map_err(|_| format!("`{owner}` isn't an address"))?;
    let mainnet = Table::from_csv(MAINNET_CSV)?.whole()?;
    // The program refuses a piggy that its table doesn't list, so none is
    // minted that the table lacks.
    let mints = devnet::mints()?;
    if devnet::table(&mainnet, &mints)? != table()? {
        return Err("devnet's table lists other test piggies than this mints".into());
    }

    let node = args.node()?;
    let addresses: Vec<Pubkey> = mints.iter().map(|(_, mint)| *mint).collect();
    let accounts = node.accounts(&addresses)?;
    let rent = node.rent(devnet::MINT_LEN)?;
    let mut minted = 0;
    for ((number, _), account) in mints.iter().zip(&accounts) {
        // One transaction makes a piggy whole, so its mint is there once the
        // piggy is, and stays once it is burned.
        if account.is_none() {
            let signature = node.send(
                &devnet::create_piggy(&mainnet, *number, owner, rent)?,
                &root,
            )?;
            sent(&format!("minted #{number} to {owner}"), &signature);
            minted += 1;
        }
    }
    let held = node.account(&owner)?.map_or(0, |account| account.lamports);
    if held < OWNER_LOW {
        let transfer =
            solana_system_interface::instruction::transfer(&ROOT, &owner, OWNER_LAMPORTS);
        let signature = node.send(&[transfer], &root)?;
        sent(&format!("sent {owner} SOL for its fees"), &signature);
    }
    println!(
        "{minted} test piggies minted, {} were there",
        mints.len() - minted
    );
    Ok(())
}

/// The test collection as mpl-core reads it.
fn collection(node: &Devnet) -> Result<Collection> {
    let account = node
        .account(&COLLECTION)?
        .filter(|account| account.owner == mpl_core::ID)
        .ok_or("the test collection isn't there")?;
    Ok(*Collection::deserialize(&account.data)?)
}

/// The collection's update delegates, or `None` without the plugin.
fn delegates(collection: &Collection) -> Option<&[Pubkey]> {
    let plugin = collection.plugin_list.update_delegate.as_ref()?;
    Some(&plugin.update_delegate.additional_delegates)
}

fn is_deployed(node: &Devnet) -> Result<bool> {
    Ok(node
        .account(&PROGRAM)?
        .is_some_and(|account| account.executable))
}

/// Migrations are open, and only through the program: its delegate address is
/// the collection's one update delegate, only the root may change that, and
/// the app's old key can't create any more.
fn hold_open(node: &Devnet) -> Result<()> {
    let collection = collection(node)?;
    if collection.base.update_authority != ROOT {
        return Err(format!("the root is {}", collection.base.update_authority).into());
    }
    let expected = devnet::delegate();
    match delegates(&collection) {
        Some([delegate]) if *delegate == expected => {}
        Some(others) => {
            return Err(format!("the update delegates are {others:?}, not {expected} alone").into())
        }
        None => return Err("migrations are closed: the collection has no update delegate".into()),
    }
    // The plugin's own authority could name other delegates.
    let authority = collection
        .plugin_list
        .update_delegate
        .as_ref()
        .map(|plugin| &plugin.base.authority.authority_type);
    if !matches!(authority, Some(AuthorityType::UpdateAuthority)) {
        return Err(format!("the plugin's authority isn't the root's: {authority:?}").into());
    }
    println!("the one update delegate is the program's, {expected}");

    // Simulated, so that nobody needs the key: the node takes it as signed.
    let create = devnet::create_by_app_key(Keypair::new().pubkey());
    let simulated = node.simulate(&[create], &ROOT)?;
    if simulated.custom_error() != Some(NO_APPROVALS) {
        return Err(format!(
            "a create by the app's old key {APP_KEY} wasn't refused with NoApprovals, but: {:?}\n  {}",
            simulated.error,
            simulated.logs.join("\n  ")
        )
        .into());
    }
    println!("the app's old key {APP_KEY} can't create: NoApprovals");
    Ok(())
}

fn open(args: &Args) -> Result<()> {
    let root = args.root()?;
    let node = args.node()?;
    // A delegate that no program signs for would leave migrations closed.
    if !is_deployed(&node)? {
        return Err(format!("the program isn't at {PROGRAM}: deploy it first").into());
    }
    let before = collection(&node)?;
    let has_plugin = delegates(&before).is_some();
    if delegates(&before) == Some(&[devnet::delegate()]) {
        println!("migrations are open already");
    } else {
        if let Some(others) = delegates(&before) {
            println!("the update delegates were {others:?}");
        }
        let signature = node.send(&[devnet::open(has_plugin)], &root)?;
        sent("opened migrations", &signature);
    }
    hold_open(&node)
}

fn close(args: &Args) -> Result<()> {
    let root = args.root()?;
    let node = args.node()?;
    if delegates(&collection(&node)?).is_none() {
        println!("migrations are closed already");
        return Ok(());
    }
    let signature = node.send(&[devnet::close()], &root)?;
    sent("closed migrations", &signature);
    if let Some(left) = delegates(&collection(&node)?) {
        return Err(format!("the update delegates are still {left:?}").into());
    }
    println!("the collection has no update delegate");
    Ok(())
}

/// What a mint has issued, from its account: 1 for a live piggy, 0 for a
/// burned one.
fn supply(account: &Account) -> Option<u64> {
    let bytes = account.data.get(36..44)?;
    Some(u64::from_le_bytes(bytes.try_into().ok()?))
}

fn migrate(args: &Args) -> Result<()> {
    let holder = read_keypair(args.required("--holder")?)?;
    let table = table()?;
    let row = |name: &str| -> Result<&Row> {
        let number = args.number(name)?;
        table
            .rows()
            .iter()
            .find(|row| row.number == number)
            .ok_or_else(|| format!("no test piggy is #{number}").into())
    };
    let (burn_row, upgrade_row) = (row("--burn")?, row("--upgrade")?);
    let burn = Piggy::new(burn_row.number, burn_row.mint);
    let upgrade = Piggy::new(upgrade_row.number, upgrade_row.mint);
    // Random, as the app's is: a new key's first eight bytes.
    let nonce = Keypair::new().pubkey().to_bytes()[..8]
        .iter()
        .fold(0_u64, |nonce, byte| nonce << 8 | u64::from(*byte));
    let asset = devnet::asset(&upgrade, nonce);

    let node = args.node()?;
    let instruction = devnet::migrate(holder.pubkey(), &burn, &upgrade, nonce);
    let signature = node.send(&[instruction], &holder)?;
    sent(
        &format!(
            "migrated: #{} burned, #{} upgraded, signed by {} alone",
            burn.number,
            upgrade.number,
            holder.pubkey()
        ),
        &signature,
    );

    for (piggy, account) in [&burn, &upgrade]
        .iter()
        .zip(node.accounts(&[burn.mint, upgrade.mint])?)
    {
        if account.as_ref().and_then(supply) != Some(0) {
            return Err(format!("#{} isn't burned", piggy.number).into());
        }
        println!("burned #{}, {}", piggy.number, piggy.mint);
    }
    let account = node.account(&asset)?.ok_or("the new piggy isn't there")?;
    let new = Asset::deserialize(&account.data)?;
    let art = upgrade_row.art.ok_or("the upgraded piggy has no art")?;
    let uri = format!("{METADATA_BASE}{}.json", hex(&art));
    if account.owner != mpl_core::ID
        || new.base.owner != holder.pubkey()
        || new.base.update_authority != UpdateAuthority::Collection(COLLECTION)
        || new.base.name != format!("#{}", upgrade.number)
        || new.base.uri != uri
    {
        return Err(format!("the new piggy {asset} isn't what it has to be").into());
    }
    println!("created {}, {asset}, {uri}", new.base.name);
    Ok(())
}

fn check(node: &Devnet) -> Result<()> {
    addresses();
    let table = table()?;
    let mints: Vec<Pubkey> = table.rows().iter().map(|row| row.mint).collect();
    let (mut live, mut burned, mut missing) = (Vec::new(), Vec::new(), Vec::new());
    for (row, account) in table.rows().iter().zip(node.accounts(&mints)?) {
        match account.as_ref().map(supply) {
            None => missing.push(row.number),
            Some(Some(1)) => live.push(row.number),
            Some(Some(0)) => burned.push(row.number),
            Some(_) => return Err(format!("the mint of #{} is no piggy's", row.number).into()),
        }
    }
    println!("test piggies of {PIGGIES}: live {live:?}, burned {burned:?}, not minted {missing:?}");
    if !is_deployed(node)? {
        return Err(format!("the program isn't at {PROGRAM}").into());
    }
    println!("the program is deployed");
    hold_open(node)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_command_takes_its_own_arguments() {
        let args = |args: &[&str]| {
            let args: Vec<String> = args.iter().map(|arg| (*arg).to_owned()).collect();
            Args::parse(&args, &["--root"])
        };
        assert_eq!(
            args(&["--root", "a"]).unwrap().required("--root").unwrap(),
            "a"
        );
        assert!(args(&["--rpc", "https://node"]).is_ok());
        assert!(args(&["--root"]).is_err());
        assert!(args(&["--holder", "a"]).is_err());
        assert!(args(&[]).unwrap().required("--root").is_err());
    }

    /// The root's own key and no other: the test piggies' mints are derived
    /// from its address. An error has nothing of the file's.
    #[test]
    fn a_key_that_isnt_the_roots_is_refused() {
        let path = std::env::temp_dir().join(format!("migration-devnet-{}", std::process::id()));
        let args = Args(BTreeMap::from([(
            "--root".to_owned(),
            path.to_str().unwrap().to_owned(),
        )]));
        let key: Vec<String> = Keypair::new()
            .to_bytes()
            .iter()
            .map(u8::to_string)
            .collect();
        std::fs::write(&path, format!("[{}]", key.join(","))).unwrap();
        let error = args.root().err().unwrap().to_string();
        assert!(error.contains("the root is GQnj"), "{error}");

        for content in ["[1,2,3]", "[11,22,3344]", "secret", &"[1,".repeat(64)] {
            std::fs::write(&path, content).unwrap();
            let error = args.root().err().unwrap().to_string();
            assert!(error.ends_with("isn't a solana-keygen keypair"), "{error}");
        }
        std::fs::remove_file(&path).unwrap();
    }

    #[test]
    fn a_mints_supply_is_read_from_its_account() {
        let mut data = vec![0; 82];
        data[36] = 1;
        let account = |data| Account {
            lamports: 1,
            owner: Pubkey::default(),
            executable: false,
            data,
        };
        assert_eq!(supply(&account(data)), Some(1));
        assert_eq!(supply(&account(vec![0; 82])), Some(0));
        assert_eq!(supply(&account(Vec::new())), None);
    }
}
