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

`--format` selects the reporter for the findings the rules emit: `text`
prints `rule: message` per finding, `json` prints the findings as a JSON
array and `github` prints one `::error` workflow command per finding.

`prlint lint --input <file.json>` applies the `metadata` rules to a pull
request model as `prlint fetch` prints it. Every broken rule is one finding
named by its rule id; `lint` exits 0 without a finding and 1 otherwise.
Without `--input`, `lint` only validates the policy.

```console
$ ./target/debug/prlint fetch --repo shikanime-x/prlint --pr 12 > pr.json
$ ./target/debug/prlint lint --input pr.json; echo "exit $?"
metadata/issue/required: no issue is closed by the pull request
exit 1
```

The rule ids follow the policy keys: `metadata/title/max-length`,
`metadata/title/pattern`, `metadata/title/forbid-prefix`,
`metadata/title/matches-commit-subject`, `metadata/labels/required`,
`metadata/labels/forbidden`, `metadata/size/max-files`,
`metadata/size/max-additions`, `metadata/size/max-deletions` and
`metadata/issue/required`. `matches-commit-subject` applies to a pull
request with a single commit, whose subject the title must equal. A
pattern that is empty or does not compile is a policy error (exit 2)
reported with its path. The body rules are not applied by `lint` yet.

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
- A heading the template does not have is reported as
  `body/sections/unexpected`; this is the default behaviour, no policy key.

The required body sections are the headings of the pull request template
itself, verbatim and in order; `body.sections.min-length` only sets how much
text each one needs.

<!-- arm smoke -->
