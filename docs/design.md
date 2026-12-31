# Piggy migration program: design

Migrations run through a small on-chain program that becomes the Piggy Gang collection's update delegate. No server holds a key that can change the collection.

- **Status:** approved on 2026-12-29, and built in this repository since. Nothing is on mainnet, and nothing has been sent there. The work goes in this order: the build, a devnet deploy, an outside review, the mainnet deploy, and last the step that adds the delegate.
- **Date:** 2026-12-29
- **This copy:** the approved text. Only the references and the name changed: a step is named in plain words instead of by its ticket, the program and its instruction have the name they were given after the approval, and what the build has measured since is noted in brackets, with where to find it.

PSG is Piggy SOL Gang, the collection that is burned. Piggy Gang is the new collection.

## 1. The answer

- **One instruction, `migrate`.** It burns two Piggy SOL Gang (PSG) and creates one Piggy Gang, or does nothing. The program has no other instruction, no settings account and no admin.
- **No server key.** The program itself knows all 10,000 PSG mints and what each one becomes. It checks the rules, so nobody has to co-sign. The holder's signature is the only one.
- **The delegate is an address only the program can sign for.** The program uses it for one thing: creating the new piggy during a migration.
- **The Squads vault stays in charge.** It holds the collection's root and the program's upgrade authority. It opens migrations by adding the delegate and closes them by removing it.

This goes further than the option that was proposed first, where a server key could still have approved each migration. Putting the table in the program makes that key unnecessary.

## 2. Who can take the collection

| Attacker gets | App key as delegate (the plan before this design) | This design |
| --- | --- | --- |
| The app's server or its hosting variables | **The whole collection**: root, name, royalties, unlimited new piggies | Nothing on chain. They could still show holders a bad transaction, as with any hacked site |
| A Squads vault member's key | The whole collection | The whole collection: no change. One signature of two is enough today |
| A bug in the migration program | Not applicable | Possibly the collection, which is why the program is one instruction and gets an outside review (section 8) |

Metaplex can upgrade mpl-core itself, which is a risk in both columns. Token Metadata, which does the burns, can no longer be changed on mainnet.

## 3. The `migrate` instruction

**The caller passes:** the number of the piggy to burn, the number of the piggy to upgrade, a random nonce (section 5), and the accounts.

**It checks, before touching anything:**

| ID | Check |
| --- | --- |
| C1 | The holder signed |
| C2 | Both numbers are 1 to 10,000, and they differ |
| C3 | Each mint is the one the table lists under that number |
| C4 | The upgraded piggy has new art in the table |
| C5 | Each token account belongs to the holder, is for that mint and holds exactly 1 |
| C6 | The collection is Piggy Gang's address, fixed in the program |
| C7 | mpl-core, Token Metadata, SPL Token and the system program are the real ones |

C5 matters because Token Metadata's `BurnV1` also accepts some delegates. Without it, someone other than the owner might be able to migrate the owner's piggies.

**Then it does, in one transaction:**

1. `BurnV1` on the piggy to burn, with the holder's signature.
2. `BurnV1` on the piggy to upgrade, with the holder's signature.
3. `CreateV2` in the Piggy Gang collection. The holder pays and owns the result. The name is `#N`, and the address of its metadata is `https://assets.piggygang.net/piggy-gang/json/{art id}.json`. No plugins are passed.

If any step fails, all of it rolls back.

**What it never does:** call any other mpl-core instruction, accept a collection, name or metadata address from the caller, or pass a caller's instruction through.

These are the migration rules decided on 2026-12-21. One moves: "one pair per transaction" stays an app rule, because the program has no reason to care.

## 4. The table

The mint list is compiled into the program: 10,000 rows, one per PSG number, each a mint (32 bytes) and an art id (10 bytes). That is 420,000 bytes. The 79 piggies without new art have an empty art id, so they can only be the one that is burned.

The data, checked on mainnet on 2026-12-29:

- 10,000 unique mints, numbered 1 to 10,000 with no gaps or repeats.
- 9,921 have an art id. All are unique and exactly 10 bytes.
- 7,840 are live. For every one, the number in its on-chain name matches the table.
- 14 live piggies have no art, as the migration rules found.

**Why inside the program:** nobody can change it separately, it needs no loading step or admin instruction, and anyone who verifies the build verifies the table too. Changing a row takes a program upgrade signed by the vault.

**Cost:** 1.08 SOL of rent for the table at today's rate, plus the code's own share. The total stays under 3 SOL even if the code were as big as the raffles program. A deploy or upgrade needs the same amount again for a short time and returns it.

**It makes the mapping public.** Anyone could read which art each piggy becomes. The app's picker is already built to answer that for any wallet.

**Keeping it in step with the app:** the table is generated from the indexer's mint list and the app's mint map, and a test in each repository pins the same hash.

[Built: [table.md](table.md) has the table's sources, its hashes and how to check it.]

## 5. Addresses

- **Delegate:** derived from the program with the seed `"delegate"`.
- **New piggy:** derived from `"asset"`, the upgraded mint and the nonce. The program signs for it, so the holder signs alone.

**The nonce is needed.** If the new piggy's address were predictable, anyone could send it 0.00033 SOL and `create` would fail, blocking that piggy for good. Simulated on mainnet: it fails at the address that was sent SOL, and works at the next nonce's address. The app picks a random nonce each time.

A piggy can't be migrated twice with two nonces, because the first migration burns it.

## 6. Opening, closing and upgrading

| Action | How | Who |
| --- | --- | --- |
| Open migrations | Add the UpdateDelegate plugin naming the program's delegate address | Vault, one transaction |
| Close migrations | Remove the plugin. Every migration then fails and burns nothing | Vault, one transaction |
| Hide migrations in the app | The app's flag, as planned | A hosting setting |
| Fix the program or table | Upgrade the program | Vault |

**The app's flag is no longer the real switch.** While the delegate is on, a holder can call the program without the app. They can only make a valid migration of their own piggies, under the same rules. To really stop migrations, the vault removes the delegate.

There is no separate pause key. It would need a settings account and an admin instruction, and removing the delegate does the same job with no extra code.

The program stays upgradeable while migrations are open. Making it permanent wouldn't protect much, because the vault can take the collection anyway.

## 7. What the app does

The server route stays, but no longer signs anything:

1. Check the pair against the chain, so the holder gets a clear reason instead of a failed transaction.
2. Build the `migrate` transaction, with the PSG collection's metadata account for each piggy that is verified by then.
3. Simulate it and return it unsigned.

The wallet signs and sends. The route's checks are for good error messages. The program enforces the rules.

- **Size:** 772 bytes, or 804 once PSG are verified into their collection. The limit is 1,232. Both include a priority fee.
- **Compute:** the two burns and the create use 69,489 units on mainnet today. The program's own checks add to that, and the build measures the total. A transaction with one such instruction gets 200,000 by default.
- **Fee:** one signature instead of three.
- **Indexer:** its decoder already reads burns and Core creates made inside another program. The devnet run confirms it for this one.

[Built: [migrate.md](migrate.md), "Size and compute", has what the build measured: 772 and 804 bytes, and 90,336 units.]

## 8. Going live, in this order

The order is the safety rule: **the delegate comes last**. Until then the program has no power over the collection.

1. **Build** it with the raffles program's setup: Anchor 1.2.2, the same Metaplex crates, and tests that run against mainnet's own copies of Token Metadata, mpl-core and Squads.
2. **Devnet:** deploy, make it the test collection's delegate in place of the app key, and run the app's acceptance through the app.
3. **Outside review** of a frozen commit, with findings fixed. The raffles program already has this rule (decided 2026-12-11). Here a mistake could cost the whole collection, so the same rule applies.
4. **Mainnet deploy** with a fresh key. The code on chain must match the reviewed build's hash.
5. **Hand the upgrade authority to the vault** and read it back.
6. **Add the delegate:** the vault adds it. The script refuses unless steps 4 and 5 hold, then reads the delegate list back.
7. **The team's own migration first, then the app opens.** The collection's owner sends every mainnet transaction.

**The devnet build differs in one file:** program address, collection, mint table and metadata base. Devnet's test piggies come from a pool minted in advance, so they can be listed. A refill means rebuilding the devnet table. Each cluster has its own program address, so a devnet build put at the mainnet address refuses every call.

[Built: [devnet.md](devnet.md) has the devnet build, its test piggies and the steps. The metadata base is the same on both clusters. [mainnet.md](mainnet.md) has steps 4 and 5.]

## 9. What the tests must prove

| Attack or mistake | Expected |
| --- | --- |
| Burn something that isn't a PSG: Girl Gang, Pig Mud, a copy with the same name | Refused (C3) |
| A real mint under the wrong number | Refused (C3) |
| The same piggy in both roles | Refused (C2) |
| Upgrade one of the 79 without art | Refused (C4). Burning it works |
| Migrate someone else's piggies, including as an approved delegate | Refused (C1, C5) |
| Another collection, or a fake mpl-core or Token Metadata | Refused (C6, C7) |
| A piggy held in escrow, or in a frozen token account | Refused, nothing burned |
| `create` fails after both burns | Both piggies are still there |
| SOL sent to the new piggy's address first | That nonce fails, the next works |
| Delegate removed by the vault | Every migration fails, nothing burned |
| Any use of the program to change the collection's root, name or royalties | Impossible: the collection is byte-for-byte the same after a migration, except its two counters |
| PSG verified into its collection, and not yet verified | Both work |
| One of the 16 live PSG with no token standard set | Works |

[Built: [tests.md](tests.md) names the tests of each row.]

## 10. What was tested for the design

Simulated on mainnet on 2026-12-29, with nothing signed or sent. The delegate and new-piggy addresses came from a made-up program address.

| Simulation | Result |
| --- | --- |
| Two real PSG burned and one Piggy Gang created, authorized by the vault | Works |
| Vault adds the program-style address as delegate, and it alone authorizes a create | Works. Right name, metadata address, collection and owner |
| The same create without the delegate | Refused |
| 0.00033 SOL sent to the new address first | Fails; the next nonce works |
| A stranger, or an approved token delegate, burns the holder's piggy | Refused by Token Metadata too |

**Not proven yet:** the program's own calls, because there is no program. The first build task is to show that a 420,000-byte table compiles, loads and reads cheaply. If it doesn't, the fallback is a proof against a hash of the table, which needs more code and larger transactions.

[Built: it does. [table.md](table.md), "Does a table this size work", has the figures, and the tests run the program's own calls.]

**The rent refund in the app's README is out of date.** It says a holder ends a pair about 0.014 SOL ahead. Today it is about 0.0077 SOL, because each PSG's metadata account now holds less rent (the same on all 300 sampled). If both token accounts were opened at today's rent it is about 0.0051 SOL. The app should show the simulated figure for the pair, not a fixed one.

## 11. Options not taken

| Option | Why not |
| --- | --- |
| The program plus a server key that approves each migration | Leaves a key to guard, and adds nothing the table doesn't check |
| A proof against a hash of the list | More code on both sides. Two proofs are 896 bytes, too big for one transaction without extra accounts |
| Recognizing PSG by creator, symbol and update authority, as raffles does | Works today, but the collections' update authority is about to move, and the art mapping would still be needed |
| A settings account with an admin and a pause | More instructions to attack. The vault can already open and close migrations |
| Metaplex's Core Candy Machine | Its Token Metadata burn guard is described for one NFT, and there seems to be no way to give each burned piggy its own art |

## 12. What approving this decides

1. **No server key**, and holders can migrate without the app while the delegate is on.
2. **An outside review before the delegate is added.** This is the main cost in time and money. There is no quote yet.
3. **A repository of its own,** separate from raffles so neither review waits on the other. It starts private and goes public before mainnet, under the organization's rule that others must be able to verify such code.
