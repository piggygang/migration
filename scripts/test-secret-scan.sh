#!/usr/bin/env bash
# Checks that .gitleaks.toml still finds a Solana secret key in each form, and
# leaves a public address and a transaction signature alone. Needs gitleaks.
set -euo pipefail
cd "$(dirname "$0")/.."

dir=$(mktemp -d)
trap 'rm -rf "$dir"' EXIT

# Random, so no real key is involved and none is written down here.
bytes=$(od -An -v -tu1 -N64 /dev/urandom | xargs | tr ' ' ',')
base58() { LC_ALL=C tr -dc '1-9A-HJ-NP-Za-km-z' </dev/urandom | head -c "$1" || true; }

# check <found|clean> <what it is> <gitleaks arguments>
# A finding exits with 42, because gitleaks also exits with 1 when it fails.
check() {
  local want=$1 what=$2 status=0 result
  shift 2
  gitleaks "$@" --no-banner --redact --log-level error --config .gitleaks.toml --exit-code 42 || status=$?
  case $status in
    0) result=clean ;;
    42) result=found ;;
    *)
      echo "::error::$what: gitleaks failed with status $status"
      exit 1
      ;;
  esac
  if [ "$result" != "$want" ]; then
    echo "::error::$what: expected $want, got $result"
    exit 1
  fi
  echo "ok: $what is $result"
}

# expect <found|clean> <what it is> <file contents>
expect() {
  printf '%s\n' "$3" >"$dir/sample.txt"
  check "$1" "$2" dir "$dir"
}

expect found "a keypair file" "[$bytes]"
expect found "a keypair in an env file" "CRANK_KEYPAIR=[${bytes//,/, }]"
expect found "a base58 secret key" "GM_CREATOR_KEYPAIR=$(base58 88)"
expect found "a base58 key in a typed Rust constant" "const CRANK_KEYPAIR: &'static str = \"$(base58 88)\";"
expect found "a base58 key in a Rust call" "let key = Keypair::from_base58_string(\"$(base58 87)\");"
expect found "a base58 key in JSON" "{ \"secretKey\": \"$(base58 88)\" }"
expect clean "a transaction signature" "signature: $(base58 88)"
expect clean "a public address" "address: $(base58 44)"

# git prints no patch for a merge unless it is asked to, and gitleaks reads
# patches: a key that a merge itself brings in needs the scan's log options.
log_opts=${SCAN_LOG_OPTS:---all --full-history --diff-merges=first-parent}
repo=$dir/repo
in_repo() { git -C "$repo" -c user.name=test -c user.email=test@example.invalid -c core.hooksPath=/dev/null "$@"; }
git init -q -b main "$repo"
in_repo commit -q --allow-empty -m base
in_repo checkout -q -b side
in_repo commit -q --allow-empty -m side
in_repo checkout -q main
in_repo merge -q --no-ff --no-commit side
printf '[%s]\n' "$bytes" >"$repo/id.json"
in_repo add id.json
in_repo commit -q -m merge
check found "a key that only a merge adds" git --log-opts="$log_opts" "$repo"
