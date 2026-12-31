#!/usr/bin/env bash
# Deploys or upgrades the program on devnet (docs/devnet.md): the verifiable
# Docker build of the commit that is checked out, with the `devnet` feature.
# Then holds the program on devnet to the build's hash.
#
#   scripts/deploy-devnet.sh [--dry-run]
#
#   --dry-run  build and run every check, deploy nothing
#
# It builds in a copy of the commit, target/devnet, so an uncommitted change
# is never deployed, and target/deploy keeps the build that the tests load.
#
# Keys stay outside the repository (README, "Keys"). Override the defaults
# with:
#   MIGRATION_DEVNET_AUTHORITY  the upgrade authority and fee payer, which is
#                               the test collection's root
#                               (~/.config/solana/piggygang/migrate-collection-root-devnet.json)
#   MIGRATION_PROGRAM_KEYPAIR   the program's own key, read only by the first
#                               deploy
#                               (~/.config/solana/piggygang/migration-program-devnet.json)
#   DEVNET_RPC_URL              a devnet RPC (https://api.devnet.solana.com,
#                               which rate-limits deploys)
#
# The RPC URL can carry an API key, so nothing here prints it.
set -euo pipefail

cd "$(dirname "$0")/.."

die() {
  echo "error: $*" >&2
  exit 1
}

dry_run=false
for arg in "$@"; do
  case $arg in
    --dry-run) dry_run=true ;;
    -h | --help)
      awk 'NR > 1 && /^#/ { sub(/^# ?/, ""); print; next } NR > 1 { exit }' "$0"
      exit 0
      ;;
    *) die "unknown argument: $arg (see --help)" ;;
  esac
done

keys=$HOME/.config/solana/piggygang
authority=${MIGRATION_DEVNET_AUTHORITY:-$keys/migrate-collection-root-devnet.json}
program_keypair=${MIGRATION_PROGRAM_KEYPAIR:-$keys/migration-program-devnet.json}
rpc_url=${DEVNET_RPC_URL:-https://api.devnet.solana.com}
build=target/devnet
binary=$build/target/deploy/migration.so
devnet_genesis_hash=EtWTRABZaYq6iMfeYKouRu166VU2xqa1wcaWoxPkrZBG
mainnet_genesis_hash=5eykt4UsFv8P8NJdTREpY1vzqKqZKvdpKuc147dw2N9d

for tool in cargo docker git jq solana solana-keygen solana-verify; do
  command -v "$tool" >/dev/null || die "$tool is not on PATH (README, \"Toolchain\")"
done
docker info >/dev/null 2>&1 || die "Docker is not running"

# Runs a command that is given the RPC URL. The Solana CLI and solana-verify
# name the whole URL in some of their errors: their messages are printed with
# every URL taken out, and what they write to stdout is the caller's.
errors=$(mktemp)
trap 'rm -f "$errors"' EXIT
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

# Devnet, or a validator on this machine to rehearse on. Never mainnet, which
# a tunnel on this machine could lead to.
genesis=$(rpc solana genesis-hash --url "$rpc_url") || die "the RPC node doesn't answer"
case $genesis in
  "$devnet_genesis_hash") cluster=devnet ;;
  "$mainnet_genesis_hash") die "the RPC node serves mainnet" ;;
  *)
    [[ $rpc_url =~ ^http://(localhost|127\.0\.0\.1)(:[0-9]+)?/?$ ]] ||
      die "the RPC node doesn't serve devnet"
    cluster="a validator on this machine"
    ;;
esac

[[ -f $authority ]] || die "no keypair at $authority (README, \"Keys\")"
authority_address=$(solana-keygen pubkey "$authority") || die "$authority isn't a keypair"
addresses=$(cargo run --quiet --locked --manifest-path scripts/table/Cargo.toml --bin devnet -- addresses) ||
  die "could not read the devnet addresses"
program=$(awk '$1 == "program" { print $2 }' <<<"$addresses")
root=$(awk '$1 == "root" { print $2 }' <<<"$addresses")
# The upgrade authority could make itself the delegate's signer, so it is the
# key that has the collection anyway: the root's, as on mainnet.
[[ $authority_address == "$root" ]] ||
  die "$authority is $authority_address, and the upgrade authority is the root, $root"

# `solana program` wants a keypair even to read, and the default one may not
# exist on this machine.
if show=$(rpc solana program show "$program" --url "$rpc_url" --keypair "$authority" 2>&1); then
  current=$(awk '/^Authority:/ { print $2 }' <<<"$show")
  [[ $current == "$authority_address" ]] ||
    die "the upgrade authority of $program is $current, not $authority_address"
  mode=upgrade
  program_argument=$program
elif [[ $show == *"Unable to find the account"* ]]; then
  [[ -f $program_keypair ]] ||
    die "the first deploy needs the program's key at $program_keypair (README, \"Keys\")"
  [[ $(solana-keygen pubkey "$program_keypair") == "$program" ]] ||
    die "$program_keypair isn't the key of $program"
  mode="first deploy"
  program_argument=$program_keypair
else
  die "could not read $program: $show"
fi

commit=$(git rev-parse HEAD)
[[ -z $(git status --porcelain) ]] ||
  echo "There are uncommitted changes, which this doesn't deploy."
echo "Building ${commit:0:7} for devnet in Docker, which takes some minutes..."
rm -rf "$build"
mkdir -p "$build"
git archive "$commit" | tar -xf - -C "$build"
solana-verify build --library-name migration --arch v3 "$PWD/$build" -- --features devnet
hash=$(solana-verify get-executable-hash "$binary")
bytes=$(wc -c <"$binary" | tr -d ' ')

# The program's data account has 45 bytes before the program. A deploy writes
# a buffer of that size first: a first deploy's becomes the program's account,
# and an upgrade gets its rent back.
rent=$(rpc solana rent $((bytes + 45)) --url "$rpc_url" --output json | jq -r '.rentExemptMinimumLamports') ||
  die "could not read the rent"
balance=$(rpc solana balance "$authority_address" --url "$rpc_url" --lamports | awk '{ print $1 }') ||
  die "could not read the balance of $authority_address"

cat <<EOF

  cluster    $cluster
  program    $program ($mode)
  commit     $commit
  hash       $hash
  size       $bytes bytes
  authority  $authority_address
  balance    $balance lamports; the build's rent is $rent

EOF

# On top of the rent: a transaction for each 1,000 bytes or so, and the
# program's own small account.
fees=$((bytes * 10 + 10000000))
if ((balance < rent + fees)); then
  short="the authority needs about $((rent + fees)) lamports"
  $dry_run || die "$short"
  echo "A deploy would fail: $short."
fi

if $dry_run; then
  echo "Dry run: nothing was deployed."
  exit 0
fi

# The CLI draws its progress on a terminal alone, and `rpc` is none.
echo "Deploying, which takes some minutes and shows no progress..."
rpc solana program deploy "$binary" \
  --program-id "$program_argument" \
  --upgrade-authority "$authority" \
  --keypair "$authority" \
  --url "$rpc_url" \
  --use-rpc \
  --max-sign-attempts 10

# solana-verify reads what is finalized, some seconds behind the deploy: until
# then a first deploy isn't there, and an upgrade has the old hash.
deployed=
for _ in $(seq 30); do
  # The hash is the last line: a retry's notice can come before it.
  deployed=$(rpc solana-verify --url "$rpc_url" get-program-hash "$program" 2>/dev/null | tail -n 1) || deployed=
  [[ $deployed == "$hash" ]] && break
  sleep 2
done
[[ $deployed == "$hash" ]] ||
  die "$program has the hash ${deployed:-of nothing}, and the build has $hash"
echo "Deployed ${commit:0:7} to $cluster: $program has the build's hash, $hash."
echo "Next: docs/devnet.md, \"Setting devnet up\"."
