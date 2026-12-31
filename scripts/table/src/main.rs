//! The migration program's mint tables: builds mainnet's from its sources and
//! devnet's from it, and holds each to them and to mainnet. `check` and
//! `build-devnet` read only the repository. `chain` and `build` read a mainnet RPC
//! node and the PiggyGang indexer, and send nothing.

use {
    migration_table::{
        chain::{self, Endpoint, Piggy, Rpc},
        devnet,
        table::{hex, parse_art, Art, Row, Table},
        Result,
    },
    solana_pubkey::Pubkey,
    std::{
        collections::BTreeMap,
        path::{Path, PathBuf},
        process::ExitCode,
        str::FromStr,
    },
};

const USAGE: &str = "\
The migration program's mint tables: mainnet's, and devnet's of the test
piggies.

  table check
      Reads no network. Each CSV is a table, the bytes the program is built
      with are the CSV's, and devnet's table gives each number the art that
      mainnet's does. Prints the tables' hashes.

  table chain [--rpc <url>] [--indexer <url>] [--list]
      Holds the table to mainnet: every live piggy's on-chain name is `#` and
      its row's number. With --indexer, every row's number is the indexer's
      too, a burned piggy's included. Prints what it found, and with --list
      the piggies of each small group.

  table build --mint-list <file> --mint-map <file> [--rpc <url>] [--indexer <url>]
      Writes the CSV and the bytes from their sources: the indexer's list of
      the 10,000 mints, the app's map of a mint to its art, the number in each
      live piggy's on-chain name, and the indexer's number for a burned one.

  table build-devnet [--mints <file>]
      Writes devnet's CSV and bytes, and reads no network: the test piggies
      that `devnet mint` makes, or the ones in a file of `number,mint` lines.

  --dir <dir>      Where the CSVs and the bytes are [programs/migration/table]
  --rpc <url>      A mainnet RPC node [$MAINNET_RPC_URL, or the public endpoint].
                   Never printed, since it can carry an API key.
  --indexer <url>  The PiggyGang indexer [build: https://api.indexer.piggygang.net]

An endpoint is an https URL. Plain http is taken for this machine alone:
localhost, 127.0.0.1 or [::1].
";

const PUBLIC_RPC: &str = "https://api.mainnet-beta.solana.com";
const INDEXER: &str = "https://api.indexer.piggygang.net";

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

/// The command line: a command, then `--name value` pairs and `--list`.
struct Args {
    values: BTreeMap<String, String>,
    list: bool,
}

impl Args {
    fn parse(args: &[String]) -> Result<Self> {
        let (mut values, mut list) = (BTreeMap::new(), false);
        let mut args = args.iter();
        while let Some(arg) = args.next() {
            match arg.as_str() {
                "--list" => list = true,
                "--dir" | "--rpc" | "--indexer" | "--mint-list" | "--mint-map" | "--mints" => {
                    let value = args.next().ok_or_else(|| format!("{arg} takes a value"))?;
                    values.insert(arg.clone(), value.clone());
                }
                other => return Err(format!("unknown argument `{other}`\n\n{USAGE}").into()),
            }
        }
        Ok(Self { values, list })
    }

    fn get(&self, name: &str) -> Option<&str> {
        self.values.get(name).map(String::as_str)
    }

    fn required(&self, name: &str) -> Result<&str> {
        self.get(name)
            .ok_or_else(|| format!("{name} is missing\n\n{USAGE}").into())
    }

    /// The directory that holds the table: the program's, unless `--dir`
    /// names another.
    fn dir(&self) -> PathBuf {
        self.get("--dir").map_or_else(
            || Path::new(env!("CARGO_MANIFEST_DIR")).join("../../programs/migration/table"),
            PathBuf::from,
        )
    }

    fn rpc(&self) -> Result<Rpc> {
        let url = self
            .get("--rpc")
            .map(str::to_owned)
            .or_else(|| std::env::var("MAINNET_RPC_URL").ok())
            .unwrap_or_else(|| PUBLIC_RPC.to_owned());
        Rpc::mainnet(Endpoint::new(&url)?)
    }
}

fn run(args: &[String]) -> Result<()> {
    let Some((command, rest)) = args.split_first() else {
        return Err(USAGE.into());
    };
    let args = Args::parse(rest)?;
    match command.as_str() {
        "check" => check(&args),
        "chain" => chain(&args),
        "build" => build(&args),
        "build-devnet" => build_devnet(&args),
        "help" | "--help" | "-h" => {
            print!("{USAGE}");
            Ok(())
        }
        other => Err(format!("unknown command `{other}`\n\n{USAGE}").into()),
    }
}

/// The table `cluster` in `dir`: its CSV, once the bytes beside it are the
/// CSV's.
fn committed(dir: &Path, cluster: &str) -> Result<Table> {
    let csv = dir.join(format!("{cluster}.csv"));
    let table = std::fs::read_to_string(&csv)
        .map_err(|err| format!("reading {}: {err}", csv.display()))
        .and_then(|csv| Table::from_csv(&csv).map_err(|err| err.to_string()))?;
    let bin = dir.join(format!("{cluster}.bin"));
    let bytes = std::fs::read(&bin).map_err(|err| format!("reading {}: {err}", bin.display()))?;
    if Table::from_bytes(&bytes)? != table {
        return Err(format!(
            "{} isn't the bytes of {}: one of them was changed without the other",
            bin.display(),
            csv.display()
        )
        .into());
    }
    Ok(table)
}

/// Mainnet's table in `dir`, which has a row for every number.
fn mainnet(dir: &Path) -> Result<Table> {
    committed(dir, "mainnet")?.whole()
}

fn write(dir: &Path, cluster: &str, table: &Table) -> Result<()> {
    std::fs::create_dir_all(dir)?;
    std::fs::write(dir.join(format!("{cluster}.csv")), table.to_csv())?;
    std::fs::write(dir.join(format!("{cluster}.bin")), table.to_bytes())?;
    println!("wrote {cluster}.csv and {cluster}.bin to {}", dir.display());
    Ok(())
}

fn print_hashes(cluster: &str, table: &Table) {
    println!(
        "{cluster} rows: {}, {} with art",
        table.rows().len(),
        table.with_art()
    );
    println!("{cluster}.bin sha256: {}", table.sha256());
    println!("{cluster} art map sha256: {}", table.art_map_sha256());
}

fn check(args: &Args) -> Result<()> {
    let mainnet = mainnet(&args.dir())?;
    print_hashes("mainnet", &mainnet);
    let devnet = committed(&args.dir(), "devnet")?;
    let mints: Vec<(u16, Pubkey)> = devnet
        .rows()
        .iter()
        .map(|row| (row.number, row.mint))
        .collect();
    if devnet::table(&mainnet, &mints)? != devnet {
        return Err("devnet's table gives a number another art than mainnet's".into());
    }
    print_hashes("devnet", &devnet);
    Ok(())
}

fn build_devnet(args: &Args) -> Result<()> {
    let mints = match args.get("--mints") {
        Some(path) => {
            let source = Source::read(path)?;
            devnet::parse_mints(std::str::from_utf8(&source.bytes)?)?
        }
        None => devnet::mints()?,
    };
    let table = devnet::table(&mainnet(&args.dir())?, &mints)?;
    write(&args.dir(), "devnet", &table)?;
    print_hashes("devnet", &table);
    Ok(())
}

fn chain(args: &Args) -> Result<()> {
    let table = mainnet(&args.dir())?;
    // Before the scan, which takes minutes: an endpoint that isn't one fails
    // here.
    let index_api = args.get("--indexer").map(Endpoint::new).transpose()?;
    let rpc = args.rpc()?;
    let slot = rpc.finalized_slot()?;
    let mints: Vec<Pubkey> = table.rows().iter().map(|row| row.mint).collect();
    let piggies = chain::piggies(&rpc, &mints, slot)?;

    let mut wrong = 0_usize;
    for (row, piggy) in table.rows().iter().zip(&piggies) {
        if let Some(number) = piggy.number()? {
            if number != row.number {
                eprintln!("{} is #{number} on chain, and row {}", row.mint, row.number);
                wrong += 1;
            }
        }
    }
    if let Some(index_api) = &index_api {
        let indexed = chain::indexed(index_api)?;
        if indexed.len() != mints.len() {
            return Err(format!("the indexer lists {} piggies", indexed.len()).into());
        }
        for (row, piggy) in table.rows().iter().zip(&piggies) {
            let indexed = indexed
                .get(&row.mint)
                .ok_or_else(|| format!("the indexer doesn't list {}", row.mint))?;
            if indexed.number != row.number {
                eprintln!(
                    "{} is #{} at the indexer, and row {}",
                    row.mint, indexed.number, row.number
                );
                wrong += 1;
            }
            if indexed.burned == piggy.is_live() {
                eprintln!(
                    "the indexer and the chain disagree on whether {} is burned",
                    row.mint
                );
                wrong += 1;
            }
        }
        println!("the indexer has every row's number");
    }
    report(&table, &piggies, slot, args.list);
    if wrong > 0 {
        return Err(format!("{wrong} rows aren't what mainnet has").into());
    }
    println!("every live piggy's on-chain name is its row's number");
    print_hashes("mainnet", &table);
    Ok(())
}

fn build(args: &Args) -> Result<()> {
    // Each source is read once: the table is built from these bytes, and
    // the hashes that the run reports are theirs.
    let mint_list = Source::read(args.required("--mint-list")?)?;
    let mint_map = Source::read(args.required("--mint-map")?)?;
    let mints = parse_mint_list(&mint_list.bytes)?;
    let art_of = parse_mint_map(&mint_map.bytes)?;
    if let Some(stranger) = art_of.keys().find(|mint| !mints.contains(mint)) {
        return Err(format!("the mint map has {stranger}, which the mint list doesn't").into());
    }

    let index_api = Endpoint::new(args.get("--indexer").unwrap_or(INDEXER))?;
    let rpc = args.rpc()?;
    let slot = rpc.finalized_slot()?;
    let piggies = chain::piggies(&rpc, &mints, slot)?;
    let indexed = chain::indexed(&index_api)?;
    if indexed.len() != mints.len() {
        return Err(format!("the indexer lists {} piggies", indexed.len()).into());
    }

    let rows = piggies
        .iter()
        .map(|piggy| {
            let mint = piggy.mint;
            let indexed = indexed
                .get(&mint)
                .ok_or_else(|| format!("the indexer doesn't list {mint}"))?;
            if indexed.burned == piggy.is_live() {
                return Err(format!(
                    "the indexer and the chain disagree on whether {mint} is burned"
                )
                .into());
            }
            // A live piggy's number is the chain's, which the indexer has to
            // agree with. A burned piggy has no name left on chain.
            let number = match piggy.number()? {
                Some(number) if number == indexed.number => number,
                Some(number) => {
                    return Err(format!(
                        "{mint} is #{number} on chain and #{} at the indexer",
                        indexed.number
                    )
                    .into())
                }
                None => indexed.number,
            };
            Ok(Row {
                number,
                mint,
                art: art_of.get(&mint).copied(),
            })
        })
        .collect::<Result<Vec<_>>>()?;
    let table = Table::new(rows)?.whole()?;

    // In the table's order, for the report.
    let by_mint: BTreeMap<Pubkey, &Piggy> =
        piggies.iter().map(|piggy| (piggy.mint, piggy)).collect();
    let ordered: Vec<&Piggy> = table.rows().iter().map(|row| by_mint[&row.mint]).collect();

    println!("mint list sha256:   {}", mint_list.sha256);
    println!("mint map sha256:    {}", mint_map.sha256);
    report_of(&table, &ordered, slot, args.list);
    print_hashes("mainnet", &table);
    write(&args.dir(), "mainnet", &table)
}

fn report(table: &Table, piggies: &[Piggy], slot: u64, list: bool) {
    let piggies: Vec<&Piggy> = piggies.iter().collect();
    report_of(table, &piggies, slot, list);
}

/// What mainnet has for the table's piggies, which are in the table's order.
fn report_of(table: &Table, piggies: &[&Piggy], slot: u64, list: bool) {
    let rows = table.rows();
    let live: Vec<(&Row, &Piggy)> = rows
        .iter()
        .zip(piggies.iter().copied())
        .filter(|(_, piggy)| piggy.is_live())
        .collect();
    println!("mainnet at finalized slot {slot} or later:");
    println!("  {} live, {} burned", live.len(), rows.len() - live.len());

    let without_art: Vec<&Row> = live
        .iter()
        .filter(|(row, _)| row.art.is_none())
        .map(|(row, _)| *row)
        .collect();
    println!(
        "  live: {} with art, {} without",
        live.len() - without_art.len(),
        without_art.len()
    );
    if list {
        for row in &without_art {
            println!("    #{} {}", row.number, row.mint);
        }
    }

    let mut standards: BTreeMap<String, Vec<&Row>> = BTreeMap::new();
    let mut collections: BTreeMap<String, Vec<&Row>> = BTreeMap::new();
    for (row, piggy) in &live {
        let standard = piggy
            .token_standard()
            .map_or_else(|| "none".to_owned(), |standard| format!("{standard:?}"));
        standards.entry(standard).or_default().push(row);
        let collection = piggy
            .metadata
            .as_ref()
            .and_then(|metadata| metadata.collection.as_ref())
            .map_or_else(
                || "none".to_owned(),
                |collection| {
                    let verified = if collection.verified {
                        "verified"
                    } else {
                        "unverified"
                    };
                    format!("{} ({verified})", collection.key)
                },
            );
        collections.entry(collection).or_default().push(row);
    }
    for (title, groups) in [("token standard", &standards), ("collection", &collections)] {
        println!("  live by {title}:");
        for (name, group) in groups {
            println!("    {name}: {}", group.len());
            // The small groups: a test wants one of each.
            if list && group.len() <= 50 {
                for row in group {
                    println!("      #{} {}", row.number, row.mint);
                }
            }
        }
    }
}

/// A source file of the table: its bytes as one read found them, and their
/// SHA-256. The table is built from these bytes, so the hash is of what the
/// table was built from, whatever becomes of the file meanwhile.
struct Source {
    bytes: Vec<u8>,
    sha256: String,
}

impl Source {
    fn read(path: &str) -> Result<Self> {
        let bytes = std::fs::read(path).map_err(|err| format!("reading {path}: {err}"))?;
        let sha256 = hex(&solana_sha256_hasher::hash(&bytes).to_bytes());
        Ok(Self { bytes, sha256 })
    }
}

/// The indexer's mint list: a JSON array of the 10,000 mints.
fn parse_mint_list(bytes: &[u8]) -> Result<Vec<Pubkey>> {
    let json: serde_json::Value = serde_json::from_slice(bytes)?;
    json.as_array()
        .ok_or("the mint list isn't a JSON array")?
        .iter()
        .map(|mint| {
            let mint = mint.as_str().ok_or("a mint that isn't a string")?;
            Pubkey::from_str(mint).map_err(|_| format!("`{mint}` isn't an address").into())
        })
        .collect()
}

/// The app's mint map: a JSON object of a mint to its art id.
fn parse_mint_map(bytes: &[u8]) -> Result<BTreeMap<Pubkey, Art>> {
    let json: serde_json::Value = serde_json::from_slice(bytes)?;
    json.as_object()
        .ok_or("the mint map isn't a JSON object")?
        .iter()
        .map(|(mint, art)| {
            let art = art.as_str().ok_or("an art id that isn't a string")?;
            let mint = Pubkey::from_str(mint).map_err(|_| format!("`{mint}` isn't an address"))?;
            Ok((mint, parse_art(art)?))
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use {super::*, migration_table::table::ROWS};

    fn dir() -> PathBuf {
        Path::new(env!("CARGO_MANIFEST_DIR")).join("../../programs/migration/table")
    }

    /// The table the program is built with is the one people read.
    #[test]
    fn the_bytes_are_the_csvs() {
        assert_eq!(mainnet(&dir()).unwrap().rows().len(), ROWS);
        for cluster in ["mainnet", "devnet"] {
            let table = committed(&dir(), cluster).unwrap();
            // The CSV is written one way, so a table that is the same is the
            // same file.
            let csv = std::fs::read_to_string(dir().join(format!("{cluster}.csv"))).unwrap();
            assert_eq!(table.to_csv(), csv);
        }
    }

    /// Devnet's table is the test piggies that `devnet mint` makes, with
    /// mainnet's art, and no mint of mainnet's gets into it.
    #[test]
    fn devnets_table_is_the_test_piggies() {
        let mainnet = mainnet(&dir()).unwrap();
        let table = devnet::table(&mainnet, &devnet::mints().unwrap()).unwrap();
        assert_eq!(committed(&dir(), "devnet").unwrap(), table);
        assert_eq!(table.rows().len(), 40);
        // #37 and #38 have no new art: a test piggy to refuse an upgrade of.
        assert_eq!(table.with_art(), 38);
        for (row, original) in table.rows().iter().zip(mainnet.rows()) {
            assert_eq!((row.number, row.art), (original.number, original.art));
        }
        assert!(devnet::table(&mainnet, &[(1, mainnet.rows()[0].mint)]).is_err());
        assert!(devnet::table(&mainnet, &[(10_001, table.rows()[0].mint)]).is_err());
    }

    /// The hash that a build reports is of the bytes the table was built
    /// from: a source is read once, and a file that changes during the scan
    /// of mainnet changes neither.
    #[test]
    fn a_sources_hash_is_of_the_bytes_it_was_parsed_from() {
        let mint = Pubkey::new_from_array([7; 32]);
        let path = std::env::temp_dir().join(format!("migration-source-{}", std::process::id()));
        let read = format!("[\"{mint}\"]");
        std::fs::write(&path, &read).unwrap();
        let source = Source::read(path.to_str().unwrap()).unwrap();
        // The file changes after the read, as it could during the scan.
        std::fs::write(&path, "[]").unwrap();

        assert_eq!(parse_mint_list(&source.bytes).unwrap(), [mint]);
        assert_eq!(
            source.sha256,
            hex(&solana_sha256_hasher::hash(read.as_bytes()).to_bytes())
        );
        assert_ne!(
            source.sha256,
            hex(&solana_sha256_hasher::hash(b"[]").to_bytes())
        );
        std::fs::remove_file(&path).unwrap();
        // A file that isn't there is named, and nothing of an endpoint is.
        let missing = Source::read(path.to_str().unwrap()).err().unwrap();
        assert!(missing.to_string().starts_with("reading "));
    }

    #[test]
    fn the_sources_are_parsed_from_their_bytes() {
        let mint = Pubkey::new_from_array([7; 32]);
        let map = format!("{{\"{mint}\": \"000102030405060708ff\"}}");
        let art_of = parse_mint_map(map.as_bytes()).unwrap();
        assert_eq!(art_of[&mint], [0, 1, 2, 3, 4, 5, 6, 7, 8, 0xff]);
        for (list, map) in [("{}", "[]"), ("[1]", "{\"x\": \"y\"}"), ("", "")] {
            assert!(parse_mint_list(list.as_bytes()).is_err(), "{list}");
            assert!(parse_mint_map(map.as_bytes()).is_err(), "{map}");
        }
    }

    #[test]
    fn the_command_line_takes_what_the_usage_names() {
        let args = |args: &[&str]| {
            Args::parse(&args.iter().map(|arg| (*arg).to_owned()).collect::<Vec<_>>())
        };
        let parsed = args(&["--rpc", "http://node", "--list", "--dir", "/tmp/t"]).unwrap();
        assert_eq!(parsed.get("--rpc"), Some("http://node"));
        assert!(parsed.list);
        assert_eq!(parsed.dir(), PathBuf::from("/tmp/t"));
        assert!(args(&["--rpc"]).is_err());
        assert!(args(&["--mainnet"]).is_err());
        assert!(args(&[]).unwrap().required("--mint-list").is_err());
    }
}
