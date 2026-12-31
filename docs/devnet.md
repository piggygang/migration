# Devnet

The program on devnet migrates test piggies into a test collection, so that the app and the indexer can run against it before anything is on mainnet ([design](design.md), section 8). Nothing there is worth anything.

`cargo run --bin devnet -- check`, in `scripts/table`, says what devnet has right now: whether the program is there, who can create in the collection, and which test piggies are live. It only reads.

## 1. The addresses

| | |
| --- | --- |
| Program | `HNfFXyCjMubT2Jr4kuQJDFnWd5G1kgLVEXWk6yHnkjK7` |
| The program's delegate address | `5kpg4XWZDLrReuA62U1dMar9y9fs8DHGj2zEygiXa4d3` |
| The test collection | `H4N4W6nXBSqHES2Airwe3XNauWji9U6Rr3BZ6MswF5UB` |
| The collection's root | `GQnjReheMYWLqWqDU9jCiubUK6Ys42WntMNqDeDsGTHQ` |
| The app's old key, the collection's delegate before the program | `9HxijCegAXUu9b23vpP8qKDvcfrFx9BXF8Wx8cXGiofL` |

The root is one key on devnet, and stands in for mainnet's vault. It is the program's upgrade authority, and it makes the test piggies.

## 2. The devnet build

```sh
anchor build --ignore-keys -- --features devnet
cargo test -p migration --features devnet
```

The `devnet` feature changes [`src/cluster.rs`](../programs/migration/src/cluster.rs) and nothing else: the program's address, the collection and the table. The metadata base is mainnet's, since test piggies become the real art. Without the feature, a build is mainnet's. The [IDL of the devnet build](../idls/migration-devnet.json) is mainnet's but for the two addresses.

`target/deploy` has one build at a time. The tests of one cluster refuse the other's build, and say which command makes theirs. Anchor refuses every call to a build that runs at another address than its own, so a devnet build put at the mainnet address does nothing.

**The table** is [`programs/migration/table/devnet.csv`](../programs/migration/table/devnet.csv), with `devnet.bin` beside it: test piggies #1 to #40, each with the art that mainnet's table gives its number. #37 and #38 have none, as on mainnet, so they can be burned and never upgraded. Every other number is a row of zeros, under which nothing migrates.

**A test piggy** is an NFT like mainnet's of the same number, with its name, symbol, royalties and metadata. Its mint is derived from the root's address and its number, so the table can list it before it is minted, and only the root can mint it.

## 3. Setting devnet up

Two keys, as `solana-keygen` files outside the repository. The scripts look for them in `~/.config/solana/piggygang`:

| File | Key |
| --- | --- |
| `migration-program-devnet.json` | The program's own, for the first deploy only |
| `migrate-collection-root-devnet.json` | The root's, which signs and pays for all of it |

The root needs about 2.1 SOL to start with: about 1.5 for the program's rent, 0.55 for the test piggies, and the rest for fees. An upgrade needs the program's rent once more for some minutes, and gives it back. `DEVNET_RPC_URL` names an RPC node for both tools. The public one, which they use without it, limits a deploy's rate. Neither prints the URL, which can carry an API key.

The order matters: `open` refuses to name a delegate that no program signs for.

1. **Deploy**, from a clean checkout of the commit to deploy. It takes the verifiable Docker build, and holds the program on devnet to its hash.

   ```sh
   scripts/deploy-devnet.sh --dry-run   # builds and checks, and deploys nothing
   scripts/deploy-devnet.sh
   ```

2. **Mint** the test piggies, to a wallet that isn't the root's. Run again, it mints only what isn't there yet.

   ```sh
   cd scripts/table
   root=~/.config/solana/piggygang/migrate-collection-root-devnet.json
   cargo run --bin devnet -- mint --root "$root" --owner <wallet>
   ```

3. **Open** migrations. One transaction puts the program's delegate address in the place of whatever delegates the collection had, so the app's old key is out as the program comes in. The command then reads the list back, and holds the old key to being refused.

   ```sh
   cargo run --bin devnet -- open --root "$root"
   ```

4. **Migrate** a pair, signed by its holder alone. The command reads back the two burns and the new piggy.

   ```sh
   cargo run --bin devnet -- migrate --holder <keypair> --burn 1 --upgrade 2
   ```

`devnet check` then goes through. `devnet close --root "$root"` closes migrations by taking the plugin off the collection, and `open` opens them again.

**An upgrade** is step 1 again. A deploy that stops halfway leaves its buffer, with the rent in it: `solana program close --buffers`, with the root's keypair, gets it back.

## 4. New test piggies

A migration uses up two test piggies, and a burned one's mint can't be used again. For a new set:

1. Raise `BATCH` in [`scripts/table/src/devnet.rs`](../scripts/table/src/devnet.rs), which gives every number a new mint.
2. `cargo run -- build-devnet` in `scripts/table` writes both files of the table and prints the hashes.
3. Put the hashes in `programs/migration/src/table.rs` and in [table.md](table.md).
4. Once that is merged, deploy it and mint, as above.

Piggies that something else minted, such as a faucet's pool, get into the table the same way. Step 2 is then `cargo run -- build-devnet --mints <file>`, with a line `number,mint` for each, and step 1 and the minting fall away. The tests that hold the table to the tool's own test piggies change with it.

Until the deploy, devnet migrates only what its old table lists.

## 5. What the tests hold

The devnet build has tests of its own, in `programs/migration/tests/devnet`. They send the tool's own instructions to the devnet build, next to mainnet's mpl-core and Token Metadata, on the test collection as devnet had it on 2026-12-31 ([tests.md](tests.md), section 3).
