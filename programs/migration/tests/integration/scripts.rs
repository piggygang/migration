//! The two scripts that read mainnet, run against a Solana CLI whose node
//! turns it away: the RPC URL can carry an API key, and neither script prints
//! it, whatever fails.

use {
    crate::harness::ROOT,
    std::{
        os::unix::fs::PermissionsExt,
        path::{Path, PathBuf},
        process::{Command, Output},
    },
};

/// An RPC URL as a provider gives one out: the key is part of it.
pub const RPC_URL: &str = "https://rpc.example.invalid/v2?api-key=the-secret-key";

/// A Solana CLI that fails as the real one does when its node doesn't
/// answer: with a message that names the node's URL. `STUB_FAILS` says which
/// calls fail: `everything`, or only a read of an account that isn't written
/// to a file, which is how `dump-fixtures.sh` asks whether an account
/// exists.
const STUB: &str = r#"#!/usr/bin/env bash
set -euo pipefail
url= file=
args=("$@")
for ((i = 0; i < $#; i++)); do
  case ${args[i]} in
    --url) url=${args[i + 1]} ;;
    --output-file) file=${args[i + 1]} ;;
  esac
done
fail() {
  echo "Error: error sending request for url ($url): operation timed out" >&2
  echo "retrying $url failed too" >&2
  exit 1
}
case $1 in
  find-program-derived-address) echo "11111111111111111111111111111111 255" ;;
  slot) [[ $STUB_FAILS == everything ]] && fail; echo 1 ;;
  program)
    [[ $STUB_FAILS == everything ]] && fail
    case $2 in
      dump) echo program >"$4" ;;
      show) printf 'Last Deployed In Slot: 1\nAuthority: none\n' ;;
    esac
    ;;
  account)
    [[ $STUB_FAILS == everything || -z $file ]] && fail
    echo '{}' >"$file"
    ;;
esac
"#;

/// A directory of the test's own, which the test removes.
pub struct Scratch(pub PathBuf);

impl Scratch {
    pub fn new(name: &str) -> Self {
        let path = std::env::temp_dir().join(format!("migration-{name}-{}", std::process::id()));
        // What an earlier run of the same process id left, if anything.
        let _ = std::fs::remove_dir_all(&path);
        std::fs::create_dir_all(&path).unwrap();
        Self(path)
    }
}

impl Drop for Scratch {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

/// Writes a stub of a command-line tool.
pub fn write_executable(path: &Path, script: &str) {
    std::fs::write(path, script).unwrap();
    std::fs::set_permissions(path, std::fs::Permissions::from_mode(0o755)).unwrap();
}

/// Runs `script` in a copy of the repository that has the script and the
/// programs' pins and nothing else, with the stub as its Solana CLI and
/// without waiting between its retries.
fn run(script: &str, fails: &str) -> Output {
    let scratch = Scratch::new(&format!("{}-{fails}", script.replace('.', "-")));
    let root = &scratch.0;
    let copy = |path: &str| {
        let to = root.join(path);
        std::fs::create_dir_all(to.parent().unwrap()).unwrap();
        std::fs::copy(Path::new(ROOT).join(path), to).unwrap();
    };
    copy(&format!("scripts/{script}"));
    copy("programs/migration/tests/fixtures/programs.json");

    let bin = root.join("bin");
    std::fs::create_dir_all(&bin).unwrap();
    write_executable(&bin.join("solana"), STUB);

    let path = format!("{}:{}", bin.display(), std::env::var("PATH").unwrap());
    Command::new("bash")
        .arg(root.join("scripts").join(script))
        .env("PATH", path)
        .env("MAINNET_RPC_URL", RPC_URL)
        .env("RETRY_SECONDS", "0")
        .env("STUB_FAILS", fails)
        .output()
        .unwrap()
}

/// What a run printed.
pub fn printed(output: &Output) -> String {
    format!(
        "{}{}",
        String::from_utf8_lossy(&output.stdout),
        String::from_utf8_lossy(&output.stderr)
    )
}

/// What the run printed, and that it failed without naming the RPC URL: not
/// the key, not the host, and no URL at all.
pub fn printed_without_the_url(output: &Output) -> String {
    let printed = printed(output);
    assert!(
        !output.status.success(),
        "the script went through:\n{printed}"
    );
    for secret in [
        "the-secret-key",
        "api-key",
        "rpc.example.invalid",
        "https://",
    ] {
        assert!(!printed.contains(secret), "`{secret}` in:\n{printed}");
    }
    printed
}

/// A node that turns every call away: the dump gives up after four tries,
/// and says which call failed, without the call's arguments.
#[test]
fn dump_fixtures_never_prints_the_rpc_url() {
    let printed = printed_without_the_url(&run("dump-fixtures.sh", "everything"));
    assert!(
        printed.contains("failed four times: dumping the program"),
        "{printed}"
    );
    // The CLI's own message is there, four times, with the URL taken out.
    let messages = printed
        .matches("error sending request for url (<url> operation timed out")
        .count();
    assert_eq!(messages, 4, "{printed}");

    // A node that fails only where the script asks whether an account
    // exists: that failure is printed with what the CLI said of it.
    let printed = printed_without_the_url(&run("dump-fixtures.sh", "existence"));
    assert!(printed.contains("could not read the account"), "{printed}");
    assert!(printed.contains("retrying <url> failed too"), "{printed}");
}

/// The fetch of the programs the tests load, against the same node.
#[test]
fn fetch_programs_never_prints_the_rpc_url() {
    let printed = printed_without_the_url(&run("fetch-programs.sh", "everything"));
    assert!(printed.contains("error: could not dump"), "{printed}");
    let messages = printed
        .matches("error sending request for url (<url> operation timed out")
        .count();
    assert_eq!(messages, 3, "{printed}");
}
