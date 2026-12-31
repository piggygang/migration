//! What the two tools do over the network. `table` reads: every piggy's mint
//! and metadata from a mainnet RPC node, and every piggy's number from the
//! PiggyGang indexer. `devnet` reads a devnet node and sends it transactions,
//! which a mainnet node is never sent: `Devnet` is the one type that sends, and
//! it takes no mainnet node. All of it goes through `curl`, so the tools
//! themselves link no network or TLS code.

use {
    crate::Result,
    base64::{engine::general_purpose::STANDARD as BASE64, Engine},
    mpl_token_metadata::{accounts::Metadata, types::TokenStandard},
    serde_json::{json, Value},
    solana_hash::Hash,
    solana_instruction::Instruction,
    solana_keypair::Keypair,
    solana_message::Message,
    solana_pubkey::Pubkey,
    solana_signer::Signer,
    solana_transaction::Transaction,
    std::{
        cell::Cell,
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
const DEVNET_GENESIS_HASH: &str = "EtWTRABZaYq6iMfeYKouRu166VU2xqa1wcaWoxPkrZBG";
/// Between two looks at whether a transaction has landed.
const POLL: Duration = Duration::from_secs(2);
const TOKEN_PROGRAM: Pubkey = Pubkey::from_str_const("TokenkegQfeZyiNwAJbNbGKPFXCWuBvf9Ss623VQ5DA");
/// A mint account of the Token program: its supply is the eight bytes after
/// its optional mint authority.
const MINT_LEN: usize = 82;
const MINT_SUPPLY_AT: usize = 36;
/// The indexer's name for Piggy SOL Gang, and its largest page.
const COLLECTION: &str = "piggy-sol-gang";
const PAGE: usize = 100;

/// An endpoint that the tool reads: its URL, which can carry an API key and
/// is never printed, and the one protocol that curl may use for it.
pub struct Endpoint {
    url: String,
    protocol: &'static str,
}

impl Endpoint {
    /// `url`, once it is one that the tool may send a key to, and whose
    /// answers it may build a table from: `https`, or plain `http` to this
    /// machine alone, where a local validator or a tunnel listens. Anything
    /// else is refused, in words that don't name the URL.
    pub fn new(url: &str) -> Result<Self> {
        let Some((scheme, rest)) = url.split_once("://") else {
            return Err("the endpoint has to be an https URL".into());
        };
        let protocol = match scheme.to_ascii_lowercase().as_str() {
            "https" => "=https",
            "http" if is_this_machine(rest) => "=http",
            "http" => {
                return Err("plain http is for a node on this machine alone: any other \
                            endpoint has to be https, or its key and its answers cross \
                            the network in the clear"
                    .into())
            }
            _ => return Err("the endpoint has to be an https URL".into()),
        };
        Ok(Self {
            url: url.to_owned(),
            protocol,
        })
    }
}

/// Whether what follows `http://` names this machine and nothing else:
/// `localhost`, `127.0.0.1` or `[::1]`, with a port or without one. A user
/// before the host, which could hide another host behind such a name, makes
/// it another host's.
fn is_this_machine(rest: &str) -> bool {
    let authority = rest.split(['/', '?', '#']).next().unwrap_or_default();
    // `[::1]` has colons of its own.
    let (host, port) = if let Some(port) = authority.strip_prefix("[::1]") {
        ("[::1]", port)
    } else {
        let host = authority.split(':').next().unwrap_or_default();
        (host, authority.get(host.len()..).unwrap_or_default())
    };
    let port_is_one = port.is_empty()
        || port.strip_prefix(':').is_some_and(|digits| {
            !digits.is_empty() && digits.bytes().all(|digit| digit.is_ascii_digit())
        });
    port_is_one
        && matches!(
            host.to_ascii_lowercase().as_str(),
            "localhost" | "127.0.0.1" | "[::1]"
        )
}

/// Runs `curl` for `url`, a URL of `endpoint`, with `body` as a JSON POST or
/// as a GET without one, and reads the answer as JSON. curl gets the
/// endpoint's one protocol and no other. An error never names the URL, which
/// can carry an API key.
fn curl(endpoint: &Endpoint, url: &str, body: Option<&Value>) -> Result<Value> {
    let mut command = Command::new("curl");
    command
        .args(["--silent", "--fail", "--max-time", "60"])
        .args(["--proto", endpoint.protocol])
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
    pub lamports: u64,
    pub owner: Pubkey,
    pub executable: bool,
    pub data: Vec<u8>,
}

/// A mainnet RPC node.
pub struct Rpc {
    endpoint: Endpoint,
}

impl Rpc {
    /// The node at `endpoint`, once it has said that it serves mainnet.
    pub fn mainnet(endpoint: Endpoint) -> Result<Self> {
        let rpc = Self { endpoint };
        let genesis = rpc.call("getGenesisHash", &json!([]))?;
        if genesis.as_str() != Some(MAINNET_GENESIS_HASH) {
            return Err("the RPC node doesn't serve mainnet".into());
        }
        Ok(rpc)
    }

    fn call(&self, method: &str, params: &Value) -> Result<Value> {
        retried(method, || self.call_once(method, params))
    }

    fn call_once(&self, method: &str, params: &Value) -> Result<Value> {
        let request = json!({ "jsonrpc": "2.0", "id": 1, "method": method, "params": params });
        let mut response = curl(&self.endpoint, &self.endpoint.url, Some(&request))?;
        match response.get_mut("result") {
            Some(result) => Ok(result.take()),
            None => Err(format!("the node answered {}", response["error"]).into()),
        }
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
        let config =
            json!({ "encoding": "base64", "commitment": "finalized", "minContextSlot": slot });
        self.accounts_as(addresses, &config)
    }

    fn accounts_as(&self, addresses: &[Pubkey], config: &Value) -> Result<Vec<Option<Account>>> {
        let mut accounts = Vec::with_capacity(addresses.len());
        for chunk in addresses.chunks(ACCOUNTS_PER_CALL) {
            let keys: Vec<String> = chunk.iter().map(Pubkey::to_string).collect();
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
        lamports: value["lamports"]
            .as_u64()
            .ok_or("an account without lamports")?,
        owner: Pubkey::from_str(owner).map_err(|err| err.to_string())?,
        executable: value["executable"].as_bool().unwrap_or_default(),
        data: BASE64.decode(data)?,
    })
}

/// What a node says a transaction would do.
pub struct Simulated {
    /// Why it would fail, as the node has it, or `None` if it would go through.
    pub error: Option<Value>,
    pub logs: Vec<String>,
}

impl Simulated {
    /// The number of the program error that it would fail with, if it is one.
    pub fn custom_error(&self) -> Option<u64> {
        self.error.as_ref()?["InstructionError"][1]["Custom"].as_u64()
    }
}

/// A devnet RPC node, or a validator on this machine that stands in for one:
/// the only node that is sent anything.
pub struct Devnet {
    rpc: Rpc,
    /// The slot that the last transaction landed in. An endpoint can be many
    /// nodes, of which the next one to answer may be behind: every read asks
    /// for a node that has got this far.
    landed: Cell<u64>,
}

impl Devnet {
    /// The node at `endpoint`, once it has said that it serves devnet. One on
    /// this machine may serve a cluster of its own, and never mainnet: a
    /// tunnel to a mainnet node is on this machine too.
    pub fn new(endpoint: Endpoint) -> Result<Self> {
        let local = endpoint.protocol == "=http";
        let rpc = Rpc { endpoint };
        let genesis = rpc.call("getGenesisHash", &json!([]))?;
        if !may_be_sent_to(genesis.as_str().unwrap_or_default(), local) {
            return Err("the RPC node doesn't serve devnet".into());
        }
        let landed = Cell::new(0);
        Ok(Self { rpc, landed })
    }

    /// The accounts at `addresses`, in their order, as the cluster has
    /// confirmed them: `None` where it has none.
    pub fn accounts(&self, addresses: &[Pubkey]) -> Result<Vec<Option<Account>>> {
        let config = json!({
            "encoding": "base64",
            "commitment": "confirmed",
            "minContextSlot": self.landed.get(),
        });
        self.rpc.accounts_as(addresses, &config)
    }

    pub fn account(&self, address: &Pubkey) -> Result<Option<Account>> {
        Ok(self.accounts(&[*address])?.pop().flatten())
    }

    /// The lamports that keep an account of `bytes` bytes.
    pub fn rent(&self, bytes: u64) -> Result<u64> {
        self.rpc
            .call("getMinimumBalanceForRentExemption", &json!([bytes]))?
            .as_u64()
            .ok_or_else(|| "the node named no rent".into())
    }

    /// What `instructions` would do in a transaction that `payer` pays for, if
    /// every key it asks for had signed it. Nothing is signed or sent.
    pub fn simulate(&self, instructions: &[Instruction], payer: &Pubkey) -> Result<Simulated> {
        let transaction = Transaction::new_unsigned(Message::new(instructions, Some(payer)));
        self.simulated(&transaction)
    }

    fn simulated(&self, transaction: &Transaction) -> Result<Simulated> {
        let config = json!({
            "encoding": "base64",
            "commitment": "confirmed",
            "sigVerify": false,
            "replaceRecentBlockhash": true,
            "minContextSlot": self.landed.get(),
        });
        let result = self.rpc.call(
            "simulateTransaction",
            &json!([encoded(transaction)?, config]),
        )?;
        let value = &result["value"];
        let error = value
            .get("err")
            .ok_or("the node simulated nothing")?
            .clone();
        let logs = value["logs"].as_array().into_iter().flatten();
        Ok(Simulated {
            error: (!error.is_null()).then_some(error),
            logs: logs
                .filter_map(|line| line.as_str().map(str::to_owned))
                .collect(),
        })
    }

    /// Sends `instructions` as one transaction that `signer` signs alone and
    /// pays for, and waits until the cluster has confirmed it. Returns its
    /// signature. A transaction that would fail isn't sent.
    pub fn send(&self, instructions: &[Instruction], signer: &Keypair) -> Result<String> {
        let latest = self.rpc.call(
            "getLatestBlockhash",
            &json!([{ "commitment": "confirmed" }]),
        )?;
        let blockhash = latest["value"]["blockhash"]
            .as_str()
            .and_then(|hash| hash.parse().ok())
            .ok_or("the node named no blockhash")?;
        let last_height = latest["value"]["lastValidBlockHeight"]
            .as_u64()
            .ok_or("the node named no last block height")?;
        let transaction = signed(instructions, signer, blockhash)?;

        let simulated = self.simulated(&transaction)?;
        if let Some(error) = simulated.error {
            return Err(format!(
                "the transaction would fail with {error}, so it wasn't sent:\n  {}",
                simulated.logs.join("\n  ")
            )
            .into());
        }

        let signature = transaction.signatures[0].to_string();
        let sent = json!([encoded(&transaction)?, {
            "encoding": "base64",
            "skipPreflight": true,
            "maxRetries": 0,
        }]);
        loop {
            // The height comes before the status: a transaction that isn't
            // there once its last block has passed never lands.
            let height = self
                .rpc
                .call("getBlockHeight", &json!([{ "commitment": "confirmed" }]))?
                .as_u64()
                .ok_or("the node named no block height")?;
            let statuses = self
                .rpc
                .call("getSignatureStatuses", &json!([[signature]]))?;
            let status = &statuses["value"][0];
            if !status["err"].is_null() {
                return Err(format!("{signature} failed with {}", status["err"]).into());
            }
            if matches!(
                status["confirmationStatus"].as_str(),
                Some("confirmed" | "finalized")
            ) {
                self.landed
                    .set(status["slot"].as_u64().ok_or("a status without a slot")?);
                return Ok(signature);
            }
            if height > last_height {
                return Err(format!("{signature} never landed: run the command again").into());
            }
            // The same transaction each time, which lands once at most. A
            // node that turned one send away is asked again by the next.
            let _ = self.rpc.call_once("sendTransaction", &sent);
            sleep(POLL);
        }
    }
}

/// Whether a node of the cluster with the genesis hash `genesis` may be sent a
/// transaction: devnet's, or any but mainnet's on this machine.
fn may_be_sent_to(genesis: &str, local: bool) -> bool {
    genesis == DEVNET_GENESIS_HASH
        || (local && !genesis.is_empty() && genesis != MAINNET_GENESIS_HASH)
}

/// `instructions` in one transaction, paid for and signed by `signer`, which is
/// the only signature that it may need.
fn signed(instructions: &[Instruction], signer: &Keypair, blockhash: Hash) -> Result<Transaction> {
    let message = Message::new_with_blockhash(instructions, Some(&signer.pubkey()), &blockhash);
    if message.header.num_required_signatures != 1 {
        return Err("the transaction needs a signature besides the payer's".into());
    }
    let signature = signer.sign_message(&bincode::serialize(&message)?);
    Ok(Transaction {
        signatures: vec![signature],
        message,
    })
}

/// `transaction` as a node takes it.
fn encoded(transaction: &Transaction) -> Result<String> {
    Ok(BASE64.encode(bincode::serialize(transaction)?))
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

/// Every Piggy SOL Gang that the indexer at `endpoint` lists, by its mint.
pub fn indexed(endpoint: &Endpoint) -> Result<BTreeMap<Pubkey, Indexed>> {
    let base = endpoint.url.trim_end_matches('/');
    let mut piggies = BTreeMap::new();
    let mut cursor: Option<String> = None;
    loop {
        let mut url = format!("{base}/v1/collections/{COLLECTION}/nfts?limit={PAGE}");
        if let Some(cursor) = &cursor {
            url.push_str("&cursor=");
            url.push_str(cursor);
        }
        let page = retried("the indexer's list", || curl(endpoint, &url, None))?;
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

#[cfg(test)]
mod tests {
    use super::*;

    /// The tool sends an endpoint its key, and builds a table from what the
    /// endpoint answers: both cross the network, so the endpoint is https.
    /// Plain http is for this machine alone.
    #[test]
    fn an_endpoint_is_https_or_this_machines_own() {
        for (url, protocol) in [
            ("https://api.mainnet-beta.solana.com", "=https"),
            (
                "https://rpc.example.com/v2?api-key=the-secret-key",
                "=https",
            ),
            ("HTTPS://rpc.example.com", "=https"),
            // An https URL is the host's own business, whatever it is.
            ("https://localhost:8899", "=https"),
            ("http://localhost:8899", "=http"),
            ("http://localhost", "=http"),
            ("http://LocalHost:8899/", "=http"),
            ("http://127.0.0.1:8899", "=http"),
            ("http://127.0.0.1/v1?x=1", "=http"),
            ("http://[::1]:8899", "=http"),
            ("http://[::1]", "=http"),
        ] {
            let endpoint = Endpoint::new(url).unwrap_or_else(|err| panic!("{url}: {err}"));
            assert_eq!(endpoint.protocol, protocol, "{url}");
            assert_eq!(endpoint.url, url);
        }
    }

    #[test]
    fn a_remote_endpoint_in_the_clear_is_refused_without_its_url() {
        for url in [
            "http://rpc.example.com/v2?api-key=the-secret-key",
            "http://api.mainnet-beta.solana.com",
            // Names that only start like this machine's.
            "http://localhost.example.com",
            "http://127.0.0.1.example.com",
            "http://127.0.0.2:8899",
            "http://[::2]:8899",
            "http://[::1]example.com",
            // A user before the host hides the host.
            "http://localhost@example.com/",
            "http://localhost:8899@example.com/",
            "http://user:the-secret-key@localhost:8899",
            // A port that isn't one.
            "http://localhost:",
            "http://localhost:88x99",
            // No scheme, and schemes that aren't the web's.
            "rpc.example.com",
            "localhost:8899",
            "ftp://rpc.example.com",
            "file:///etc/passwd",
            "ws://localhost:8900",
            "",
        ] {
            let error = match Endpoint::new(url) {
                Ok(_) => panic!("`{url}` was taken"),
                Err(error) => error.to_string(),
            };
            // The refusal names neither the URL nor anything of it.
            for part in [
                "example.com",
                "the-secret-key",
                "solana.com",
                "8899",
                "passwd",
            ] {
                assert!(!error.contains(part), "`{part}` in `{error}`");
            }
        }
    }

    /// Whatever the endpoint is called, a mainnet node is sent nothing, and a
    /// remote one has to serve devnet itself.
    #[test]
    fn only_devnet_or_a_local_cluster_is_sent_anything() {
        for local in [false, true] {
            assert!(may_be_sent_to(DEVNET_GENESIS_HASH, local));
            assert!(!may_be_sent_to(MAINNET_GENESIS_HASH, local));
            assert!(!may_be_sent_to("", local));
        }
        let another = "4uhcVJyU9pJkvQyS88uRDiswHXSCkY3zQawwpjk2NsNY";
        assert!(may_be_sent_to(another, true));
        assert!(!may_be_sent_to(another, false));
    }

    /// curl gets the endpoint's protocol and no other: an `https` endpoint
    /// that answers in plain http, or any other way, is curl's to refuse.
    #[test]
    fn curl_is_held_to_the_endpoints_protocol() {
        // Nothing listens at the endpoint: the call fails, and its error has
        // none of the URL.
        let endpoint = Endpoint::new("http://127.0.0.1:9/?api-key=the-secret-key").unwrap();
        let error = curl(&endpoint, &endpoint.url, None)
            .unwrap_err()
            .to_string();
        assert!(error.starts_with("curl failed"), "{error}");
        assert!(!error.contains("the-secret-key") && !error.contains("127.0.0.1"));
        // A URL of another protocol than the endpoint's is refused by curl
        // itself, before it connects: status 1, an unsupported protocol.
        let endpoint = Endpoint::new("https://rpc.example.invalid").unwrap();
        let error = curl(&endpoint, "http://127.0.0.1:9/", None)
            .unwrap_err()
            .to_string();
        assert!(error.contains("exit status: 1"), "{error}");
    }
}
