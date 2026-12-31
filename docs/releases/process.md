# Rust release process

The Rust program and interface have independent versions and component tags.
Each component's manifest is authoritative; matching version numbers do not
imply a shared release history or require lockstep releases.

| Component | Version source | Initial version | Tag | Distribution |
| --- | --- | --- | --- | --- |
| Ephemeral SPL Token program | `program/Cargo.toml` | `0.1.0` | `ephemeral-token-program@vX.Y.Z` | GitHub Release only |
| Ephemeral SPL interface | `interface/Cargo.toml` | `0.1.0` | `ephemeral-spl-interface@vX.Y.Z` | GitHub Release and `ephemeral-spl-interface` on crates.io |

The existing `ephemeral-spl-api@v0.1.0` tag is a historical source release.
Keep it unchanged; use `ephemeral-spl-interface@vX.Y.Z` for future interface
releases. The crate's first crates.io release can use the version in
`interface/Cargo.toml` independently of the program version.

## Prepare a release

1. Start from an up-to-date `main` branch and create a `release/vX.Y.Z` branch.
2. Open a release pull request for the program, interface, or both. Bump only
   the manifest and `Cargo.lock` entry for each component being released. If
   both are released together, their versions may differ; the branch name does
   not define either component's version.
3. Write release notes describing behavior changes, compatibility requirements,
   and the previous release for each component.
4. Require the existing CI checks and the interface package dry run to pass.

The release workflow runs interface checks and `cargo publish --dry-run` when an
interface release branch changes the interface. Manually dispatched runs are
also dry-run only. These checks never upload a crate.

## Tag and publish the interface

After merging the release pull request, create an annotated
`ephemeral-spl-interface@v<version>` tag at the exact merged commit and push it.
Tag CI verifies that the tag version matches `interface/Cargo.toml`, that the
tagged commit is reachable from `main`, and that the packaged crate passes the
interface checks and `cargo publish --dry-run`.

Create a GitHub Release for the pushed tag with
`gh release create --verify-tag --target main`. Publishing that GitHub Release
starts the interface release workflow, which repeats the tag and source checks,
runs the interface checks, then publishes `ephemeral-spl-interface` to
crates.io. The workflow uses the repository's `CRATES_TOKEN` secret. A real
crates.io upload can only be triggered by publishing a matching GitHub Release.

## Release the program

The program crate has `publish = false` and is never published to crates.io.
Deploy it through the separate [program upgrade process](../upgrades.md). After
deployment, create an annotated `ephemeral-token-program@v<version>` tag at the
exact source commit that produced the deployed program and create its GitHub
Release. Tag CI checks the tag against `program/Cargo.toml` and verifies that
the commit is reachable from `main`; it does not publish a crate.

Program release notes should record the cluster, program ID, deployed source
commit, verified executable hash, and verification evidence when available. A
source tag records the code revision; it does not by itself prove that the
program is deployed or that its executable matches the deployed binary.
