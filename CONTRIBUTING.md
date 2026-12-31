# Contributing

Use English for code, documentation, issues, pull requests, and commit messages.
Commit messages and pull request titles follow Conventional Commits. Name
branches by purpose, for example `feat/ets-import` or `fix/discovery-timeout`.

Install the repository hooks once after cloning:

```sh
lefthook install
```

The hooks require `lefthook` and `gitleaks`; CI repeats their checks. The
initial repository bootstrap was the only direct commit to `main`. Submit
subsequent work through a pull request.

The `justfile` provides the usual local gates. `just check` runs formatting,
Clippy, tests, and dependency policy checks. `just fmt` applies formatting.
These targets do not require the optional release licence generator.

Before submitting a change, run:

```sh
just check
```

Release packages also carry full Rust crate licence texts generated from the
locked dependency graph. With cargo-about 0.9.2 available, run `just licenses`
to create the ignored local file `licenses/THIRD-PARTY-LICENSES.txt`. CI and
the release workflow run the same generator and verify that the generated file
is present in packaged outputs. Ordinary local builds do not need cargo-about.

Substantial work is tracked against [the initiative plan](docs/plans/devknx.md).
Its acceptance criteria are authoritative; issues record implementation state.
Do not include real ETS exports, bus captures, gateway credentials, or building
metadata in an issue or a test fixture.

When adding or removing a user-facing CLI or GUI operation, update the
[capability registry](src/capabilities.rs), its source anchor, and any
intentional cross-surface gap. The registry test rejects missing anchors and
unrecorded or stale differences. It describes the full build; it cannot infer
which controls conditional compilation excludes from a particular binary.

## Contribution licence

You license your contributions to everyone under
[Apache-2.0](licenses/Apache-2.0.txt) and retain your copyright. Apache-2.0
allows reuse under its terms, including in proprietary products. The project
as a whole is distributed under [GPL-3.0-only](LICENSE).

Read the full [English Contribution Licence](CONTRIBUTION-LICENSE.md) and the
[German version](CONTRIBUTION-LICENSE.de.md) before submitting code.

1. As an external pull request author, commit author, or named co-author,
   post the exact declaration as an unedited top-level comment from your own
   GitHub account.

   `I accept CONTRIBUTION-LICENSE v1 and license my contribution to this pull request under Apache-2.0.`

2. Sign off on every commit containing your material using `git commit -s`.
   Every named co-author adds a matching `Signed-off-by:` trailer. Use an
   email address GitHub links to your account for the commit or co-author
   trailer. If the check reports an unlinked author, correct the attribution
   and push again.
3. Identify third-party and AI-assisted material, including applicable sources
   and licences. Obtain permission for employer-owned or confidential material
   before submission.

GitHub requires the `contribution-licence/v1` status to pass before merging into
`main`. The check runs on pull request updates and when comments are posted,
edited, or deleted. To fix a typo in a declaration, post a fresh comment.
The check verifies GitHub's author attribution and reports on the current
pull request head. Use a unique head commit for each open pull request.
The project owner and approved project bots are exempt for their own work on
same-repository pull requests. External authors on those pull requests still
need their own declarations and sign-offs.

For distributions that include Apache-2.0 contributions, include the
[Apache-2.0 licence text](licenses/Apache-2.0.txt) and preserve applicable
notices as required by section 4 of that licence.
