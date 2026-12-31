#!/usr/bin/env bash
# Puts the reviewed build of the program on mainnet, and hands its upgrade
# authority to the Squads vault (docs/mainnet.md).
#
#   scripts/deploy-mainnet.sh --commit <commit> --hash <hash> [--dry-run]
#
#   --commit   the reviewed commit, in full
#   --hash     the hash of the reviewed build, as solana-verify prints it
#   --dry-run  build and run every check, send nothing
#
# It sends two things, the deploy and the hand-over, and each only once what
# comes before it holds: the build has the reviewed hash before the deploy,
# and the program on mainnet has it before the hand-over, which nobody but the
# vault can undo. A run that stopped goes on where it stopped when it is run
# again with the same arguments, and once the vault has the program a run only
# reads.
#
# It builds the commit as the public repository has it, whatever is checked
# out, in a directory of the run's own under target.
#
# Keys stay outside the repository (README, "Keys"). Override the defaults
# with:
#   MIGRATION_MAINNET_DEPLOYER  the key that pays, and is the upgrade
#                               authority until the hand-over
#                               (~/.config/solana/piggygang/migration-deployer-mainnet.json)
#   MIGRATION_PROGRAM_KEYPAIR   the program's own key, read only by the deploy
#                               (~/.config/solana/piggygang/migration-program-mainnet.json)
#   MAINNET_RPC_URL             a mainnet RPC (https://api.mainnet-beta.solana.com,
#                               which rate-limits a deploy)
#   COMPUTE_UNIT_PRICE          the priority fee, in micro-lamports for each
#                               compute unit (50000)
#   RETRY_SECONDS               what a read of the chain waits before the next (2)
#
# The RPC URL can carry an API key, so nothing here prints it.
set -euo pipefail

cd "$(dirname "$0")/.."

die() {
  echo "error: $*" >&2
  exit 1
}

commit='' reviewed_hash='' dry_run=false
while (($#)); do
  case $1 in
    --commit | --hash)
      (($# > 1)) || die "$1 takes a value"
      if [[ $1 == --commit ]]; then commit=$2; else reviewed_hash=$2; fi
      shift
      ;;
    --dry-run) dry_run=true ;;
    -h | --help)
      awk 'NR > 1 && /^#/ { sub(/^# ?/, ""); print; next } NR > 1 { exit }' "$0"
      exit 0
      ;;
    *) die "unknown argument: $1 (see --help)" ;;
  esac
  shift
done
[[ $commit =~ ^[0-9a-f]{40}$ ]] || die "--commit takes the reviewed commit, all 40 digits of it"
[[ $reviewed_hash =~ ^[0-9a-f]{64}$ ]] || die "--hash takes the reviewed build's hash, 64 digits"

# The Squads vault, which is the root of Piggy Gang's collection.
vault=5TGLde2XyVtvhhYCMmPtW9hno19teP9a6p9PKFSTqM92
repository=https://github.com/piggygang/migration
collection_fixture=programs/migration/tests/fixtures/piggy_gang_collection.json

keys=$HOME/.config/solana/piggygang
deployer=${MIGRATION_MAINNET_DEPLOYER:-$keys/migration-deployer-mainnet.json}
program_keypair=${MIGRATION_PROGRAM_KEYPAIR:-$keys/migration-program-mainnet.json}
rpc_url=${MAINNET_RPC_URL:-https://api.mainnet-beta.solana.com}
# A key in the URL never crosses the network in the clear, and this is before
# the first request.
local_url='^http://(localhost|127\.0\.0\.1)(:[0-9]+)?/?$'
[[ $rpc_url =~ ^https:// || $rpc_url =~ $local_url ]] ||
  die "MAINNET_RPC_URL has to be https, or http to this machine"
compute_unit_price=${COMPUTE_UNIT_PRICE:-50000}
[[ $compute_unit_price =~ ^(0|[1-9][0-9]*)$ ]] || die "COMPUTE_UNIT_PRICE is a whole number"
retry_seconds=${RETRY_SECONDS:-2}
mainnet_genesis_hash=5eykt4UsFv8P8NJdTREpY1vzqKqZKvdpKuc147dw2N9d
devnet_genesis_hash=EtWTRABZaYq6iMfeYKouRu166VU2xqa1wcaWoxPkrZBG

for tool in docker git jq solana solana-keygen solana-verify; do
  command -v "$tool" >/dev/null || die "$tool is not on PATH (README, \"Toolchain\")"
done

# Runs a command that is given the RPC URL. The Solana CLI and solana-verify
# name the whole URL in some of their errors: their messages are printed with
# every URL taken out, and what they write to stdout is the caller's.
scratch=$(mktemp -d)
errors=$scratch/errors
message=$scratch/message
build=
# On Linux, what Docker built is root's and stays.
trap 'rm -rf "$scratch" ${build:+"$build"} 2>/dev/null || true' EXIT
rpc() {
  local status=0
  "$@" 2>"$errors" || status=$?
  sed -E 's#[[:alpha:]][[:alnum:]+.-]*://[^[:space:]]*#<url>#g' "$errors" >&2
  return "$status"
}

pinned=$(sed -n 's/^solana_version = "\(.*\)"$/\1/p' Anchor.toml)
installed=$(solana --version | awk '{ print $2 }')
[[ $installed == "$pinned" ]] ||
  die "solana $installed is on PATH, and Anchor.toml pins $pinned"

# Mainnet, or a validator on this machine to rehearse on.
genesis=$(rpc solana genesis-hash --url "$rpc_url") || die "the RPC node doesn't answer"
case $genesis in
  "$mainnet_genesis_hash") cluster=mainnet ;;
  "$devnet_genesis_hash") die "the RPC node serves devnet" ;;
  *)
    [[ $rpc_url =~ $local_url ]] ||
      die "the RPC node doesn't serve mainnet"
    cluster="a validator on this machine"
    ;;
esac

# The repository that has the commit.
source=.
if [[ $cluster == mainnet ]]; then
  # Anyone has to be able to build what mainnet runs, so the commit is on the
  # public repository's main, and is built as that has it. It is read into a
  # repository of its own, without this machine's credentials and git
  # settings, or this checkout's: those could lead to a private repository or
  # to a mirror.
  source=$scratch/public
  anonymous_git() {
    env -i PATH="$PATH" HOME="$scratch" GIT_CONFIG_NOSYSTEM=1 GIT_TERMINAL_PROMPT=0 git "$@"
  }
  anonymous_git init --quiet --bare "$source"
  anonymous_git -C "$source" fetch --quiet --no-tags "$repository" main ||
    die "could not read $repository without signing in: is it public?"
  anonymous_git -C "$source" merge-base --is-ancestor "$commit" FETCH_HEAD 2>/dev/null ||
    die "$commit isn't on the public repository's main"

  # The hand-over is for good, so the vault has to be the collection's root
  # today, as it was when the fixture was read: an account's first 33 bytes
  # are its kind and its root, and 44 digits in base64.
  root='.account.data[0][0:44]'
  collection=$(jq -r .pubkey "$collection_fixture")
  account=$(rpc solana account "$collection" --url "$rpc_url" --output json) ||
    die "could not read the collection, $collection"
  [[ $(jq -r "$root" <<<"$account") == "$(jq -r "$root" "$collection_fixture")" ]] ||
    die "the vault $vault isn't the root of the collection $collection any more"
else
  git cat-file -e "$commit^{commit}" 2>/dev/null || die "there is no commit $commit here"
fi

# The address the commit's build runs at, which its tests hold the IDL to.
program=$(git -C "$source" show "$commit:idls/migration.json" | jq -er .address) ||
  die "could not read the program's address at $commit"
delegate=$(solana find-program-derived-address "$program" string:delegate | awk '{ print $1 }')
[[ -n $delegate ]] || die "could not derive the delegate address of $program"

[[ -f $deployer ]] || die "no keypair at $deployer (README, \"Keys\")"
deployer_address=$(solana-keygen pubkey "$deployer") || die "$deployer isn't a keypair"

# Prints the program's upgrade authority, or nothing if there is no program.
# `solana program` wants a keypair even to read, and the default one may not
# exist on this machine.
read_authority() {
  local show
  if show=$(rpc solana program show "$program" --url "$rpc_url" --keypair "$deployer" \
    --commitment finalized --output json 2>"$message"); then
    jq -er .authority <<<"$show" || die "could not read the upgrade authority of $program"
  elif ! grep -q "Unable to find the account" "$message"; then
    die "could not read $program: $(<"$message")"
  fi
}

# Holds the program on the cluster to the reviewed hash. solana-verify reads
# what is finalized, some seconds behind a deploy: until then the program
# isn't there, and it is asked again.
hold_to_the_reviewed_hash() {
  local deployed='' _
  for _ in $(seq 30); do
    # The hash is the last line: a retry's notice can come before it.
    deployed=$(rpc solana-verify --url "$rpc_url" get-program-hash "$program" 2>"$message" |
      tail -n 1) || deployed=
    [[ -n $deployed ]] && break
    sleep "$retry_seconds"
  done
  [[ -n $deployed ]] || die "could not read the hash of $program: $(<"$message")"
  [[ $deployed == "$reviewed_hash" ]] ||
    die "$program has the hash $deployed, and the reviewed build has $reviewed_hash"
}

# What the hand-over leaves, read from the cluster.
report() {
  cat <<EOF

$program is the reviewed build, and the vault is its upgrade authority.

  cluster            $cluster
  program            $program
  delegate address   $delegate
  commit             $commit
  hash               $reviewed_hash
  upgrade authority  $vault

EOF
}

authority=$(read_authority)
case $authority in
  "")
    [[ -f $program_keypair ]] ||
      die "the deploy needs the program's key at $program_keypair (README, \"Keys\")"
    # No key has the placeholder's address, so a build with it stops here.
    [[ $(solana-keygen pubkey "$program_keypair") == "$program" ]] ||
      die "$program_keypair isn't the key of $program, the address at ${commit:0:7} (README, \"Program ID\")"
    ;;
  "$vault")
    hold_to_the_reviewed_hash
    report
    echo "Nothing was left to do, and nothing was sent."
    exit 0
    ;;
  "$deployer_address")
    echo "$program is on $cluster already, and the deployer still has it."
    hold_to_the_reviewed_hash
    ;;
  *) die "the upgrade authority of $program is $authority, neither the deployer nor the vault" ;;
esac

if [[ -z $authority ]]; then
  docker info >/dev/null 2>&1 || die "Docker is not running"
  echo "Building ${commit:0:7} for mainnet in Docker, which takes some minutes..."
  # A directory of this run's own: another run, for another commit, would
  # otherwise put its build in the place of the one checked here.
  mkdir -p target
  build=$(mktemp -d "$PWD/target/mainnet.XXXXXX")
  binary=$build/target/deploy/migration.so
  git -C "$source" archive "$commit" | tar -xf - -C "$build"
  solana-verify build --library-name migration --arch v3 "$build"
  hash=$(solana-verify get-executable-hash "$binary")
  [[ $hash == "$reviewed_hash" ]] ||
    die "the build of $commit has the hash $hash, and the reviewed build has $reviewed_hash"
  bytes=$(wc -c <"$binary" | tr -d ' ')

  # The program's data account has 45 bytes before the program.
  rent=$(rpc solana rent $((bytes + 45)) --url "$rpc_url" --output json | jq -er '.rentExemptMinimumLamports') ||
    die "could not read the rent"
  balance=$(rpc solana balance "$deployer_address" --url "$rpc_url" --lamports | awk '{ print $1 }') ||
    die "could not read the balance of $deployer_address"

  cat <<EOF

  cluster            $cluster
  program            $program (first deploy)
  delegate address   $delegate
  commit             $commit
  hash               $hash, the reviewed build's
  size               $bytes bytes
  deployer           $deployer_address
  balance            $balance lamports; the build's rent is $rent
  then handed to     $vault

EOF

  # On top of the rent, for the program's own small account and for a
  # transaction for each 900 bytes or more. The CLI starts only if the
  # balance covers their priority fee at 1,400,000 units each, the most a
  # transaction can use. They use far less, so most of that stays.
  transactions=$((bytes / 900 + 10))
  needed=$((rent + 10000000 + transactions * (5000 + compute_unit_price * 14 / 10)))
  if ((balance < needed)); then
    short="the deployer needs about $needed lamports"
    $dry_run || die "$short"
    echo "A deploy would fail: $short."
  fi
fi

if $dry_run; then
  echo "Dry run: nothing was sent."
  exit 0
fi

if [[ -z $authority ]]; then
  # The CLI draws its progress on a terminal alone, and `rpc` is none.
  echo "Deploying, which takes some minutes and shows no progress..."
  rpc solana program deploy "$binary" \
    --program-id "$program_keypair" \
    --upgrade-authority "$deployer" \
    --keypair "$deployer" \
    --url "$rpc_url" \
    --use-rpc \
    --with-compute-unit-price "$compute_unit_price" \
    --max-sign-attempts 10
  hold_to_the_reviewed_hash
fi

echo "$program has the reviewed hash. Handing its upgrade authority to the vault, $vault..."
# The vault is an address of Squads' that no key signs for, so it can't sign
# to accept, which the CLI asks for otherwise.
rpc solana program set-upgrade-authority "$program" \
  --new-upgrade-authority "$vault" \
  --skip-new-upgrade-authority-signer-check \
  --upgrade-authority "$deployer" \
  --keypair "$deployer" \
  --url "$rpc_url" \
  --commitment finalized

for _ in $(seq 30); do
  authority=$(read_authority) || authority=
  [[ $authority == "$vault" ]] && break
  sleep "$retry_seconds"
done
[[ $authority == "$vault" ]] ||
  die "the upgrade authority of $program reads as ${authority:-nothing}, not as the vault $vault: run this again"
# The deployer could have changed the program until the hand-over, and can't
# any more.
hold_to_the_reviewed_hash
report
echo "Next: docs/mainnet.md, \"After the deploy\"."
