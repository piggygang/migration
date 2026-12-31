# PiggyGang Migration program

Migrates two Piggy SOL Gang to one Piggy Gang, on Solana. A holder's one signature burns both old piggies and creates the new one, or does nothing.

This repository is the Anchor program behind Piggy Migration. It has one instruction, `migrate`, keeps no account, and has no settings and no admin. It knows every Piggy SOL Gang and what each becomes, because the list is built into it. The [design](docs/design.md) says why: the program takes the place of a server key that could have changed Piggy Gang's whole collection.

|  |  |
| --- | --- |
| Program ID | On mainnet, not chosen yet: [a placeholder that no key signs for](#program-id). On devnet, `HNfFXyCjMubT2Jr4kuQJDFnWd5G1kgLVEXWk6yHnkjK7` ([docs/devnet.md](docs/devnet.md)) |
| Framework | Anchor 1.2.2 on the Solana 3 crates, tested in-process on LiteSVM |
| NFTs | Burns Metaplex Token Metadata NFTs, creates a Metaplex Core asset |
| Interface | [`idls/migration.json`](idls/migration.json), and [docs/migrate.md](docs/migrate.md) |
| Status | Built and tested. **Unaudited, and not on mainnet.** It has no power over the collection until the collection's root names its delegate, which comes last ([design](docs/design.md), section 8). |

## Contents

- [Quick start](#quick-start)
- [How a migration works](#how-a-migration-works)
- [The mint table](#the-mint-table)
- [Opening and closing migrations](#opening-and-closing-migrations)
- [Toolchain](#toolchain), [Build](#build) and [Test](#test)
- [CI](#ci)
- [Verified build](#verified-build)
- [Devnet](#devnet)
- [Mainnet](#mainnet)
- [Program ID](#program-id)
- [Keys](#keys)
- [Dependencies](#dependencies)
- [Layout](#layout)
- [Further reading](#further-reading)
- [License](#license)

## Quick start

You need the [toolchain](#toolchain): Anchor 1.2.2, Agave 4.1.2 and Rust 1.95.0.

```sh
git clone https://github.com/piggygang/migration
cd migration
anchor build --ignore-keys   # target/deploy/migration.so and target/idl/migration.json
scripts/fetch-programs.sh    # once: the other projects' programs that the tests run
cargo test                   # the LiteSVM suite: no validator, no network
```

Always pass `--ignore-keys`, and never run `anchor keys sync` or `anchor deploy`. [Build](#build) explains why. The tests run Token Metadata, mpl-core and Squads v4, which aren't the repository's to commit: [Fixtures](#fixtures) says how they are fetched and pinned.

## How a migration works

The caller passes the number of the piggy to burn, the number of the piggy to upgrade, and a random nonce. Both piggies are burned. The new piggy is named after the upgraded one, `#N`, and gets that piggy's new art.

| ID | The program checks, before anything is burned |
| --- | --- |
| C1 | The holder signed |
| C2 | Both numbers are 1 to 10,000, and they differ |
| C3 | Each mint is the one the table lists under that number |
| C4 | The upgraded piggy has new art |
| C5 | Each token account belongs to the holder, is for that mint and holds exactly 1 |
| C6 | The collection is Piggy Gang's address, fixed in the program |
| C7 | mpl-core, Token Metadata, SPL Token and the system program are the real ones |

Then it calls Token Metadata's `BurnV1` twice, with the holder's signature, and mpl-core's `CreateV2` once, signed for the collection by an address that only the program signs for. It calls nothing else, and takes no collection, name or metadata address from the caller. If any step fails, all of it rolls back.

[docs/migrate.md](docs/migrate.md) has the accounts, where each check runs, the errors, and what the program leaves to the programs it calls.

### Numbers

| | |
| --- | --- |
| A migration's transaction, with a priority fee | 772 bytes, or 804 with a certified collection's metadata |
| A migration's compute | 90,336 units, and 1,500 more for each further try of an address |
| The program | About 580,000 bytes, 420,000 of them the table |
| What a pair leaves its holder, at mainnet's rent of 2026-12-29 | About 0.0051 SOL, or 0.0077 with token accounts opened before the rent fell |

The tests measure the first two, and [docs/migrate.md](docs/migrate.md), section 8, has the lamports.

## The mint table

10,000 rows, one for each Piggy SOL Gang number: the mint that has the number, and the id of the art it becomes. 9,921 have art. The other 79 can be burned, and never upgraded.

The table is [`programs/migration/table/mainnet.csv`](programs/migration/table/mainnet.csv) for people, and `mainnet.bin` beside it for the build. The program's tests pin the hash of the bytes, and the tool in [`scripts/table`](scripts/table) holds them to the CSV and to mainnet:

```sh
cd scripts/table
cargo run -- check   # reads no network
cargo run -- chain   # reads mainnet: every live piggy's on-chain name is its row's number
```

[docs/table.md](docs/table.md) has the sources, the hashes, what mainnet had when the table was built, and how a table changes.

## Opening and closing migrations

Neither is an instruction of this program. The collection's root, a Squads vault, opens migrations by adding mpl-core's UpdateDelegate plugin to the collection, with the program's delegate address as its one delegate, and closes them by removing the plugin. While the delegate isn't there, every migration fails at the create and burns nothing.

The tests run both as the vault's transactions, through Squads, on mainnet's collection and multisig ([docs/migrate.md](docs/migrate.md), section 9).

**The app's own switch only hides migrations.** While the delegate is on, a holder can call the program without the app, for a valid migration of their own piggies. The vault's removal of the delegate is what stops migrations.

## Toolchain

| Tool | Version | Pinned in |
| --- | --- | --- |
| Rust | 1.95.0 | `rust-toolchain.toml` |
| Anchor CLI | 1.2.2 | `Anchor.toml`, and the crates in `programs/migration/Cargo.toml` |
| Agave (Solana CLI) | 4.1.2 | `Anchor.toml`, `Cargo.toml` |
| platform-tools | v1.57 | `Cargo.toml` |
| cargo-audit, cargo-deny | 0.23.0, 0.22.3 | `.github/workflows/ci.yml` |
| solana-verify | 0.5.2 | `.github/workflows/ci.yml` |

`jq` and `sha256sum` are needed by the scripts, and Docker by the [verified build](#verified-build).

## Build

```sh
anchor build --ignore-keys
```

It writes `target/deploy/migration.so` and `target/idl/migration.json`. The build also generates `target/deploy/migration-keypair.json`, a throwaway key that never matches the program's address: `--ignore-keys` skips the check that compares them. Never run `anchor keys sync`, which would write that throwaway into the program, or `anchor deploy`, which would deploy to it.

After a change of the interface, copy the IDL: `cp target/idl/migration.json idls/migration.json`. The tests fail until the committed IDL is the built one.

## Test

```sh
scripts/fetch-programs.sh   # once
cargo test                  # after a build
```

The suite runs in LiteSVM, in-process, against the last build: the tests never build the program themselves. [docs/tests.md](docs/tests.md) takes every row of the design's section 9 and names the tests that prove it.

```sh
cargo test -p migration --test integration migrate::a_migrations_compute -- --nocapture   # prints a migration's compute
cargo test -p migration --lib                                                            # the table's unit tests
```

### Fixtures

The tests run against mainnet's own programs and accounts, in `programs/migration/tests/fixtures`:

- **Programs:** Token Metadata, mpl-core and Squads v4. They are other projects', under the Metaplex NFT Open Source License and AGPL-3.0, so the repository doesn't commit them. `programs.json` pins each one's address and the SHA-256 of its build, `scripts/fetch-programs.sh` dumps each from mainnet and keeps it only if it is that build, and the tests refuse one that isn't.
- **Accounts:** Piggy Gang's collection, the multisig whose vault is the collection's root, and six piggies with their mints, metadata and master editions. Each piggy's token is in a wallet of the test's, and the multisig's two members are keys of the test's: nobody here can sign for the wallets on mainnet. Everything else is byte for byte what mainnet had.

`scripts/dump-fixtures.sh` reads all of it from mainnet again, pins the programs it found, and rewrites the fixtures' README. Rerun it when mpl-core ships an upgrade, which fails the fetch, or when the collection or its root changes. It only reads.

Both scripts take `MAINNET_RPC_URL`. The URL can carry an API key, so neither prints it: a failed call is named without its arguments, and the Solana CLI's own message comes with every URL taken out.

## CI

[`.github/workflows/ci.yml`](.github/workflows/ci.yml) runs on every pull request and on `main`:

| Job | What |
| --- | --- |
| `check` | The pins agree, fmt, clippy with warnings denied, `anchor build --ignore-keys`, and the LiteSVM suite: on Anchor's build, and again on the verifiable build. Then the devnet build and its tests, the same way |
| `table` | The table tool's own fmt, clippy and tests, and `check`: the bytes are the CSV's, for both clusters |
| `audit` | RustSec's advisories against both lockfiles |
| `licenses` | Every dependency's license against `deny.toml` |
| `verifiable`, `verifiable-devnet` | The Docker build for each cluster, and its hash |
| `secrets` | gitleaks over every commit, with the Solana key rules in `.gitleaks.toml` |

### Runners

CI runs on the organization's own [RunsOn](https://runs-on.com) runners: each job gets an EC2 instance of its own. A pull request from a fork, and a copy of the repository under another owner, get GitHub's runner. `check` starts with the organization's [runner policy](https://github.com/piggygang/.github/tree/main/actions/runner-policy), which fails a job that could get any other runner, and says how to go back to GitHub's runners in an outage. No CI job takes a secret, and none deploys or signs.

### Code scanning

[`.github/workflows/codeql.yml`](.github/workflows/codeql.yml) runs CodeQL on every pull request, on `main` and once a week, for the Rust code and the workflows, on the same runners as CI.

**GitHub's default setup has to stay off** (Settings, Advanced Security, CodeQL analysis), because it can't use those runners. While it is on, GitHub refuses what the workflow uploads, and its jobs fail with a message that says so. The organization's recommended security settings turn it on, so don't apply them here. To go back to it, switch it on, which disables the workflow, and delete `codeql.yml` once its first scan has passed for both languages.

## Verified build

```sh
solana-verify build --library-name migration --arch v3
solana-verify get-executable-hash target/deploy/migration.so
```

The build runs in the Docker image that `solana-verify` picks from `[workspace.metadata.cli]` in `Cargo.toml`, so anyone gets the same bytes from the same commit. They aren't the bytes of `anchor build`, which builds outside Docker. CI's `verifiable` job builds it on every pull request, prints the hash and uploads the program, and `check` runs the suite on it too. A deploy takes that build, and the program on a cluster is held to its hash:

```sh
solana-verify get-program-hash <program id> -u <cluster>
```

## Devnet

`anchor build --ignore-keys -- --features devnet` is the build for devnet: another address, a test collection, and a table of test piggies. `cargo test -p migration --features devnet` runs its tests. `scripts/deploy-devnet.sh` deploys it, and the `devnet` tool in `scripts/table` mints the test piggies, opens and closes migrations, migrates a pair and checks all of it. [docs/devnet.md](docs/devnet.md) has the addresses and the steps.

`target/deploy` has one build at a time, so run `anchor build --ignore-keys` again before mainnet's tests.

## Mainnet

`scripts/deploy-mainnet.sh` puts the reviewed build on mainnet and hands its upgrade authority to the Squads vault. It takes the reviewed commit and the reviewed build's hash, and stops unless the build has that hash, and again unless the program on mainnet has it before the hand-over. [docs/mainnet.md](docs/mainnet.md) has what has to be there first, and the steps.

## Program ID

The program's address is in one file, [`programs/migration/src/cluster.rs`](programs/migration/src/cluster.rs), with everything else that differs from one cluster to the next: the collection, the mint table and where the new piggies' metadata is.

**Mainnet's address there is a placeholder.** It is off the curve, so no key signs for it and nothing can be deployed to it by mistake. The tests load the build at that address, so they need no key.

Before the outside review freezes a commit, the mainnet program's own key takes its place: the review is of the build that is deployed, and the address is part of the build. Then:

1. Put the key's address in `declare_id!` in `cluster.rs`. The key itself stays out of the repository.
2. `anchor build --ignore-keys`, and copy the IDL.
3. Take out the test that holds the address to the placeholder, `interface::the_declared_address_has_no_key`, and its name in [docs/tests.md](docs/tests.md): that page names every test of the suite, and the suite fails on a name that no test has.

Anchor refuses every call to a build that runs at another address than its own, so a build for one cluster does nothing on another.

## Keys

No key ever enters the repository. `*-keypair.json` is gitignored as a backstop, CI scans every commit with gitleaks, and the same scan runs before a commit once the hook is on:

```sh
git config core.hooksPath .githooks   # once per clone; needs gitleaks
```

| Key | Needed for |
| --- | --- |
| The program's own key, one for each cluster | The first deploy to the cluster only. After that the address is permanent, and only the upgrade authority can change the program |
| A deployer's, on mainnet | The first deploy: it pays, and has the upgrade authority for the minutes until the script hands it to the vault |
| The upgrade authority | Every deploy but mainnet's first. It is the collection's root: on mainnet the Squads vault, from the day of the first deploy, and on devnet the test collection's key |

The program holds no key and asks for none: a migration is signed by its holder alone.

## Dependencies

- **Advisories.** `cargo audit --file <lockfile>`, from the root, for `Cargo.lock` and `scripts/table/Cargo.lock`. A vulnerability or unsound code fails CI. An advisory is ignored only in `.cargo/audit.toml`, with the reason it reaches nothing here.
- **Licenses.** `scripts/licenses.sh`. The repository is MIT. Every dependency is under a permissive license on `deny.toml`'s list, or has an exception there with its reason. A dependency under a copyleft license, a license of its own, or none, waits for a decision: never allow a license only to pass CI.
- **The Metaplex crates** are under the Metaplex NFT Open Source License 1.0, which asks for a copy of it with the source and the binary: [`LICENSES/LicenseRef-Metaplex-NFT-1.0.txt`](LICENSES/LicenseRef-Metaplex-NFT-1.0.txt). The program uses both crates unchanged.
- **One Solana SDK.** Anchor 1.2.2 is on the Solana 3 crates, and CI fails on a second `solana-program` in `Cargo.lock`.

## Layout

```text
programs/migration/
  src/lib.rs                    the program: it only dispatches
  src/instructions/migrate.rs   the accounts and the handler
  src/table.rs                  reading the mint table, and its unit tests
  src/cluster.rs                what differs per cluster: address, collection, table, metadata base
  src/error.rs, constants.rs    the errors, and the two seeds
  table/                        the mint table, a .csv and a .bin for each cluster
  tests/integration/            the LiteSVM suite, one binary
  tests/devnet/                 the devnet build's tests, another
  tests/fixtures/               mainnet's accounts, the pins of its programs, and devnet's collection
idls/migration.json             the IDL of record, and migration-devnet.json devnet's
scripts/table/                  the tool that builds and checks the table, and the one that sets devnet up
scripts/deploy-devnet.sh        the devnet deploy
scripts/deploy-mainnet.sh       the mainnet deploy, and the hand-over to the vault
scripts/*.sh                    fetch and dump the fixtures, the license check, the secret scan's test
docs/                           the design, the instruction, the table, devnet, mainnet, the tests
```

## Further reading

- [docs/design.md](docs/design.md): the approved design, with who can take the collection and the order of going live
- [docs/migrate.md](docs/migrate.md): the instruction as built
- [docs/table.md](docs/table.md): the mint table
- [docs/devnet.md](docs/devnet.md): the program on devnet, and how to set it up
- [docs/mainnet.md](docs/mainnet.md): the mainnet deploy, and who can change the program after it
- [docs/tests.md](docs/tests.md): what the tests prove
- [SECURITY.md](SECURITY.md): how to report a vulnerability

## License

[MIT](LICENSE). The Metaplex crates that the program is built with are under [their own license](LICENSES/LicenseRef-Metaplex-NFT-1.0.txt).
