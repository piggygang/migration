# Security policy

Report a vulnerability privately, never in a public issue, pull request or discussion.

## Status of the program

**The program is unaudited, and not on mainnet.** Its devnet build is for test piggies and a test collection, which are worth nothing ([docs/devnet.md](docs/devnet.md)). It has no power over Piggy Gang's collection until the collection's root names its delegate, and that comes last: after a devnet run, an outside review of a frozen commit, and a mainnet deploy whose hash is the reviewed build's ([docs/design.md](docs/design.md), section 8).

## Reporting a vulnerability

Use GitHub's [**Report a vulnerability**](https://github.com/piggygang/migration/security/advisories/new) button, on this repository's Security tab. Only you and the maintainers can see the report. If you have no GitHub account, email [info@piggygang.net](mailto:info@piggygang.net) with "security" in the subject.

A report should have:

- the commit
- the instruction's check, or the file
- what an attacker gains: a piggy that isn't theirs, a new piggy without the two burns, or a say over Piggy Gang's collection
- how to reproduce it, best as a failing test ([README](README.md#test)), or as transactions on a local validator

You get a first reply within 5 working days. Please keep the report private until a fix is out.

## Scope

- **In this repository:** the program, its mint table, its IDL, and the scripts and workflows. [docs/design.md](docs/design.md) has what the program defends and whom it trusts, and [docs/migrate.md](docs/migrate.md) every check and what it leaves to the programs it calls.
- **Elsewhere:** the indexer API ([api.indexer.piggygang.net](https://api.indexer.piggygang.net/v1/collections)) and the web apps aren't in this repository. Email a report about them to [info@piggygang.net](mailto:info@piggygang.net), as [the organization's policy](https://github.com/piggygang/.github/blob/main/SECURITY.md) says.
