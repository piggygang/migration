# What the tests prove

Every row of the [design](design.md)'s section 9, in its order, with the tests that show what the program does in it. Then the tests that go beyond those rows. The `documents` tests hold this page to the design and to the suite: every row is here, every test named here exists, and every test of the suite is named here.

The tests run in LiteSVM, in-process, against the build of this repository and against mainnet's own Token Metadata, mpl-core and Squads v4, pinned by their hashes ([README](../README.md#fixtures)). The collection, the multisig whose vault is its root, and the piggies are mainnet's accounts, read on 2026-12-29: each piggy's mint, metadata and master edition byte for byte, with its token in a wallet of the test's. The multisig is mainnet's but for its two members, which are keys of the test's.

A test is named by its module and its function, and is in `programs/migration/tests/integration/<module>.rs`. The `devnet` tests are in `programs/migration/tests/devnet`, and run against the devnet build. A refusal is held to having changed nothing: both piggies, the collection, the new piggy's address and the holder's balance are compared before and after.

## 1. The design's rows

### Burn something that isn't a PSG: Girl Gang, Pig Mud, a copy with the same name

Refused (C3): `WrongMint`, in either role, under its own number and under a real piggy's.

- `refusals::a_girl_gang_piggy_is_refused`
- `refusals::a_pig_mud_is_refused`
- `refusals::a_copy_with_a_piggys_name_is_refused`

### A real mint under the wrong number

Refused (C3): `WrongMint`.

- `refusals::a_real_mint_under_the_wrong_number_is_refused`

### The same piggy in both roles

Refused (C2): `SamePiggy` for one number twice. One piggy's token account twice is refused before that, by Anchor's check that no account an instruction writes comes twice.

- `refusals::the_same_piggy_in_both_roles_is_refused`
- `refusals::a_number_outside_the_table_is_refused`

### Upgrade one of the 79 without art

Refused (C4): `NoArt`. Burning it works.

- `refusals::a_piggy_without_new_art_cannot_be_upgraded`
- `migrate::a_piggy_without_new_art_can_be_the_one_burned`

### Migrate someone else's piggies, including as an approved delegate

Refused (C1, C5): `AccountNotSigner` without the holder's signature, `NotTheHolders` for whoever signs in the holder's place.

- `refusals::the_holder_has_to_sign`
- `refusals::a_stranger_cannot_migrate_a_holders_piggies`
- `refusals::an_approved_delegate_cannot_migrate_a_holders_piggies`
- `refusals::a_holder_without_the_piggies_is_refused`

### Another collection, or a fake mpl-core or Token Metadata

Refused (C6, C7): `WrongCollection`, also for a collection that names the program's delegate, and `InvalidProgramId` for a copy of the real program at another address.

- `refusals::another_collection_is_refused`
- `refusals::a_fake_program_is_refused`
- `refusals::another_sysvar_is_refused`

### A piggy held in escrow, or in a frozen token account

Refused, nothing burned: `NotTheHolders` for the escrow's token account, and the Token program's `AccountFrozen` for a frozen one, which undoes the other piggy's burn.

- `refusals::a_piggy_in_escrow_is_refused`
- `refusals::a_piggy_in_a_frozen_token_account_is_refused`
- `refusals::a_token_account_that_its_holder_cannot_close_is_refused`

### `create` fails after both burns

Both piggies are still there: the failed transaction's log shows both burns, and every account is what it was.

- `opening::a_create_that_fails_undoes_both_burns`
- `opening::before_migrations_open_a_migration_burns_nothing`

### SOL sent to the new piggy's address first

That nonce fails, the next works.

- `opening::lamports_at_the_new_piggys_address_block_that_nonce_alone`
- `migrate::the_nonce_decides_the_new_piggys_address`

### Delegate removed by the vault

Every migration fails, nothing burned. The vault opens and closes migrations through Squads, as on mainnet, and a close leaves the collection byte for byte what it was before migrations opened.

- `opening::the_vault_closes_migrations_and_every_migration_fails`
- `opening::the_vault_opens_migrations_with_one_transaction`
- `opening::only_the_root_opens_migrations`

### Any use of the program to change the collection's root, name or royalties

Impossible: the collection is byte-for-byte the same after a migration, except its two counters. The program has one instruction, calls two instructions of other programs, and signs for its delegate in one of them.

- `migrate::a_migration_changes_only_the_collections_two_counters`
- `interface::the_program_has_one_instruction_and_keeps_no_account`
- `interface::any_other_instruction_is_unknown`
- `interface::the_program_calls_two_instructions_and_passes_nothing_on`
- `refusals::the_program_signs_for_its_own_two_addresses_only`
- `opening::the_root_stays_in_charge_while_migrations_are_open`

### PSG verified into its collection, and not yet verified

Both work, and a pair of one of each.

- `migrate::verified_and_unverified_piggies_migrate`
- `migrate::a_verified_piggy_needs_its_collections_metadata`
- `migrate::the_collections_metadata_is_ignored_for_an_unverified_piggy`

### One of the 16 live PSG with no token standard set

Works, in either role.

- `migrate::a_piggy_without_a_token_standard_migrates_in_either_role`

## 2. Beyond the rows

| What | Tests |
| --- | --- |
| A migration: what it burns and what it creates | `migrate::a_migration_burns_two_piggies_and_creates_one`, `migrate::the_new_piggy_is_the_upgraded_one` |
| The holder signs alone, and every lamport is accounted for | `migrate::the_holder_signs_alone_and_every_lamport_is_accounted_for` |
| Size and compute ([migrate.md](migrate.md), section 8) | `migrate::a_migration_fits_a_transaction`, `migrate::a_migrations_compute` |
| A piggy migrates once | `migrate::a_piggy_migrates_once` |
| Any token account of the holder's | `migrate::a_piggy_in_another_token_account_of_the_holders_migrates` |
| C5: a token account for another mint, and what is no token account | `refusals::a_token_account_for_another_mint_is_refused`, `refusals::an_account_that_is_no_token_account_is_refused` |
| What the program leaves to Token Metadata | `refusals::token_metadata_holds_the_metadata_and_the_edition_to_the_mint` |
| The interface is the IDL of record | `interface::the_idl_of_record_is_the_built_one` |
| A build runs at its own address alone | `interface::a_build_at_another_address_refuses_every_call`, `interface::the_declared_address_has_no_key` |
| The build has the table | `interface::the_build_has_the_table` |
| The scripts that read mainnet never print the RPC URL, which can carry an API key | `scripts::dump_fixtures_never_prints_the_rpc_url`, `scripts::fetch_programs_never_prints_the_rpc_url` |
| The mainnet deploy: the reviewed build and no other, then the vault in charge ([mainnet.md](mainnet.md)) | `deploy::the_reviewed_build_ends_up_with_the_vault`, `deploy::a_deploy_that_isnt_the_reviewed_one_sends_nothing`, `deploy::another_build_on_mainnet_is_never_handed_over`, `deploy::another_run_never_changes_what_is_deployed` |
| A mainnet deploy that stopped goes on, and never prints the RPC URL | `deploy::a_stopped_deploy_goes_on_and_never_prints_the_rpc_url` |
| The vault that gets the program is the root of the collection | `deploy::the_vault_that_gets_the_program_is_the_collections_root` |
| The documents are held to the code | `documents::every_row_of_the_design_has_its_tests`, `documents::the_documents_have_the_measured_figures`, `documents::no_document_names_a_ticket_or_a_private_repository` |

The table itself has unit tests in `programs/migration/src/table.rs`: its pinned hash, the pinned hash of the art each mint becomes, every mint and art once, and the rows at both ends ([table.md](table.md)).

## 3. The devnet build

[devnet.md](devnet.md) has what differs. The two builds share everything but `src/cluster.rs`, so these tests hold what is devnet's own, with the instructions that the `devnet` tool sends.

| What | Tests |
| --- | --- |
| The build has devnet's address, collection and table, and the tool has the same | `devnet::the_tool_and_the_build_agree`, `devnet::the_devnet_build_has_devnets_table`, `devnet::the_devnet_idl_of_record_is_the_built_one` |
| Put at the mainnet address, it refuses every call | `devnet::the_devnet_build_refuses_every_call_at_mainnets_address` |
| The root alone mints the test piggies, which are like mainnet's | `devnet::the_root_alone_mints_every_test_piggy`, `devnet::a_test_piggy_is_like_mainnets_of_its_number` |
| Opening takes the app's old key off the collection, which then can't create | `devnet::opening_takes_the_apps_key_off_the_collection` |
| A holder alone migrates two test piggies | `devnet::a_holder_alone_migrates_two_test_piggies` |
| Migrations close, and open again | `devnet::migrations_close_and_open_again` |
| Nothing but a test piggy migrates | `devnet::a_mainnet_piggy_is_refused`, `devnet::a_number_without_a_test_piggy_is_refused` |
| The page has the addresses and the figures | `devnet::the_devnet_page_has_the_addresses_and_the_figures` |
