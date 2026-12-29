# CLAUDE.md

This file provides guidance to Claude Code (claude.ai/code) when working with code in this repository.

## Git rules

- **Commit, push and open a PR only when asked, and never tag, release or deploy.** `git commit`, `git push` of a feature branch and `gh pr create` wait until the user asks for them by name: "finish up" isn't asking. Never push to `main`. Never `git tag`, `gh release`, `solana program deploy`, or anything else that sends a transaction to devnet or mainnet. Reading chain state is fine (`scripts/dump-fixtures.sh`, `scripts/fetch-programs.sh` and the table tool's `chain` and `build` only read), and so is a local validator. Creating a branch is fine: use the tracker's suggested name (`feature/pig-NNN-<slug>`). When the work is done, run the gate CI runs (below) for any code change, then output a suggested commit message plus the exact paths to stage. Stage by path: never `git add -A` or `git add .`. A PR's title is its commit message, and its description follows `.github/pull_request_template.md`.
- **Commit messages**, suggested or made, are a single line in Conventional Commits form: lowercase imperative subject, optional scope, no trailing period, no body. Types are `feat`, `fix`, `docs`, `refactor`, `perf`, `test`, `chore`, `build` and `ci`. Scopes are `program`, `table`, `idl`, `tests` and `deps`. Example: `feat(program): refuse a token account that the holder can't close`. Never append ` (#N)`.
- **No AI attribution anywhere.** Never write `Co-Authored-By: Claude …`, "🤖 Generated with Claude Code" or anything similar, whether in commit messages, PR text or code comments.
- **No key ever enters the repo**, not even a devnet one, and not the program's own (README, "Keys").
- **No other project's program enters the repo either**: their licenses don't let the repo hand them on. A test loads one that `scripts/fetch-programs.sh` fetched, pinned in `programs/piggy-swap/tests/fixtures/programs.json`.
- **No ticket enters a document.** The repository goes public before mainnet and the tracker doesn't, so the README, `docs/`, this file and every other Markdown file say what the work is in plain words ("the devnet deploy", "the outside review"), never by a ticket's ID or a link into the tracker. A code comment may cite one. The `documents` tests read every Markdown file for them.
- **No link into a private repository.** Every file links only to this repository and the organization's public `.github`. The app and the indexer are named in plain words, without their paths. The `documents` tests read every file for a link into another repository of the organisation.

## PR reviews

- **Review comments get codebase fixes and replies.** Check each open thread against the current code and fix what still holds. Then write a reply for every thread: short, brief and straight to the point, saying what changed or why nothing did.
- **Replies to CodeRabbit start with `@coderabbitai`.**

## Commands

- `anchor build --ignore-keys`: builds `target/deploy/piggy_swap.so` and `target/idl/piggy_swap.json`. Always pass `--ignore-keys` (see Program ID below).
- `cp target/idl/piggy_swap.json idls/piggy_swap.json`: after a build that changed the interface, an account's doc comment included. `cargo test` fails until the committed IDL is the built one.
- `scripts/fetch-programs.sh`: Token Metadata, mpl-core and Squads v4 from mainnet, which the tests load and the repo doesn't commit. It keeps each only if it is the build that `programs.json` pins, and reads no cluster once they are all there, so run it before the first `cargo test`.
- `cargo test`: the LiteSVM suite against the last build, and the table's unit tests. Run a build first: the harness loads `target/deploy/piggy_swap.so`.
- `cargo fmt --all --check` and `cargo clippy --workspace --all-targets -- -D warnings`: the lint gates. Clippy doesn't need a build.
- `cargo test -p piggy-swap --test integration swap::a_swaps_compute -- --nocapture` prints what a swap's compute came to, and `swap::the_holder_signs_alone_and_every_lamport_is_accounted_for` what a pair's lamports did.
- In `scripts/table`, its own workspace: `cargo fmt --check`, `cargo clippy --locked --all-targets -- -D warnings`, `cargo test --locked`, and `cargo run --locked -- check`, which reads no network. `cargo run -- chain` and `cargo run -- build …` read mainnet and the indexer, so run them only when asked (docs/table.md).
- `cargo audit --file <lockfile>`, from the root, where `.cargo/audit.toml` is, for `Cargo.lock` and `scripts/table/Cargo.lock`. It fetches the advisory database, so it needs network access.
- `scripts/licenses.sh`: every dependency's license against `deny.toml`, on both workspaces. Needs `jq` and cargo-deny.
- `scripts/dump-fixtures.sh` refreshes the mainnet fixtures, programs and accounts, and pins the programs it dumped. It needs network access, so run it only when asked.
- `scripts/test-secret-scan.sh`: `.gitleaks.toml` still finds a Solana key in each form. Needs gitleaks.
- `solana-verify build --library-name piggy_swap --arch v3`: the verified build, in Docker. It writes `target/deploy/piggy_swap.so` over the Anchor build's.

The gate is fmt, clippy, `anchor build --ignore-keys`, `scripts/fetch-programs.sh` and `cargo test --workspace`, the four commands in `scripts/table`, `cargo audit` on the two lockfiles, and `scripts/licenses.sh`.

## Architecture

The repo is Rust. One Anchor 1.2.2 program, `programs/piggy-swap` (lib `piggy_swap`), with one instruction, `swap`. `lib.rs` only dispatches; the instruction lives in `src/instructions/swap.rs` with its `#[derive(Accounts)]` struct and `handle_swap`, and `instructions.rs` re-exports it (the `#[program]` macro needs the generated client modules at the crate root). The program keeps no account: no state, no settings, no admin, no event.

- **The design.** `docs/design.md` is the approved design, and the copy of record: what the program defends, the checks C1 to C7, the two addresses, how swaps open and close, and what the tests must prove. `docs/swap.md` is the instruction as built. A change of what the program checks or calls changes both, and the user decides it: never add an instruction, an account of the program's own, a second call to mpl-core, or a pass-through of a caller's accounts.
- **The instruction.**
  - Anchor checks the accounts: the holder's signature (C1), each token account (C5, as `constraint`s with the program's own errors), the collection's address (C6), the four programs and the sysvar (C7), and the seeds of the delegate and of the new piggy. The handler checks the numbers against the table, C2, C3 and C4, in that order. Everything is checked before the first call.
  - The calls are Token Metadata's `BurnV1`, once for each piggy, and mpl-core's `CreateV2`, built with the crates' `…Cpi::new`, which name every account: never the builders, whose missing account is a panic. `interface::the_program_calls_two_instructions_and_passes_nothing_on` reads the sources for it, so a new call fails there until the design has it.
  - The delegate signs only the create. Its seeds and the new piggy's are in `constants.rs`.
  - A piggy's metadata, edition and optional collection metadata are `UncheckedAccount`s that Token Metadata checks. A `/// CHECK:` comment is one line: Anchor drops that line from the IDL's docs and keeps a second one.
  - Spell a seed that comes from an argument as a method call: `nonce.to_le_bytes().as_ref()`. Anchor leaves an address out of the IDL when it can't read a seed, without a warning.
  - A new error goes at the end of `SwapError`. Clients match on the number, so never reorder or remove one, and `docs/swap.md` lists them.
- **The cluster file.** `src/cluster.rs` holds everything that differs from one cluster to the next and nothing else: `declare_id!`, the collection, the table and the metadata base. `lib.rs` re-exports the address for Anchor. A build for another cluster changes that file alone.
- **The table.** `programs/piggy-swap/table/mainnet.bin` is built into the program, and `mainnet.csv` is the same table for people. `src/table.rs` reads a row by its number and makes a new piggy's URI, and its unit tests pin the table's hash and the hash of the art each mint becomes, which the app pins too. `scripts/table` builds both files from their sources and holds them to each other and to mainnet. Never edit either file by hand: `docs/table.md` has how a table changes.
- **The IDL of record.** `idls/piggy_swap.json` is a committed copy of `target/idl/piggy_swap.json`, which the app builds the instruction from. `interface::the_idl_of_record_is_the_built_one` holds it to the build.
- **Program ID.** The address in `cluster.rs` is a placeholder that no key signs for, until the mainnet program's own key exists (README, "Program ID"). The tests load the build at `piggy_swap::ID`, so they never need a key. `target/deploy/piggy_swap-keypair.json` is a throwaway the build generates. Never run `anchor keys sync` (it rewrites the address to that throwaway) or `anchor deploy` (it deploys to it). `Anchor.toml` has no `[programs]` table, so the address is in one place.
- **One Solana SDK.** Anchor 1.2.2 is on the Solana 3 crates, and every dependency must resolve onto them. Token Metadata comes only through `anchor-spl`'s `metadata` feature (`anchor_spl::metadata::mpl_token_metadata`), since mpl-token-metadata 5.1.1 is Solana 2. mpl-core runs without its `anchor` features, which target Anchor 0.31/0.32. CI fails on a second `solana-program` in `Cargo.lock`.
- **Lints.** `[workspace.lints]` in `Cargo.toml` turns on Clippy's pedantic group, less four lints that don't fit an Anchor program, each allowed with its reason, and warns on `unwrap`/`expect`/`panic`, arithmetic that could overflow, indexing that could panic, a wildcard arm in a match on an enum, lossy `as` casts and float arithmetic. It denies `unsafe_code`. CI denies warnings. Return an `#[error_code]` error instead, `checked_*` or `saturating_*` on purpose, or `get`. The test code allows the pedantic group and those restriction lints: `src/lib.rs` with `cfg_attr(test, ...)`, and the integration test crate at its root.
- **Tests.** LiteSVM 0.16 (Agave 4.2 runtime), in-process. `tests/integration` is one binary: `main.rs` declares a module per area. Add areas as modules there, never as new top-level files in `tests/`, which would each link LiteSVM again.
  - `harness.rs` has `Test::new()`, mainnet as it is before swaps open: the build at its address, Token Metadata and mpl-core, mainnet's rent, and Piggy Gang's collection. `Test::open()` is the same once the vault has opened swaps. `Test::try_send` refuses a transaction over 1,232 bytes, which LiteSVM would take.
  - `squads.rs` is the collection's root: mainnet's multisig with two members of the test's, and a vault transaction as one transaction that a member alone signs. It is built by hand, because Squads' own crate is on an older Solana SDK. `core.rs` has the two instructions that open and close swaps.
  - `piggies.rs` has the fixtures' piggies. `mainnet_piggy` puts a piggy's mint, metadata and edition into the VM byte for byte, and its token into a wallet of the test's. `copy` mints a look-alike, and `verify_into` verifies a piggy into a certified collection.
  - `swap.rs` has `Pair`, a holder with two piggies once swaps are open. `Pair::refuse` sends a swap that has to fail and holds it to having changed nothing. A test of a refusal goes through it, or through `refuse_with` for the program's own errors, which also holds the program to having called nothing.
  - A swap's compute varies with the bumps of its two addresses, 1,500 units for each further try, and by a few dozen units with the token accounts' addresses. `swap::a_swaps_compute` takes the tries out before it compares.
  - The other programs' errors are named by their crates' enums (`MplTokenMetadataError`, `MplCoreError`), never by a bare number.
- **The documents are held to the code.** `docs/tests.md` takes every row of the design's section 9 and names its tests, and names every test of the suite: `documents::every_row_of_the_design_has_its_tests` fails until a new test is there. `documents::the_documents_have_the_measured_figures` holds the figures in `docs/swap.md` to the tests' constants, so change a figure and its constant together.
- **Fixtures.** `tests/fixtures/*.so` are Token Metadata and Squads v4 (both immutable on mainnet) and mpl-core, as mainnet runs them. None is committed: `.gitignore` keeps them out, `programs.json` pins each build, and `harness::load_program` holds each program a test loads to its pin. The accounts are committed, in the form `solana account --output json` writes. mpl-core is upgradeable: when the fetch fails because mainnet runs a new build, `scripts/dump-fixtures.sh` pins it, and the suite then says what the new build changed.
- **Licenses.** The repository is MIT: `LICENSE` at the root, and `license` in every manifest. The copyright line stays `Copyright (c) 2026 PiggyGang contributors`, whatever the year. `mpl-core` and `mpl-token-metadata` are under the Metaplex NFT Open Source License 1.0, whose copy is `LICENSES/LicenseRef-Metaplex-NFT-1.0.txt`, byte for byte. Never copy Metaplex code into the repository, or modify it. A new dependency under a copyleft license, a license of its own, or none, waits for the user's decision.
- **CI's runners.** Every job runs on GitHub's `ubuntu-24.04`: the repository isn't on the organization's approved list for its own runners (README, "Runners"). A new job sets `timeout-minutes`. Never name a secret in a workflow, or run one on `pull_request_target` or `workflow_run`. Keep the names `check` and `verifiable`: branch protection is meant to require them.
- **Verified builds.** The CI `verifiable` job builds `solana-verify build --library-name piggy_swap --arch v3`, which is what a deploy takes. Its bytes aren't those of `anchor build`, so `check` waits for it and runs the suite a second time on it: keep that step. solana-verify picks its image from `[workspace.metadata.cli] solana`; `cargo build-sbf` reads `[workspace.metadata.solana] tools-version` on every build path.

## Pins

CI checks that the Anchor and Solana pins agree; keeping platform-tools and Rust in step is on you. When bumping Anchor, change all of these together:

- `anchor_version` in `Anchor.toml`, the exact `anchor-lang`/`anchor-spl` versions in `programs/piggy-swap/Cargo.toml` and `ANCHOR_VERSION` in `ci.yml`, with `Cargo.lock`.
- If the release notes recommend a new Solana version: `solana_version` in `Anchor.toml`, `[workspace.metadata.cli] solana` in `Cargo.toml` and `SOLANA_VERSION` in `ci.yml`.
- If Anchor's default platform-tools change: `[workspace.metadata.solana] tools-version` in `Cargo.toml`, plus `rust-toolchain.toml` to that platform-tools release's Rust, and LiteSVM to the newest release that builds on it.

`scripts/table` pins `mpl-token-metadata` to the version that anchor-spl brings, so the tool reads a mint's metadata with the same crate as the tests.
