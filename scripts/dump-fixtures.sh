#!/usr/bin/env bash
# Dumps the mainnet programs the LiteSVM tests load, and the mainnet accounts
# the tests run against, into programs/migration/tests/fixtures, and records
# which deploy each program came from. The programs aren't committed:
# programs.json pins each build by its SHA-256, and scripts/fetch-programs.sh
# fetches by it. Token Metadata and Squads are immutable; rerun this when
# mpl-core ships an upgrade, or when the collection or its root changes.
#
#   scripts/dump-fixtures.sh
#
#   MAINNET_RPC_URL  mainnet RPC (https://api.mainnet-beta.solana.com)
#   RETRY_SECONDS    what a retry waits, times the attempt (5)
#
# It only reads. The RPC URL can carry an API key, so nothing here prints it.
set -euo pipefail

cd "$(dirname "$0")/.."

for tool in jq solana sha256sum; do
  command -v "$tool" >/dev/null || { echo "$tool is not on PATH" >&2; exit 1; }
done

rpc_url=${MAINNET_RPC_URL:-https://api.mainnet-beta.solana.com}
retry_seconds=${RETRY_SECONDS:-5}
dir=programs/migration/tests/fixtures
token_metadata=metaqbxxUerdq28cj1RbAWkYQm3ybzjb6a8bt518x1s
# Each program: its file, its address, its source on GitHub, and the license
# of that source. None of them is the repository's to hand on.
programs=(
  "mpl_token_metadata $token_metadata metaplex-foundation/mpl-token-metadata Metaplex NFT Open Source License 1.0"
  "mpl_core CoREENxT6tW1HoK8ypY1SxRMZTcVPm7R94rH4PZNhX7d metaplex-foundation/mpl-core Metaplex NFT Open Source License 1.0"
  "squads_multisig SQDS4ep65T869zMMBKyuUq6aD6EgTu8psMjkvj52pCf Squads-Protocol/v4 AGPL-3.0"
)
# Piggy Gang's Core collection, which the program creates in, and the Squads
# multisig whose vault is the collection's root. The tests open and close
# migrations as that vault does, with members of their own in the multisig.
accounts=(
  "piggy_gang_collection J3nHgSDJj6CPj2ypuDWNuvuiYii965RcSmFAPQVDWA18 Piggy Gang's Core collection, as mpl-core holds it"
  "squads_multisig CVv4QLkPyz79S41BAH16dBEjHuivLQZDJwMc5mLZHQGN The Squads multisig whose first vault is the collection's root"
)
# Piggies as mainnet has them, each with its mint, its metadata and its
# master edition: the tests put a clone of each into their VM, in a wallet of
# their own. The four Piggy SOL Gang are in the mint table, #804 without new
# art and #195 without a token standard. The other two are not Piggy SOL
# Gang, and stand for everything that isn't.
piggies=(
  "sol_gang_1 4rrfNiudjPsG8nyQxnG9z5V7dxJ3L9Xw6s3YVhg2bSLK Piggy SOL Gang #1"
  "sol_gang_3 2iqkp5GhCPi7Sv75SW12PYy234R53FTe6NaEx7Uusq1k Piggy SOL Gang #3"
  "sol_gang_195 6wHFk4Z8NXrJGBrvdvd3yJHkPoYq6NEeCqPA3Sh2mxmA Piggy SOL Gang #195, which has no token standard"
  "sol_gang_804 4oU7CaHfLCkxENicTLLXW91HxaszhK8369MrP4puQtgV Piggy SOL Gang #804, which has no new art"
  "girl_gang_1310 Dk1cJAAYPMa6Y39Qs31Jo8EofTJqJFFE62FXDdtyRQmN Piggy Girl Gang #1310"
  "pig_mud_2 HM1MP6f13C5NjZHV6WBGgXXPnP9jbu6DyPpKVpCxGuiz Pig Mud #2"
)

# Token Metadata's address for a mint, with the seeds after the mint.
token_metadata_address() {
  local mint=$1 address
  shift
  address=$(solana find-program-derived-address "$token_metadata" string:metadata \
    "pubkey:$token_metadata" "pubkey:$mint" "$@" | awk '{ print $1 }')
  [[ -n $address ]] || { echo "could not derive an address of $mint" >&2; exit 1; }
  echo "$address"
}

# Runs the Solana CLI against the RPC node. The node's URL can carry an API
# key, and the CLI names the URL in some of its errors: its messages are
# printed with every URL taken out.
rpc() {
  local status=0
  solana "$@" --url "$rpc_url" 2>"$errors" || status=$?
  sed -E 's#[[:alpha:]][[:alnum:]+.-]*://[^[:space:]]*#<url>#g' "$errors" >&2
  return "$status"
}

# A public RPC turns a burst away now and then: try again a little later.
# `what` says which call failed. The message has none of the call's own
# arguments: one of them is the RPC URL.
retry() {
  local what=$1 attempt
  shift
  for attempt in 1 2 3 4; do
    "$@" && return
    ((attempt < 4)) || { echo "failed four times: $what" >&2; exit 1; }
    sleep $((attempt * retry_seconds))
  done
}

dump_account() {
  retry "reading the account $2" rpc account "$2" --output json --output-file "$staging/$1.json" >/dev/null
}

# Whether the cluster has an account at the address: an old NFT can be
# without a master edition.
has_account() {
  local attempt out
  for attempt in 1 2 3 4; do
    # What `rpc` prints of a failure has no URL left in it.
    if out=$(rpc account "$1" --output json 2>&1); then
      return 0
    fi
    [[ $out == *AccountNotFound* ]] && return 1
    ((attempt < 4)) || { echo "could not read the account $1: $out" >&2; exit 1; }
    sleep $((attempt * retry_seconds))
  done
}

mkdir -p "$dir"
# Everything is dumped into a directory of its own, and replaces the fixtures
# only once all of it is there. A dump or a parse that fails halfway leaves
# the old set whole: the tests would otherwise run one dump's collection next
# to another's multisig.
staging=$(mktemp -d)
# What the Solana CLI says of a failure, until `rpc` has printed it.
errors=$(mktemp)
trap 'rm -rf "$staging" "$errors"' EXIT
pins='{}'
{
  echo "# Fixtures"
  echo
  echo "Mainnet programs the LiteSVM tests load, and mainnet accounts they run against, written by \`scripts/dump-fixtures.sh\`. Don't edit by hand."
  echo
  echo "The programs are other projects', and the repository doesn't commit them: \`scripts/fetch-programs.sh\` dumps each from mainnet into this directory, and keeps it only if it is the build that \`programs.json\` pins by its SHA-256."
  echo
  echo "| File | Program | Last deployed slot | Upgradeable | Source | License |"
  echo "| --- | --- | --- | --- | --- | --- |"
  for entry in "${programs[@]}"; do
    read -r name id source license <<<"$entry"
    retry "dumping the program $id" rpc program dump "$id" "$staging/$name.so" >/dev/null
    show=$(retry "reading the program $id" rpc program show "$id")
    slot=$(awk '/^Last Deployed In Slot:/ { print $5 }' <<<"$show")
    authority=$(awk '/^Authority:/ { print $2 }' <<<"$show")
    [[ -n $slot && -n $authority ]] || { echo "could not parse program show output for $id" >&2; exit 1; }
    upgradeable=yes
    [[ $authority == none ]] && upgradeable=no
    sha256=$(sha256sum <"$staging/$name.so" | cut -d' ' -f1)
    pins=$(jq --arg file "$name.so" --arg program "$id" --arg sha256 "$sha256" \
      '.[$file] = { cluster: "mainnet-beta", program: $program, sha256: $sha256 }' <<<"$pins")
    echo "| \`$name.so\` | \`$id\` | $slot | $upgradeable | [$source](https://github.com/$source) | $license |"
  done

  slot=$(retry "reading the slot" rpc slot)
  echo
  echo "Accounts, in the \`solana account --output json\` format, read at slot $slot:"
  echo
  echo "| File | Account | Is |"
  echo "| --- | --- | --- |"
  for entry in "${accounts[@]}"; do
    read -r name address is <<<"$entry"
    dump_account "$name" "$address"
    echo "| \`$name.json\` | \`$address\` | $is |"
  done
  for entry in "${piggies[@]}"; do
    read -r name mint is <<<"$entry"
    metadata=$(token_metadata_address "$mint")
    edition=$(token_metadata_address "$mint" string:edition)
    dump_account "${name}_mint" "$mint"
    dump_account "${name}_metadata" "$metadata"
    echo "| \`${name}_mint.json\` | \`$mint\` | The mint of $is |"
    echo "| \`${name}_metadata.json\` | \`$metadata\` | Its metadata, as Token Metadata holds it |"
    if has_account "$edition"; then
      dump_account "${name}_edition" "$edition"
      echo "| \`${name}_edition.json\` | \`$edition\` | Its master edition |"
    else
      echo "| none | \`$edition\` | Its master edition's address, where mainnet has no account |"
    fi
  done
} >"$staging/README.md"
jq . <<<"$pins" >"$staging/programs.json"
mv "$staging"/* "$dir"/
echo "Wrote $dir:"
ls -l "$dir"
echo "Commit the accounts, README.md and programs.json. The programs stay out of the repository (.gitignore)."
