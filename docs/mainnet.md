# Mainnet

How the program gets to mainnet, and who can change it from then on ([design](design.md), section 8, steps 4 and 5). It gets there before it has any power: the vault makes it the collection's delegate later, and only once all of this holds.

**Nothing is on mainnet yet.** The program waits for its outside review.

## 1. The addresses

| | |
| --- | --- |
| Program | [A placeholder](../README.md#program-id) until the mainnet program's own key exists |
| The program's delegate address | Follows from the program's |
| The upgrade authority, from the hand-over on | `5TGLde2XyVtvhhYCMmPtW9hno19teP9a6p9PKFSTqM92`, the Squads vault that is the root of Piggy Gang's collection |

Whoever can upgrade the program could have it sign for the delegate, and so take the collection once it is the delegate. That is why the upgrade authority is the vault, which has the collection anyway.

## 2. What has to be there first

1. **The program's own key**, and its address in `cluster.rs` in place of the placeholder ([README](../README.md#program-id)). The review is of a build that has it.
2. **The outside review**, with its findings fixed. It ends with two things, which the deploy takes: the reviewed commit, and the hash of its [verified build](../README.md#verified-build).
3. **That commit on the `main` of this repository, which is public**, so that anyone can build it. A squash merge makes a new commit: the reviewed one has to be the one on `main`.
4. **Two keys**, as `solana-keygen` files outside the repository. The script looks for them in `~/.config/solana/piggygang`:

   | File | Key |
   | --- | --- |
   | `migration-program-mainnet.json` | The program's own, for the first deploy only |
   | `migration-deployer-mainnet.json` | The deployer's, which signs and pays, and has the upgrade authority until the hand-over |

5. **About 1.6 SOL on the deployer:** 1.5 for the program's rent, and the rest for fees, most of which the CLI only asks to see and doesn't spend. A dry run says what the build needs that day.
6. **An RPC node** in `MAINNET_RPC_URL`. The public one, which the script uses without it, limits a deploy's rate. The script never prints the URL, which can carry an API key.

## 3. The deploy

```sh
scripts/deploy-mainnet.sh --commit <reviewed commit> --hash <reviewed hash> --dry-run
scripts/deploy-mainnet.sh --commit <reviewed commit> --hash <reviewed hash>
```

The dry run builds and runs every check, and sends nothing. The other one goes on:

1. It builds the commit in Docker, and stops unless the build has the reviewed hash.
2. It deploys that build at the program's own address.
3. It reads the program's hash back from mainnet, and stops unless that is the reviewed one.
4. It hands the upgrade authority to the vault. Nobody but the vault can undo this.
5. It reads the authority and the hash back, and prints the addresses, the commit and the hash.

**If it stops,** run it again with the same arguments: it goes on where it stopped. Only a deploy that stops halfway starts over. It leaves its buffer with the rent in it, so get that back first:

```sh
solana program close --buffers --url "$MAINNET_RPC_URL" --keypair ~/.config/solana/piggygang/migration-deployer-mainnet.json
```

**If mainnet has another hash,** the program stays with the deployer, and the script never hands it over.

## 4. After the deploy

- Run the script once more with the same arguments. It finds the vault in charge, holds the program to the reviewed hash again, and sends nothing.
- Put the program's address, its delegate address, the commit and the hash into section 1, and the program's address into the README.
- Anyone can hold mainnet to this repository, without a key:

  ```sh
  git checkout <reviewed commit>
  solana-verify build --library-name migration --arch v3
  solana-verify get-executable-hash target/deploy/migration.so
  solana-verify get-program-hash <program> -u https://api.mainnet-beta.solana.com
  solana program show <program> -u https://api.mainnet-beta.solana.com --buffer-authority 5TGLde2XyVtvhhYCMmPtW9hno19teP9a6p9PKFSTqM92
  ```

  The two hashes are the same, and the last command's `Authority` is the vault. Its `--buffer-authority` changes nothing in the answer: without it, the CLI wants a keypair on the machine even to read.

- The deployer's key and the program's have no power left. An upgrade is a transaction of the vault's, which this script doesn't make.
- Migrations stay closed until the vault names the program's delegate address on the collection ([README](../README.md#opening-and-closing-migrations)).
