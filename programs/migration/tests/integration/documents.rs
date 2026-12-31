//! The documents, held to the code: the design's rows to the tests that
//! prove them, the figures to what the tests measure, and every file to what
//! a repository that goes public may say.

use {
    crate::{
        harness::{grouped, sha256, MAX_TRANSACTION_BYTES, ROOT},
        migrate::{
            CORE_CREATE_FEE, MIGRATION_BYTES, MIGRATION_UNITS, MIGRATION_UNITS_BOUND,
            NEW_PIGGY_BYTES, UNITS_PER_TRY, VERIFIED_MIGRATION_BYTES,
        },
        opening::{DELEGATE_BYTES, DELEGATE_RENT, OPENING_BYTES},
    },
    std::path::{Path, PathBuf},
};

fn read(path: &str) -> String {
    std::fs::read_to_string(format!("{ROOT}/{path}"))
        .unwrap_or_else(|err| panic!("reading {path}: {err}"))
}

/// The part of `document` under the heading `from`, up to the heading `to`.
fn section<'a>(document: &'a str, from: &str, to: &str) -> &'a str {
    let start = document
        .find(from)
        .unwrap_or_else(|| panic!("no heading `{from}`"));
    let rest = &document[start + from.len()..];
    &rest[..rest.find(to).unwrap_or(rest.len())]
}

/// The rows of the design's section 9: what each row's first cell says.
fn design_rows() -> Vec<String> {
    let design = read("docs/design.md");
    let rows: Vec<String> = section(&design, "\n## 9. ", "\n## 10. ")
        .lines()
        .filter(|line| line.starts_with("| "))
        // The header and the rule under it.
        .skip(2)
        .map(|line| {
            let cell = line.trim_start_matches("| ").split(" | ").next().unwrap();
            cell.trim().to_owned()
        })
        .collect();
    assert_eq!(rows.len(), 13, "the design's section 9 has 13 rows");
    rows
}

/// Every test of the integration suite and of the devnet build's, as
/// `module::test`: each function under `#[test]` in a module's file.
fn suite() -> Vec<String> {
    let dir = |name: &str| {
        let path = Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("tests")
            .join(name);
        std::fs::read_dir(path).unwrap()
    };
    let mut tests = Vec::new();
    for entry in dir("integration").chain(dir("devnet")) {
        let path = entry.unwrap().path();
        let module = path.file_stem().unwrap().to_str().unwrap().to_owned();
        let source = std::fs::read_to_string(&path).unwrap();
        let mut lines = source.lines();
        while let Some(line) = lines.next() {
            if line.trim() != "#[test]" {
                continue;
            }
            let function = lines.next().unwrap().trim();
            let name = function
                .strip_prefix("fn ")
                .and_then(|rest| rest.split('(').next())
                .unwrap_or_else(|| panic!("{module}: `{function}` after #[test]"));
            tests.push(format!("{module}::{name}"));
        }
    }
    tests.sort();
    assert!(tests.len() > 40);
    tests
}

/// The tests that `text` names: each `module::test` in backticks.
fn named(text: &str) -> Vec<String> {
    text.split('`')
        .skip(1)
        .step_by(2)
        .filter(|span| {
            span.split_once("::").is_some_and(|(module, test)| {
                let word = |text: &str| {
                    !text.is_empty()
                        && text.chars().all(|each| {
                            each.is_ascii_lowercase() || each.is_ascii_digit() || each == '_'
                        })
                };
                word(module) && word(test)
            })
        })
        .map(str::to_owned)
        .collect()
}

/// "Done when every row has a passing test": docs/tests.md takes every row
/// of the design's section 9, in the design's order and words, and names
/// tests for it that exist. And it names every test there is, so the page is
/// the whole of what the suite proves.
#[test]
fn every_row_of_the_design_has_its_tests() {
    let page = read("docs/tests.md");
    let suite = suite();

    let rows = section(&page, "\n## 1. ", "\n## 2. ");
    let headings: Vec<&str> = rows
        .lines()
        .filter_map(|line| line.strip_prefix("### "))
        .collect();
    assert_eq!(headings, design_rows(), "docs/tests.md, section 1");
    // Each row's tests are between its heading and the next.
    for block in rows.split("\n### ").skip(1) {
        let (heading, body) = block.split_once('\n').unwrap();
        let tests = named(body);
        assert!(!tests.is_empty(), "no test for the row `{heading}`");
    }

    let named = named(&page);
    for test in &named {
        assert!(
            suite.contains(test),
            "docs/tests.md names `{test}`, which no test is"
        );
    }
    for test in &suite {
        assert!(named.contains(test), "docs/tests.md doesn't name `{test}`");
    }
}

/// The figures in the documents are the ones the tests measure, which hold
/// their own constants to the program.
#[test]
fn the_documents_have_the_measured_figures() {
    let migrate = read("docs/migrate.md");
    for figure in [
        format!("| {MIGRATION_BYTES} bytes |"),
        format!("| {VERIFIED_MIGRATION_BYTES} bytes |"),
        format!("| {} bytes |", grouped(MAX_TRANSACTION_BYTES as u64)),
        format!("| {} units |", grouped(MIGRATION_UNITS)),
        format!("| {} units |", grouped(UNITS_PER_TRY)),
        format!("under {} units", grouped(MIGRATION_UNITS_BOUND)),
        format!("{NEW_PIGGY_BYTES} bytes"),
        format!("fee of {} for a Core asset", grouped(CORE_CREATE_FEE)),
        format!("grows by {DELEGATE_BYTES} bytes"),
        format!("{} lamports", grouped(DELEGATE_RENT)),
        format!("the opening is {OPENING_BYTES} bytes"),
    ] {
        assert!(
            migrate.contains(&figure),
            "docs/migrate.md has no `{figure}`"
        );
    }
    // The design's own two sizes are the measured ones.
    let design = read("docs/design.md");
    assert!(design.contains(&format!(
        "**Size:** {MIGRATION_BYTES} bytes, or {VERIFIED_MIGRATION_BYTES} once"
    )));

    // The table's page has the hash of the table that the program is built
    // with, which the program's unit tests pin too.
    let table = std::fs::read(format!("{}/table/mainnet.bin", env!("CARGO_MANIFEST_DIR"))).unwrap();
    let page = read("docs/table.md");
    assert!(page.contains(&format!("`{}`", sha256(&table))));
    let pinned = read("programs/migration/src/table.rs");
    assert!(pinned.contains(&format!("\"{}\"", sha256(&table))));

    // The errors' numbers, which a client matches on.
    for (number, error) in [
        (
            migration::error::MigrationError::NumberOutOfRange,
            "NumberOutOfRange",
        ),
        (migration::error::MigrationError::SamePiggy, "SamePiggy"),
        (migration::error::MigrationError::WrongMint, "WrongMint"),
        (migration::error::MigrationError::NoArt, "NoArt"),
        (
            migration::error::MigrationError::NotTheHolders,
            "NotTheHolders",
        ),
        (
            migration::error::MigrationError::TokenOfAnotherMint,
            "TokenOfAnotherMint",
        ),
        (migration::error::MigrationError::NotOneToken, "NotOneToken"),
        (
            migration::error::MigrationError::WrongCollection,
            "WrongCollection",
        ),
    ] {
        let row = format!("| {} | `{error}` |", u32::from(number));
        assert!(migrate.contains(&row), "docs/migrate.md has no `{row}`");
    }
}

/// Every text file of the repository: what a checkout has, without what a
/// build or a fetch adds.
fn files() -> Vec<PathBuf> {
    fn walk(dir: &Path, found: &mut Vec<PathBuf>) {
        for entry in std::fs::read_dir(dir).unwrap() {
            let path = entry.unwrap().path();
            let name = path.file_name().unwrap().to_str().unwrap();
            if path.is_dir() {
                if !matches!(
                    name,
                    ".git" | "target" | ".anchor" | "test-ledger" | "node_modules"
                ) {
                    walk(&path, found);
                }
            } else if path.extension().is_some_and(|extension| {
                matches!(
                    extension.to_str(),
                    Some("md" | "rs" | "toml" | "yml" | "yaml" | "sh" | "json" | "csv" | "txt")
                )
            }) || matches!(name, "LICENSE" | "pre-commit")
            {
                found.push(path);
            }
        }
    }
    let mut found = Vec::new();
    walk(Path::new(ROOT), &mut found);
    assert!(found.len() > 30);
    found
}

/// Whether `text` has `prefix` followed at once by a digit: an issue's ID.
fn names_an_issue(text: &str, prefix: &str) -> bool {
    text.match_indices(prefix).any(|(at, _)| {
        text[at + prefix.len()..]
            .chars()
            .next()
            .is_some_and(|next| next.is_ascii_digit())
    })
}

/// The repository goes public before mainnet, and the team's tracker and its
/// other repositories don't. So no document names a ticket, and no file
/// links into the tracker or into another repository of the organization
/// but the public `.github`. A code comment may cite a ticket.
#[test]
fn no_document_names_a_ticket_or_a_private_repository() {
    const ORGANIZATION: &str = "github.com/piggygang/";
    for path in files() {
        let text = std::fs::read_to_string(&path).unwrap();
        let name = path.strip_prefix(ROOT).unwrap().display().to_string();
        // This file names what it looks for.
        if name.ends_with("tests/integration/documents.rs") {
            continue;
        }
        assert!(
            !text.contains("linear.app"),
            "{name} links into the tracker"
        );
        for (at, _) in text.match_indices(ORGANIZATION) {
            let repository: String = text[at + ORGANIZATION.len()..]
                .chars()
                .take_while(|each| each.is_ascii_alphanumeric() || matches!(each, '-' | '_' | '.'))
                .collect();
            assert!(
                matches!(repository.trim_end_matches('.'), "migration" | ".github"),
                "{name} links to the organization's {repository}"
            );
        }
        if path.extension().is_some_and(|extension| extension == "md") {
            for prefix in ["PIG-", "QUA-"] {
                assert!(
                    !names_an_issue(&text, prefix),
                    "{name} names a ticket ({prefix})"
                );
            }
        }
    }
}
