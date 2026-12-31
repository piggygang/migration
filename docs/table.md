# The mint table

The program is built with a table of every Piggy SOL Gang: for each number, 1 to 10,000, the mint that has the number and the art it becomes. The table decides which mints the program burns, what each new piggy is named and which art it gets. Nothing else does, and nobody can change it without upgrading the program ([design](design.md), section 4).

## 1. The files

| File | What |
| --- | --- |
| [`programs/migration/table/mainnet.csv`](../programs/migration/table/mainnet.csv) | The table as people read it: `number,mint,art`, one line for each number, in order |
| `programs/migration/table/mainnet.bin` | The table as the program is built with it: 10,000 rows of 42 bytes |
| [`devnet.csv`](../programs/migration/table/devnet.csv) and `devnet.bin`, beside them | The same for the devnet build: test piggies #1 to #40, and zeros for every other number ([devnet.md](devnet.md)) |
| [`programs/migration/src/cluster.rs`](../programs/migration/src/cluster.rs) | Builds the bytes into the program. The array's length holds the file to 10,000 whole rows |
| [`scripts/table`](../scripts/table) | The tool that builds both files from their sources, and holds them to each other and to mainnet |

**A row** is the mint's 32 bytes, then the art id's 10. The row of number `N` starts at byte `42 × (N − 1)`.

**The art id** names the new piggy's metadata: `https://assets.piggygang.net/piggy-gang/json/{art id in hex}.json`. In the CSV it is 20 lowercase hex digits.

**A piggy without new art** has an empty art id in the CSV and ten zero bytes in the program. It can be the piggy that is burned, and never the one that is upgraded. No real art id is zeros, and the tool refuses a table in which one is.

## 2. Where it comes from

| Source | What it gives | SHA-256 of the file, as read on 2026-12-29 |
| --- | --- | --- |
| The indexer's mint list of Piggy SOL Gang | The 10,000 mints | `a02e1e62ff3d328fb5ab32f90d4f043dc37e48e003240704a238b1730f894b90` |
| The app's mint map | The art id of each of the 9,921 mints that have one | `d79284290404c890cc4c92308251862e1a732606682667cb0bc83147fa4c374b` |
| Mainnet | The number of every live piggy, from its on-chain name, which is `#` and the number | |
| The indexer's API | The number of every burned piggy, which has no name left on chain | |

The tool takes a live piggy's number from the chain, and stops unless the indexer has the same. It then holds the whole to a table's rules: 10,000 rows, every number from 1 to 10,000 once, every mint once, and every art id once.

## 3. The hashes

| | SHA-256 | Pinned by |
| --- | --- | --- |
| `mainnet.bin` | `ea4b3a963d3a027aada8809d1dc2de0a1de02c5c2c24ebd8b42ae12ca9a48c09` | The program's unit tests |
| The art of every mint | `6db409035402d9bfcee8d5f02557e148a6af4f84bf9a4df064059f2808517c04` | The program's unit tests, and the app's |

Devnet's table has the same two, pinned by the devnet build's unit tests:

| | SHA-256 |
| --- | --- |
| `devnet.bin` | `a984ac697ee627fce45cb3c246a4f33763ff33158a4acf44dd500acd38404430` |
| The art of every test piggy's mint | `3c874a46273b2b193c67284375eff66dc4f147ccf47e30df348290e3f445b14b` |

**The art hash** is one that the app can make from its own mint map, so each repository pins the same value and neither changes what a piggy becomes without the other. The recipe: for every mint that has art, the line `mint art`, with one space, the mint in base58 and the art id in lowercase hex. Order the lines by the mint's text, byte by byte. End each with a newline. Hash the whole with SHA-256.

## 4. What mainnet had

Read by the tool on 2026-12-29, at finalized slot 487,200,491:

| | Piggies |
| --- | --- |
| In the table | 10,000 |
| With new art | 9,921 |
| Live | 7,840 |
| Burned | 2,160 |
| Live, with new art | 7,826 |
| Live, without new art | 14 |
| Live, with the token standard `NonFungible` | 7,824 |
| Live, without a token standard | 16 |
| Live, in a certified collection | 0 |

Every live piggy's on-chain name was its row's number.

## 5. Checking it

The tool is its own workspace, in `scripts/table`.

```sh
cd scripts/table
cargo run -- check                      # reads no network: the bytes are the CSV's, and the hashes, for both clusters
cargo run -- chain                      # reads mainnet: every live piggy's name is its row's number
cargo run -- chain --indexer https://api.indexer.piggygang.net --list
```

`chain` reads 20,000 accounts in 200 calls, which the public endpoint takes in about two minutes. `MAINNET_RPC_URL`, or `--rpc`, names another endpoint. With `--indexer` it also holds every row's number to the indexer's, a burned piggy's included, and `--list` names the piggies of each small group, such as the live ones without art. Neither command sends anything.

An endpoint is an `https` URL: its key and its answers cross the network, and a table is built from the answers. Plain `http` is taken for this machine alone, `localhost`, `127.0.0.1` or `[::1]`. The tool never prints an endpoint's URL, which can carry an API key.

`cargo test` there holds the bytes to the CSV too, so CI does on every pull request. The program's own tests pin the two hashes, and its build fails on a file that isn't 420,000 bytes.

## 6. Changing it

A table only changes in a pull request that says why, with all of these together:

1. `cargo run -- build --mint-list <file> --mint-map <file>` in `scripts/table`, with both source files, which writes the CSV and the bytes and prints the hashes. Each source is read once, so the hash it prints for a source is of the bytes the table was built from.
2. The two pinned hashes in `programs/migration/src/table.rs`, and the figures on this page.
3. The art hash in the app, if the art of any mint changed.

On a cluster the table changes only with a program upgrade, which the vault signs.

Devnet's table changes with its test piggies ([devnet.md](devnet.md), section 4), and has to have the art of mainnet's: `check` holds it to that.

## 7. Does a table this size work

The design asked for this before anything else was built: whether 420,000 bytes of table compile, load and read cheaply, with a proof against the table's hash as the fallback. They do. Measured on 2026-12-29 with a program that had the table and one lookup, on Anchor 1.2.2 and platform-tools v1.57:

| | |
| --- | --- |
| Compiles | To a program of 494,032 bytes, in the SBPF v3 format: 432,128 of read-only data and 61,384 of code |
| Loads | In LiteSVM's Agave 4.2 runtime in 28 ms, and as a deploy on a local Agave 4.1.2 validator |
| Reads | A lookup and the comparison of the mint cost 40 compute units, the same for the first row and the last |

The program itself is 581,544 bytes with both calls. At mainnet's rent of 2026-12-29, 2,575 lamports a byte, its account holds about 1.5 SOL, of which the table is 1.08.
