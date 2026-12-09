# prlint

Lint pull requests against org policy: metadata rules and body template.

## Usage

Build the binary and list the commands:

```console
cargo build
./target/debug/prlint --help
./target/debug/prlint --version
```

`prlint lint` reads a policy file, rejects an unknown or mistyped key, and
exits 0 once the file loads:

```console
$ ./target/debug/prlint lint --config prlint.hujson
ok: policy loaded
```

`--format` selects the reporter (`text`, `json` or `github`) for the findings
the lint rules emit. The rules land with the next units; until then `lint`
only validates the policy.

`prlint fetch` prints a pull request and its resolved template as JSON. It
reads `GITHUB_TOKEN`, honors `HTTPS_PROXY`, and takes a GitHub event file or
a repository and a pull request number:

```console
./target/debug/prlint fetch --event-file "$GITHUB_EVENT_PATH"
./target/debug/prlint fetch --repo shikanime-x/ghvfs --pr 24
```

The model carries the title, body, labels, draft flag, base and head refs,
additions, deletions, changed files, commit subjects and closing issues.
`template` is the repository template, searched in `.github/`, the root and
`docs/`; when the repository has none it is the org default from
`<org>/.github`, which `org_template` always reports. No template anywhere
is an error, never an empty string.

## Policy

`prlint.hujson` at the repository root is the policy. It is JSON with
comments and trailing commas allowed. Every key below is required, an
unknown key is rejected with its path, and a mistyped value is rejected with
its path.

- `metadata.title.max-length`: highest number of characters a PR title may
  have.
- `metadata.title.pattern`: regular expression a PR title must match. The
  shipped pattern asks for a capital first letter and no trailing period.
- `metadata.title.forbid-prefix`: regular expression a PR title must not
  match. The shipped pattern forbids conventional-commit prefixes such as
  `feat:` or `fix(core)!:`.
- `metadata.title.matches-commit-subject`: when `true`, the PR title must
  equal the subject of every commit in the pull request.
- `metadata.labels.required`: at least one of these labels must be present
  on the pull request.
- `metadata.labels.forbidden`: none of these labels may be present on the
  pull request.
- `metadata.size.max-files`: highest number of files a pull request may
  change.
- `metadata.size.max-additions`: highest number of added lines a pull
  request may have.
- `metadata.size.max-deletions`: highest number of deleted lines a pull
  request may have.
- `metadata.issue.required`: when `true`, the pull request must close or
  reference an issue.
- `body.template`: where the required body sections come from. `repo` uses
  the repository template when one exists and falls back to the org default;
  `org` always uses the org default.
- `body.sections.min-length`: minimum number of characters each body
  section must hold below its heading, keyed by the section heading.

The required body sections are the headings of the pull request template
itself, verbatim and in order; `body.sections.min-length` only sets how much
text each one needs.
