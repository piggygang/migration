#!/usr/bin/env bash
# Fetches the programs of other projects that the LiteSVM tests load: Token
# Metadata, mpl-core and Squads v4, from mainnet. The repository doesn't
# commit them, since they aren't ours to hand on
# (programs/piggy-swap/tests/fixtures/README.md has their licenses). Each is
# dumped from mainnet, and kept only if it is, byte for byte, the build that
# programs/piggy-swap/tests/fixtures/programs.json pins. One that is already
# there and pinned isn't fetched again, so a run after the first reads no
# cluster.
#
#   scripts/fetch-programs.sh
#
#   MAINNET_RPC_URL  mainnet RPC (https://api.mainnet-beta.solana.com)
#   RETRY_SECONDS    what a retry waits, times the attempt (5)
#
# The RPC URL can carry an API key, so nothing here prints it.
#
# Once mainnet has upgraded a program since it was pinned, it no longer
# serves the pinned build, and the run fails. Refresh the fixtures then,
# which pins the build mainnet runs now (README, "Fixtures"), and run the
# tests.
set -euo pipefail

cd "$(dirname "$0")/.."

dir=programs/piggy-swap/tests/fixtures
pins=$dir/programs.json

die() {
  echo "error: $*" >&2
  exit 1
}

for tool in jq solana sha256sum; do
  command -v "$tool" >/dev/null || die "$tool is not on PATH"
done

sha256() {
  sha256sum <"$1" | cut -d' ' -f1
}

rpc_url=${MAINNET_RPC_URL:-https://api.mainnet-beta.solana.com}
retry_seconds=${RETRY_SECONDS:-5}

# Runs the Solana CLI against the RPC node. The node's URL can carry an API
# key, and the CLI names the URL in some of its errors: its messages are
# printed with every URL taken out.
rpc() {
  local status=0
  solana "$@" --url "$rpc_url" 2>"$errors" || status=$?
  sed -E 's#[[:alpha:]][[:alnum:]+.-]*://[^[:space:]]*#<url>#g' "$errors" >&2
  return "$status"
}

# One line per program: its file in $dir, its cluster, its address, and the
# SHA-256 of the build that the tests were written against.
entries=$(jq -r '
  to_entries[] | [.key, .value.cluster, .value.program, .value.sha256] | @tsv
' "$pins") || die "could not read $pins"
[[ -n $entries ]] || die "$pins pins no program"

staging=$(mktemp -d)
# What the Solana CLI says of a failure, until `rpc` has printed it.
errors=$(mktemp)
trap 'rm -rf "$staging" "$errors"' EXIT
upgraded=0
while IFS=$'\t' read -r file cluster program pinned; do
  path=$dir/$file
  if [[ -f $path && $(sha256 "$path") == "$pinned" ]]; then
    continue
  fi
  [[ $cluster == mainnet-beta ]] || die "$pins: $file is on $cluster, which isn't mainnet-beta"

  fetched=$staging/${file//\//_}
  # A public RPC turns a burst away now and then: try again a little later.
  for attempt in 1 2 3; do
    rpc program dump "$program" "$fetched" >/dev/null && break
    ((attempt < 3)) || die "could not dump $program from $cluster"
    sleep $((attempt * retry_seconds))
  done
  hash=$(sha256 "$fetched")
  if [[ $hash != "$pinned" ]]; then
    echo "error: $cluster no longer runs the $file that $pins pins:" >&2
    echo "  $program hashes to $hash, not $pinned." >&2
    echo "  Refresh the fixtures with scripts/dump-fixtures.sh, which pins the build the cluster runs now, and run the tests." >&2
    upgraded=1
    continue
  fi
  mkdir -p "$(dirname "$path")"
  mv "$fetched" "$path"
  echo "Fetched $path from $cluster"
done <<<"$entries"

((upgraded == 0)) || exit 1
echo "Every program that $pins pins is in $dir."
