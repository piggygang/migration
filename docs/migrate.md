# The `migrate` instruction

The program's one instruction, as it is built. The [design](design.md) says why it is this way, [`idls/migration.json`](../idls/migration.json) is the interface a client reads, and [tests.md](tests.md) names the tests.

## 1. What it does

`migrate` burns two of the holder's Piggy SOL Gang and creates one Piggy Gang, in one transaction: all of it, or nothing.

- **The piggy to burn** goes, and the new piggy has nothing of it. It needs no new art.
- **The piggy to upgrade** is burned too. The new piggy gets its number as its name, `#N`, and its new art.
- **The new piggy** is a Core asset in Piggy Gang's collection, which the holder owns. It has no plugin of its own.

The program keeps no account. It has no settings, no admin and no second instruction.

## 2. Arguments

| Argument | Type | What |
| --- | --- | --- |
| `burn_number` | `u16` | The number of the piggy to burn, 1 to 10,000 |
| `upgrade_number` | `u16` | The number of the piggy to upgrade, 1 to 10,000 |
| `nonce` | `u64` | Picks the new piggy's address (section 6). A caller draws it at random |

A piggy's number is the one in its on-chain name, `#N`. The [mint table](table.md) has the mint of every number.

## 3. Accounts

In this order. The holder is the only signer.

| Account | Written | What | Held to |
| --- | --- | --- | --- |
| `holder` | yes | Signs, pays for the new piggy and owns it, and gets the rent of what the burns close | Its signature (C1) |
| `burn_mint` | yes | The mint of the piggy to burn | The table's row for `burn_number` (C3) |
| `burn_token` | yes | The token account that holds it | The holder's, for that mint, with one token (C5) |
| `burn_metadata` | yes | Its metadata | Token Metadata, which holds it to the mint |
| `burn_edition` | yes | Its master edition | Token Metadata, which holds it to the mint |
| `burn_collection_metadata` | yes | Optional: the metadata of the collection that the piggy is verified into | Token Metadata, which holds it to the piggy's metadata |
| `upgrade_mint` | yes | The mint of the piggy to upgrade | The table's row for `upgrade_number` (C3) |
| `upgrade_token` | yes | The token account that holds it | The holder's, for that mint, with one token (C5) |
| `upgrade_metadata` | yes | Its metadata | Token Metadata |
| `upgrade_edition` | yes | Its master edition | Token Metadata |
| `upgrade_collection_metadata` | yes | Optional, as for the piggy to burn | Token Metadata |
| `collection` | yes | Piggy Gang's Core collection | The address the program is built with (C6) |
| `delegate` | no | The collection's update delegate while migrations are open | The program's address for the seed `delegate` |
| `asset` | yes | The new piggy's address | The program's address for `asset`, the upgraded piggy's mint and the nonce |
| `mpl_core_program` | no | Metaplex Core | Its address (C7) |
| `token_metadata_program` | no | Token Metadata | Its address (C7) |
| `token_program` | no | SPL Token | Its address (C7) |
| `system_program` | no | The system program | Its address (C7) |
| `sysvar_instructions` | no | The Instructions sysvar, which Token Metadata's burn takes | Its address |

An optional account that isn't passed is the program's own address in its place, as Anchor has it.

**The token account** is any account of the holder's that holds the piggy. The app names the associated one, and the program doesn't ask for it.

**The collection's metadata** is for a piggy that is verified into a certified collection. Token Metadata refuses to burn such a piggy without it, and counts the collection down with it. For a piggy that isn't verified, Token Metadata ignores the account and counts nothing. So once the collection exists, a client can pass its metadata for both piggies, whichever of them is verified by then.

## 4. Checks

Every check comes before anything is burned. Anchor runs its own first, on the accounts, and the handler then checks the numbers against the table.

| ID | Check | Where | Refused with |
| --- | --- | --- | --- |
| C1 | The holder signed | Anchor | `AccountNotSigner` (3010) |
| C5 | Each token account is the Token program's, the holder's, for its mint, and holds exactly 1 | Anchor | `AccountOwnedByWrongProgram` (3007) or `AccountNotInitialized` (3012), then `NotTheHolders`, `TokenOfAnotherMint`, `NotOneToken` |
| C6 | The collection is Piggy Gang's | Anchor | `WrongCollection` |
| C7 | mpl-core, Token Metadata, SPL Token and the system program are the real ones, and the sysvar is the Instructions sysvar | Anchor | `InvalidProgramId` (3008), and `ConstraintAddress` (2012) for the sysvar |
| | The delegate and the new piggy are at the program's own addresses | Anchor | `ConstraintSeeds` (2006) |
| | No token account is passed twice | Anchor | `ConstraintDuplicateMutableAccount` (2040) |
| C2 | Both numbers are 1 to 10,000, and they differ | Handler | `NumberOutOfRange`, `SamePiggy` |
| C3 | Each mint is the one the table lists under its number | Handler | `WrongMint` |
| C4 | The piggy to upgrade has new art | Handler | `NoArt` |

A migration that fails several checks at once is refused with the first that Anchor or the handler reaches. A client shouldn't count on which that is.

**One piggy in both roles** is refused three ways. Its token account twice is Anchor's duplicate check. Its number twice is `SamePiggy`. Two numbers for its mint is `WrongMint`, because the table has every mint once.

**What the program leaves to the programs it calls:**

- Token Metadata holds each piggy's metadata and edition to the mint, and refuses another piggy's.
- The Token program refuses to burn from a frozen token account, and to close one whose holder named somebody else to close it.
- mpl-core refuses the create unless the collection names the program's delegate, and the system program refuses it at an address that holds lamports.

Each of those fails the whole transaction, so nothing is burned.

## 5. What it calls

In this order, and nothing else:

1. Token Metadata's `BurnV1` for the piggy to burn, with the holder's signature.
2. Token Metadata's `BurnV1` for the piggy to upgrade, with the holder's signature.
3. mpl-core's `CreateV2`, signed by the program for the delegate and for the new piggy's address: the collection, the holder as payer and owner, the name `#N`, the metadata address, and no plugins.

The metadata address is `https://assets.piggygang.net/piggy-gang/json/`, the piggy's art id in lowercase hex, and `.json`.

**What it never does:** call any other instruction of mpl-core or of any program, take a collection, a name or a metadata address from the caller, or pass on an account that isn't in section 3. The delegate signs in the third call alone.

## 6. Addresses

| Address | Seeds, under the program |
| --- | --- |
| Delegate | `"delegate"` |
| New piggy | `"asset"`, the upgraded piggy's mint, the nonce as 8 little-endian bytes |

The program signs for both, so neither needs a key and the holder signs alone.

**Why a nonce.** mpl-core creates the asset with the system program, which refuses an address that holds lamports. Anyone can send lamports to an address, so an address that anyone could work out in advance could be blocked for good. With the nonce, a blocked address costs the holder one failed try: the next nonce is another address.

A piggy can't be migrated twice under two nonces, because the first migration burns it.

## 7. Errors

The program's own, numbered from 6000. Clients match on the number, so a new error goes at the end.

| Number | Error | Check |
| --- | --- | --- |
| 6000 | `NumberOutOfRange` | C2 |
| 6001 | `SamePiggy` | C2 |
| 6002 | `WrongMint` | C3 |
| 6003 | `NoArt` | C4 |
| 6004 | `NotTheHolders` | C5 |
| 6005 | `TokenOfAnotherMint` | C5 |
| 6006 | `NotOneToken` | C5 |
| 6007 | `WrongCollection` | C6 |

Anchor's errors are in section 4. The errors of the programs it calls keep their own numbers: Token Metadata's `MissingCollectionMetadata` (103) and `NotAMemberOfCollection` (104), the Token program's `AccountFrozen` (17), mpl-core's `NoApprovals` (26) while the collection doesn't name the delegate, and the system program's `AccountAlreadyInUse` (0) at an address that holds lamports.

## 8. Size and compute

Measured by the tests, against mainnet's own Token Metadata and mpl-core.

| | |
| --- | --- |
| A migration's transaction, with a compute limit and a priority fee | 772 bytes |
| The same with the collection's metadata, for one piggy or both | 804 bytes |
| The most a cluster takes | 1,232 bytes |
| A migration's compute, with each of its two addresses found at the first try | 90,336 units |
| Each further try of an address | 1,500 units |
| What a transaction with one such instruction gets without asking | 200,000 units |

**Compute.** Each burn uses 28,025 units and the create 13,830. The rest is the program's own: reading 19 accounts, finding its two addresses, and the three calls. Finding an address tries the bump 255 first, and half of all addresses need a further try at 1,500 units each. A migration that needed twenty further tries would still use under 125,000 units. The figure also moves by a few dozen units with the addresses of the two token accounts, which Anchor compares.

**Lamports.** The holder gets the rent of the six accounts that the burns close, and pays for the new piggy and the fee. On mainnet's rent of 2026-12-29:

| | Lamports |
| --- | --- |
| A piggy's metadata, as mainnet holds it | 1,892,625 |
| A piggy's master edition | 1,030,080 |
| A token account opened at that day's rent | 754,475 |
| A token account opened before the rent fell | 2,039,280 |
| The new piggy `#1`, 147 bytes: its rent, and Metaplex's fee of 1,500,000 for a Core asset | 2,208,125 |
| The transaction's fee, without a priority fee | 5,000 |

A pair leaves the holder 5,141,235 lamports ahead with token accounts at that day's rent, and 7,710,845 with two that were opened before the rent fell: about 0.0051 and 0.0077 SOL. The app shows the simulated figure, not a fixed one.

## 9. Opening and closing

Both are the collection's root's, which is a Squads vault, and neither is an instruction of this program.

| | The vault's instruction to mpl-core | What it changes |
| --- | --- | --- |
| Open | `AddCollectionPluginV1`: the UpdateDelegate plugin, with the program's delegate address as its one additional delegate | The collection grows by 47 bytes, whose rent the payer adds: 121,025 lamports |
| Close | `RemoveCollectionPluginV1` for the UpdateDelegate plugin | The collection is byte for byte what it was before, and the payer gets that rent back |

The plugin's own authority stays with the root, so the delegate can't name another. The vault holds no lamports, so the member that sends the vault's transaction pays. As one transaction of the multisig, with its proposal, the opening is 688 bytes and about 82,000 units.

**Before migrations are open, and after they are closed,** a migration gets as far as the create, which mpl-core refuses with `NoApprovals`. Both burns are undone.

**A read after opening** has to find exactly one delegate, the program's address. A plugin that came out with an empty list would leave migrations closed without an error.
