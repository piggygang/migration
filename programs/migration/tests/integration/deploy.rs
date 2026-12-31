//! The mainnet deploy, `scripts/deploy-mainnet.sh`, run in a repository of the
//! test's own against stubs of the tools it reads and sends with. The stubs
//! keep a cluster of their own in files, and write down what the script did.

use {
    crate::{
        harness::{fixture_account, ROOT},
        scripts::{printed, printed_without_the_url, write_executable, Scratch, RPC_URL},
    },
    anchor_lang::prelude::Pubkey,
    std::{
        path::{Path, PathBuf},
        process::{Command, Output},
    },
};

const MAINNET: &str = "5eykt4UsFv8P8NJdTREpY1vzqKqZKvdpKuc147dw2N9d";
const DEVNET: &str = "EtWTRABZaYq6iMfeYKouRu166VU2xqa1wcaWoxPkrZBG";
const DEPLOYER: &str = "Dep1oyer11111111111111111111111111111111111";
const REVIEWED: &str = "aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa";
const ANOTHER: &str = "bbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbb";

/// Where the stub of git finds the public repository.
const PUBLIC: &str = "state/github/piggygang/migration";

/// What a whole run does, in order: each hash is read before the step that
/// relies on it, and once more at the end.
const WHOLE_RUN: [&str; 5] = ["build", "deploy", "read-hash", "hand-over", "read-hash"];

/// The tools, by the name each is called with. A keypair is a file that holds
/// its address, and a build is a file that holds its hash. `state` has the
/// cluster: `authority` is the program's, and there is no program without it.
/// The call that `fails` names fails as the real one does when its node
/// doesn't answer, with the node's URL. `meanwhile` is the hash of a build
/// that another run makes between this run's hash check and its deploy.
const STUB: &str = r#"#!/usr/bin/env bash
set -euo pipefail
# Not from the environment, which the script keeps from git.
STATE=$(cd "$(dirname "$0")/../state" && pwd)
option() {
  local name=$1
  shift
  while (($#)); do
    [[ $1 == "$name" ]] && { echo "$2"; return; }
    shift
  done
}
did() { echo "$1" >>"$STATE/did"; }
tool=$(basename "$0")
call="$tool $1 ${2:-}"
url=$(option --url "$@")
if [[ -f $STATE/fails && $call == "$(<"$STATE/fails")"* ]]; then
  echo "Error: error sending request for url ($url): operation timed out" >&2
  exit 1
fi
case $call in
  # GitHub is here.
  "git "*) PATH=${PATH#*:} exec git -c "url.$STATE/github/.insteadOf=https://github.com/" "$@" ;;
  "docker info ") ;;
  "solana-keygen pubkey "*) cat "$2" ;;
  "solana-verify build "*)
    did build
    for copy; do :; done
    [[ -f $copy/idls/migration.json ]]
    mkdir -p "$copy/target/deploy"
    cp "$STATE/build-hash" "$copy/target/deploy/migration.so" ;;
  "solana-verify get-executable-hash "*) cat "$2" ;;
  "solana-verify --url "*) did read-hash; cat "$STATE/hash" ;;
  "solana --version ") echo "solana-cli $(sed -n 's/^solana_version = "\(.*\)"$/\1/p' Anchor.toml)" ;;
  "solana genesis-hash "*) cat "$STATE/genesis" ;;
  "solana find-program-derived-address "*) echo "De1egate11111111111111111111111111111111111 255" ;;
  "solana account "*) cat "$STATE/collection" ;;
  "solana rent "*) echo '{"rentExemptMinimumLamports": 1000000}' ;;
  "solana balance "*)
    if [[ -f $STATE/meanwhile ]]; then
      mv "$STATE/meanwhile" "$STATE/build-hash"
      bash scripts/deploy-mainnet.sh --commit "$(git rev-parse HEAD)" --hash "$(<"$STATE/build-hash")" --dry-run >&2
    fi
    echo "$(<"$STATE/balance") lamports" ;;
  "solana program show")
    if [[ ! -f $STATE/authority ]]; then
      echo "Error: Unable to find the account $3" >&2
      exit 1
    fi
    echo "{\"authority\": \"$(<"$STATE/authority")\"}" ;;
  "solana program deploy")
    did deploy
    cp "$3" "$STATE/hash"
    [[ ! -f $STATE/lands ]] || cp "$STATE/lands" "$STATE/hash"
    cat "$(option --upgrade-authority "$@")" >"$STATE/authority" ;;
  "solana program set-upgrade-authority")
    did hand-over
    [[ $(cat "$(option --upgrade-authority "$@")") == "$(<"$STATE/authority")" ]]
    option --new-upgrade-authority "$@" >"$STATE/authority" ;;
  *) echo "the stub has no $call" >&2; exit 1 ;;
esac
"#;

fn read(path: &str) -> String {
    std::fs::read_to_string(Path::new(ROOT).join(path)).unwrap()
}

/// The vault that the script hands the program to.
fn vault() -> String {
    let script = read("scripts/deploy-mainnet.sh");
    let mut vaults = script
        .lines()
        .filter_map(|line| line.strip_prefix("vault="));
    let vault = vaults.next().unwrap().to_owned();
    assert_eq!(vaults.next(), None);
    vault
}

/// A repository with the script and one commit, which is on the public main,
/// and a mainnet that is ready for the deploy.
struct Deploy {
    scratch: Scratch,
    commit: String,
}

impl Deploy {
    fn new(name: &str) -> Self {
        let scratch = Scratch::new(&format!("deploy-{name}"));
        let mut deploy = Self {
            scratch,
            commit: String::new(),
        };
        for file in [
            "scripts/deploy-mainnet.sh",
            "Anchor.toml",
            "idls/migration.json",
            "programs/migration/tests/fixtures/piggy_gang_collection.json",
        ] {
            let to = deploy.path(file);
            std::fs::create_dir_all(to.parent().unwrap()).unwrap();
            std::fs::copy(Path::new(ROOT).join(file), to).unwrap();
        }
        deploy.git(&["init", "--quiet", "--initial-branch=main"]);
        deploy.git(&["add", "scripts", "Anchor.toml", "idls", "programs"]);
        deploy.commit = deploy.new_commit();

        for directory in ["bin", "state"] {
            std::fs::create_dir_all(deploy.path(directory)).unwrap();
        }
        for tool in ["docker", "git", "solana", "solana-keygen", "solana-verify"] {
            write_executable(&deploy.path("bin").join(tool), STUB);
        }
        deploy.git(&["clone", "--quiet", "--bare", ".", PUBLIC]);
        deploy.set("genesis", MAINNET);
        deploy.set("build-hash", REVIEWED);
        deploy.set("balance", "3000000000");
        deploy.set("deployer", DEPLOYER);
        deploy.set("program", &migration::ID.to_string());
        deploy.set(
            "collection",
            &read("programs/migration/tests/fixtures/piggy_gang_collection.json"),
        );
        deploy
    }

    fn path(&self, path: &str) -> PathBuf {
        self.scratch.0.join(path)
    }

    fn git(&self, args: &[&str]) -> String {
        let output = Command::new("git")
            .current_dir(&self.scratch.0)
            .env("GIT_CONFIG_GLOBAL", "/dev/null")
            .env("GIT_CONFIG_NOSYSTEM", "1")
            .args([
                "-c",
                "user.name=test",
                "-c",
                "user.email=test@example.invalid",
            ])
            .args(args)
            .output()
            .unwrap();
        assert!(
            output.status.success(),
            "git {args:?}: {}",
            printed(&output)
        );
        String::from_utf8(output.stdout).unwrap().trim().to_owned()
    }

    fn new_commit(&self) -> String {
        self.git(&["commit", "--quiet", "--allow-empty", "--message", "test"]);
        self.git(&["rev-parse", "HEAD"])
    }

    /// Sets a fact about the cluster, the tools or a key.
    fn set(&self, name: &str, value: &str) {
        std::fs::write(self.path("state").join(name), format!("{value}\n")).unwrap();
    }

    fn unset(&self, name: &str) {
        std::fs::remove_file(self.path("state").join(name)).unwrap();
    }

    /// The program's upgrade authority, if the program is there.
    fn authority(&self) -> Option<String> {
        let authority = std::fs::read_to_string(self.path("state/authority")).ok()?;
        Some(authority.trim().to_owned())
    }

    fn command(&self) -> Command {
        let path = format!(
            "{}:{}",
            self.path("bin").display(),
            std::env::var("PATH").unwrap()
        );
        let mut command = Command::new("bash");
        command
            .arg(self.path("scripts/deploy-mainnet.sh"))
            .env("PATH", path)
            .env("MAINNET_RPC_URL", RPC_URL)
            .env("MIGRATION_MAINNET_DEPLOYER", self.path("state/deployer"))
            .env("MIGRATION_PROGRAM_KEYPAIR", self.path("state/program"))
            .env("RETRY_SECONDS", "0");
        command
    }

    /// Runs the script for the reviewed commit and hash, and returns what it
    /// did next to what it printed.
    fn run(&self, more: &[&str]) -> (Vec<String>, Output) {
        self.run_for(&self.commit, more)
    }

    fn run_for(&self, commit: &str, more: &[&str]) -> (Vec<String>, Output) {
        let _ = std::fs::remove_file(self.path("state/did"));
        let output = self
            .command()
            .args(["--commit", commit, "--hash", REVIEWED])
            .args(more)
            .output()
            .unwrap();
        let did = std::fs::read_to_string(self.path("state/did")).unwrap_or_default();
        (did.lines().map(str::to_owned).collect(), output)
    }

    /// A run that has to stop with `reason`, having sent nothing.
    fn refuse(&self, reason: &str) {
        let before = self.authority();
        let (did, output) = self.run(&[]);
        let printed = printed_without_the_url(&output);
        assert!(printed.contains(reason), "no `{reason}` in:\n{printed}");
        assert!(
            !did.iter()
                .any(|step| step == "deploy" || step == "hand-over"),
            "{did:?}"
        );
        assert_eq!(self.authority(), before);
    }
}

/// What a run that went through printed.
fn went_through(output: &Output) -> String {
    let printed = printed(output);
    assert!(output.status.success(), "{printed}");
    printed
}

/// The reviewed build gets to mainnet and the vault gets the program, each
/// once the hash before it holds. The run ends with what has to be written
/// down, and the same run again sends nothing.
#[test]
fn the_reviewed_build_ends_up_with_the_vault() {
    let deploy = Deploy::new("whole");

    // Dry, it builds and sends nothing.
    let (did, output) = deploy.run(&["--dry-run"]);
    let printed = went_through(&output);
    assert!(printed.contains("Dry run: nothing was sent."), "{printed}");
    assert_eq!(did, ["build"]);
    assert_eq!(deploy.authority(), None);

    let (did, output) = deploy.run(&[]);
    let printed = went_through(&output);
    assert_eq!(did, WHOLE_RUN);
    assert_eq!(deploy.authority(), Some(vault()));
    for recorded in [
        &migration::ID.to_string(),
        &deploy.commit,
        REVIEWED,
        &vault(),
    ] {
        assert!(printed.contains(recorded), "no {recorded} in:\n{printed}");
    }

    // The deploy alone needs the program's key.
    deploy.unset("program");
    let (did, output) = deploy.run(&[]);
    let printed = went_through(&output);
    assert!(printed.contains("nothing was sent"), "{printed}");
    assert_eq!(did, ["read-hash"]);
}

/// Every reason not to start, and nothing is sent for any of them.
#[test]
fn a_deploy_that_isnt_the_reviewed_one_sends_nothing() {
    let deploy = Deploy::new("refused");
    // Each fact that is wrong, and what the script says of it.
    for (name, wrong, reason) in [
        ("genesis", DEVNET, "the RPC node serves devnet"),
        ("genesis", ANOTHER, "the RPC node doesn't serve mainnet"),
        ("build-hash", ANOTHER, "and the reviewed build has"),
        ("program", DEPLOYER, "isn't the key of"),
        ("balance", "1000000", "the deployer needs about"),
        (
            "collection",
            r#"{"account": {"data": ["another root", "base64"]}}"#,
            "isn't the root of the collection",
        ),
    ] {
        let right = std::fs::read_to_string(deploy.path("state").join(name)).unwrap();
        deploy.set(name, wrong);
        deploy.refuse(reason);
        deploy.set(name, right.trim_end());
    }

    // A program that is there under a key that is neither the deployer's nor
    // the vault's, or that nobody can upgrade.
    for authority in ["none", ANOTHER] {
        deploy.set("authority", authority);
        deploy.refuse("neither the deployer nor the vault");
    }
    deploy.unset("authority");

    // An RPC URL that would send its key in the clear, before anything asks
    // the node.
    deploy.set("fails", "solana genesis-hash");
    for url in [
        "http://rpc.example.invalid/v2?api-key=the-secret-key",
        "http://localhost.example.invalid/?api-key=the-secret-key",
        "http://127.0.0.1:8899@rpc.example.invalid/the-secret-key",
    ] {
        let output = deploy
            .command()
            .args(["--commit", &deploy.commit, "--hash", REVIEWED])
            .env("MAINNET_RPC_URL", url)
            .output()
            .unwrap();
        assert!(printed_without_the_url(&output).contains("MAINNET_RPC_URL has to be https"));
    }
    deploy.unset("fails");

    // A commit that isn't on the public main, also when this checkout's git
    // settings lead to a mirror that has it.
    let unreviewed = deploy.new_commit();
    deploy.git(&["clone", "--quiet", "--bare", ".", "state/mirror"]);
    for mirrored in [false, true] {
        if mirrored {
            let mirror = format!("url.{}.insteadOf", deploy.path("state/mirror").display());
            deploy.git(&["config", &mirror, "https://github.com/piggygang/migration"]);
        }
        let (did, output) = deploy.run_for(&unreviewed, &[]);
        let printed = printed_without_the_url(&output);
        assert!(
            printed.contains("isn't on the public repository's main"),
            "{printed}"
        );
        assert!(did.is_empty(), "{did:?}");
    }
    // A repository that isn't public.
    std::fs::rename(deploy.path(PUBLIC), deploy.path("state/private")).unwrap();
    let (did, output) = deploy.run(&[]);
    let printed = printed(&output);
    assert!(!output.status.success());
    assert!(printed.contains("is it public?"), "{printed}");
    assert!(did.is_empty(), "{did:?}");

    // Without the reviewed commit and hash, both in full.
    for args in [
        &["--hash", REVIEWED][..],
        &["--commit", &deploy.commit],
        &["--commit", &deploy.commit[..7], "--hash", REVIEWED],
        &["--commit", &deploy.commit, "--hash", &REVIEWED[..8]],
        &["--commit"],
    ] {
        let output = deploy.command().args(args).output().unwrap();
        assert!(!output.status.success(), "{args:?}");
        assert!(printed_without_the_url(&output).contains(" takes "));
    }
}

/// A program that isn't the reviewed build stays with the deployer, who can
/// still replace it: the vault never gets it.
#[test]
fn another_build_on_mainnet_is_never_handed_over() {
    let deploy = Deploy::new("another-build");
    deploy.set("lands", ANOTHER);
    let (did, output) = deploy.run(&[]);
    let printed = printed_without_the_url(&output);
    assert!(
        printed.contains(&format!("has the hash {ANOTHER}")),
        "{printed}"
    );
    assert_eq!(did, ["build", "deploy", "read-hash"]);
    assert_eq!(deploy.authority().as_deref(), Some(DEPLOYER));

    // Nor does a later run hand it over, and one that finds the vault with
    // another build doesn't call it the reviewed one.
    deploy.refuse("and the reviewed build has");
    deploy.set("authority", &vault());
    deploy.refuse("and the reviewed build has");
}

/// The build that is deployed is the one whose hash was checked, whatever
/// another run in the same checkout builds in between. No run leaves its
/// build behind.
#[test]
fn another_run_never_changes_what_is_deployed() {
    let deploy = Deploy::new("two-runs");
    deploy.set("meanwhile", ANOTHER);
    let (did, output) = deploy.run(&[]);
    went_through(&output);
    assert_eq!(did[..2], ["build", "build"]);
    assert_eq!(did[2..], WHOLE_RUN[1..]);
    assert_eq!(deploy.authority(), Some(vault()));
    let left = std::fs::read_dir(deploy.path("target")).unwrap().count();
    assert_eq!(left, 0);
}

/// A run that stopped goes on where it stopped, and no failure prints the RPC
/// URL.
#[test]
fn a_stopped_deploy_goes_on_and_never_prints_the_rpc_url() {
    let deploy = Deploy::new("stopped");
    for call in [
        "solana genesis-hash",
        "solana account",
        "solana program show",
        "solana rent",
        "solana balance",
        "solana program deploy",
    ] {
        deploy.set("fails", call);
        deploy.refuse("error sending request for url (<url>");
    }

    // The deploy is there, and its hash can't be read.
    deploy.set("fails", "solana-verify --url");
    let (did, output) = deploy.run(&[]);
    let printed = printed_without_the_url(&output);
    assert!(printed.contains("could not read the hash"), "{printed}");
    assert_eq!(did, ["build", "deploy"]);

    // The hash holds now, and the hand-over fails.
    deploy.set("fails", "solana program set-upgrade-authority");
    let (did, output) = deploy.run(&[]);
    printed_without_the_url(&output);
    assert_eq!(did, ["read-hash"]);
    assert_eq!(deploy.authority().as_deref(), Some(DEPLOYER));

    deploy.unset("fails");
    let (did, output) = deploy.run(&[]);
    went_through(&output);
    assert_eq!(did, WHOLE_RUN[2..]);
    assert_eq!(deploy.authority(), Some(vault()));
}

/// The hand-over is for good, so the address in the script is held to the
/// collection's root as mainnet has it, and the page names the same one.
#[test]
fn the_vault_that_gets_the_program_is_the_collections_root() {
    let (_, collection) = fixture_account("piggy_gang_collection");
    // After the account's kind.
    let root = Pubkey::try_from(&collection.data[1..33]).unwrap();
    assert_eq!(vault(), root.to_string());
    assert!(read("docs/mainnet.md").contains(&format!("`{}`", vault())));
}
