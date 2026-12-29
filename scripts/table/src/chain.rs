//! What the tool reads over the network, and nothing here writes: every
//! piggy's mint and metadata from a mainnet RPC node, and every piggy's
//! number from the PiggyGang indexer. Both go through `curl`, so the tool
//! itself links no network or TLS code.

use {
    crate::Result,
    base64::{engine::general_purpose::STANDARD as BASE64, Engine},
    mpl_token_metadata::{accounts::Metadata, types::TokenStandard},
    serde_json::{json, Value},
    solana_pubkey::Pubkey,
    std::{
        collections::BTreeMap,
        io::Write,
        process::{Command, Stdio},
        str::FromStr,
        thread::sleep,
        time::Duration,
    },
};

/// `getMultipleAccounts` takes at most 100 addresses.
const ACCOUNTS_PER_CALL: usize = 100;
/// Between two calls, so that a public endpoint doesn't turn the run away.
const PAUSE: Duration = Duration::from_millis(250);
/// How often a call is tried before the run gives up, a little later each
/// time: a public endpoint turns a burst away now and then.
const ATTEMPTS: u32 = 8;
const MAINNET_GENESIS_HASH: &str = "5eykt4UsFv8P8NJdTREpY1vzqKqZKvdpKuc147dw2N9d";
const TOKEN_PROGRAM: Pubkey = Pubkey::from_str_const("TokenkegQfeZyiNwAJbNbGKPFXCWuBvf9Ss623VQ5DA");
/// A mint account of the Token program: its supply is the eight bytes after
/// its optional mint authority.
const MINT_LEN: usize = 82;
const MINT_SUPPLY_AT: usize = 36;
/// The indexer's name for Piggy SOL Gang, and its largest page.
const COLLECTION: &str = "piggy-sol-gang";
const PAGE: usize = 100;

/// Runs `curl` for `url`, with `body` as a JSON POST or as a GET without
/// one, and reads the answer as JSON. An error never names the URL, which
/// can carry an API key.
fn curl(url: &str, body: Option<&Value>) -> Result<Value> {
    let mut command = Command::new("curl");
    command
        .args(["--silent", "--fail", "--max-time", "60"])
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::null());
    if body.is_some() {
        command.args([
            "--header",
            "content-type: application/json",
            "--data-binary",
            "@-",
        ]);
    }
    let mut child = command
        .arg(url)
        .spawn()
        .map_err(|err| format!("could not run curl: {err}"))?;
    // Taken, so that curl sees the end of its input.
    if let (Some(mut stdin), Some(body)) = (child.stdin.take(), body) {
        stdin.write_all(body.to_string().as_bytes())?;
    }
    let output = child.wait_with_output()?;
    if !output.status.success() {
        return Err(format!("curl failed ({})", output.status).into());
    }
    Ok(serde_json::from_slice(&output.stdout)?)
}

/// `read`, tried again a little later each time it fails.
fn retried<T>(what: &str, mut read: impl FnMut() -> Result<T>) -> Result<T> {
    let mut last = String::new();
    for attempt in 1..=ATTEMPTS {
        match read() {
            Ok(value) => return Ok(value),
            Err(err) => last = err.to_string(),
        }
        sleep(Duration::from_secs(u64::from(attempt)));
    }
    Err(format!("{what} failed {ATTEMPTS} times: {last}").into())
}

/// An account as the cluster holds it.
pub struct Account {
    pub owner: Pubkey,
    pub data: Vec<u8>,
}

/// A mainnet RPC node.
pub struct Rpc {
    url: String,
}

impl Rpc {
    /// The node at `url`, once it has said that it serves mainnet.
    pub fn mainnet(url: String) -> Result<Self> {
        let rpc = Self { url };
        let genesis = rpc.call("getGenesisHash", &json!([]))?;
        if genesis.as_str() != Some(MAINNET_GENESIS_HASH) {
            return Err("the RPC node doesn't serve mainnet".into());
        }
        Ok(rpc)
    }

    fn call(&self, method: &str, params: &Value) -> Result<Value> {
        let request = json!({ "jsonrpc": "2.0", "id": 1, "method": method, "params": params });
        retried(method, || {
            let mut response = curl(&self.url, Some(&request))?;
            match response.get_mut("result") {
                Some(result) => Ok(result.take()),
                None => Err(format!("the node answered {}", response["error"]).into()),
            }
        })
    }

    /// The newest slot that the cluster has finalized.
    pub fn finalized_slot(&self) -> Result<u64> {
        self.call("getSlot", &json!([{ "commitment": "finalized" }]))?
            .as_u64()
            .ok_or_else(|| "getSlot answered no number".into())
    }

    /// The accounts at `addresses`, in their order, as the cluster has
    /// finalized them at `slot` or later: `None` where it has none.
    pub fn accounts(&self, addresses: &[Pubkey], slot: u64) -> Result<Vec<Option<Account>>> {
        let mut accounts = Vec::with_capacity(addresses.len());
        for chunk in addresses.chunks(ACCOUNTS_PER_CALL) {
            let keys: Vec<String> = chunk.iter().map(Pubkey::to_string).collect();
            let config =
                json!({ "encoding": "base64", "commitment": "finalized", "minContextSlot": slot });
            let result = self.call("getMultipleAccounts", &json!([keys, config]))?;
            let values = result["value"]
                .as_array()
                .filter(|values| values.len() == chunk.len())
                .ok_or("getMultipleAccounts answered another number of accounts")?;
            for value in values {
                accounts.push(if value.is_null() {
                    None
                } else {
                    Some(account(value)?)
                });
            }
            sleep(PAUSE);
        }
        Ok(accounts)
    }
}

fn account(value: &Value) -> Result<Account> {
    let owner = value["owner"]
        .as_str()
        .ok_or("an account without an owner")?;
    let data = value["data"][0].as_str().ok_or("an account without data")?;
    Ok(Account {
        owner: Pubkey::from_str(owner).map_err(|err| err.to_string())?,
        data: BASE64.decode(data)?,
    })
}

/// A Piggy SOL Gang mint as mainnet holds it.
pub struct Piggy {
    pub mint: Pubkey,
    /// What the mint has issued: 1 for a piggy that is live, and 0 once it is
    /// burned. A burn closes the token account and the edition, and the mint
    /// stays.
    pub supply: u64,
    /// Token Metadata's account for the mint, which a burn closes too.
    pub metadata: Option<Metadata>,
}

impl Piggy {
    pub fn is_live(&self) -> bool {
        self.supply == 1
    }

    /// The number in the piggy's on-chain name, which is `#` and the number
    /// and nothing else. `None` for a burned piggy, which has no name left.
    pub fn number(&self) -> Result<Option<u16>> {
        let Some(metadata) = &self.metadata else {
            return Ok(None);
        };
        // Token Metadata pads a name with zero bytes.
        let name = metadata.name.trim_end_matches('\0');
        let number = name
            .strip_prefix('#')
            .and_then(|digits| digits.parse::<u16>().ok())
            .filter(|number| format!("#{number}") == name)
            .ok_or_else(|| format!("{} is named `{name}`, not `#` and a number", self.mint))?;
        Ok(Some(number))
    }

    pub fn token_standard(&self) -> Option<&TokenStandard> {
        self.metadata.as_ref()?.token_standard.as_ref()
    }
}

/// Every mint of `mints` as mainnet has finalized it at `slot` or later.
pub fn piggies(rpc: &Rpc, mints: &[Pubkey], slot: u64) -> Result<Vec<Piggy>> {
    let metadata: Vec<Pubkey> = mints
        .iter()
        .map(|mint| Metadata::find_pda(mint).0)
        .collect();
    let mint_accounts = rpc.accounts(mints, slot)?;
    let metadata_accounts = rpc.accounts(&metadata, slot)?;
    mints
        .iter()
        .zip(mint_accounts)
        .zip(metadata_accounts)
        .map(|((mint, mint_account), metadata_account)| {
            let mint_account = mint_account.ok_or_else(|| format!("{mint} has no account"))?;
            if mint_account.owner != TOKEN_PROGRAM || mint_account.data.len() != MINT_LEN {
                return Err(format!("{mint} isn't a mint of the Token program").into());
            }
            let supply = mint_account
                .data
                .get(MINT_SUPPLY_AT..MINT_SUPPLY_AT + 8)
                .and_then(|bytes| <[u8; 8]>::try_from(bytes).ok())
                .map(u64::from_le_bytes)
                .ok_or_else(|| format!("{mint} has no supply"))?;
            // A burn leaves nothing at the metadata's address, or one byte.
            let metadata = match metadata_account {
                Some(account) if account.data.len() > 1 => {
                    if account.owner != mpl_token_metadata::ID {
                        return Err(format!("the metadata of {mint} isn't Token Metadata's").into());
                    }
                    let metadata = Metadata::safe_deserialize(&account.data)
                        .map_err(|err| format!("the metadata of {mint}: {err}"))?;
                    if metadata.mint != *mint {
                        return Err(format!("the metadata of {mint} names another mint").into());
                    }
                    Some(metadata)
                }
                _ => None,
            };
            match (supply, &metadata) {
                (1, Some(_)) | (0, None) => Ok(Piggy {
                    mint: *mint,
                    supply,
                    metadata,
                }),
                _ => Err(format!(
                    "{mint} has a supply of {supply} and {} metadata: neither live nor burned",
                    if metadata.is_some() { "has" } else { "no" }
                )
                .into()),
            }
        })
        .collect()
}

/// What the indexer has recorded for a piggy.
pub struct Indexed {
    /// The piggy's number, which the indexer keeps after the piggy's burn.
    pub number: u16,
    pub burned: bool,
}

/// Every Piggy SOL Gang that the indexer at `base` lists, by its mint.
pub fn indexed(base: &str) -> Result<BTreeMap<Pubkey, Indexed>> {
    let base = base.trim_end_matches('/');
    let mut piggies = BTreeMap::new();
    let mut cursor: Option<String> = None;
    loop {
        let mut url = format!("{base}/v1/collections/{COLLECTION}/nfts?limit={PAGE}");
        if let Some(cursor) = &cursor {
            url.push_str("&cursor=");
            url.push_str(cursor);
        }
        let page = retried("the indexer's list", || curl(&url, None))?;
        let rows = page["data"]
            .as_array()
            .ok_or("the indexer listed no data")?;
        for row in rows {
            let address = row["address"]
                .as_str()
                .ok_or("a piggy without an address")?;
            let mint = Pubkey::from_str(address).map_err(|err| err.to_string())?;
            let number = row["number"]
                .as_u64()
                .and_then(|number| u16::try_from(number).ok())
                .ok_or_else(|| format!("the indexer has no number for {mint}"))?;
            let burned = row["burned"]
                .as_bool()
                .ok_or_else(|| format!("the indexer doesn't say whether {mint} is burned"))?;
            if piggies.insert(mint, Indexed { number, burned }).is_some() {
                return Err(format!("the indexer lists {mint} twice").into());
            }
        }
        if page["hasMore"].as_bool() != Some(true) {
            return Ok(piggies);
        }
        cursor = Some(
            page["nextCursor"]
                .as_str()
                .ok_or("the indexer has more and gave no cursor")?
                .to_owned(),
        );
        sleep(PAUSE);
    }
}
