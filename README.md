# prlint

Lint pull requests against org policy: metadata rules and body template.

## Install

- In a workflow, use the action (see [Action](#action)); nothing to install.
- With cargo: `cargo install --git https://github.com/shikanime-x/prlint`.
- With Nix from a checkout: `nix run .#prlint -- --help`. The flake also
  builds the container image as `.#prlint-image` on Linux.

## Configuration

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
- `metadata.title.matches-commit-subject`: when `true` and the pull request
  has exactly one commit, the PR title must equal that commit's subject.
  A pull request with several commits is not checked.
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
- `metadata.issue.required`: when `true`, the pull request must close an
  issue.
- `body.template`: where the required body sections come from. `repo` uses
  the repository template when one exists and falls back to the org default;
  `org` always uses the org default.
- `body.sections.min-length`: minimum number of characters a body section
  must hold, keyed by the heading text (`Why`) or by the marked heading
  (`# Why`). A section without an entry has no minimum.

The body rules compare the PR body with the resolved template:

- The required sections are the headings of the template itself, verbatim
  (same `#` level and text) and in the same order. `body/sections/missing`
  names an absent section, `body/sections/order` one that comes too late.
- The content of a section is the text below its heading up to the next
  required heading; sub-headings count towards it. HTML comments are
  stripped, and content that is empty or exactly the template placeholder
  fails `body/sections/empty`. Placeholder text copied in front of real
  content is ignored.
- `body/sections/min-length` counts the characters left after that.
- The repository template wins over the org template. A model that carries
  no template at all skips the body rules: `lint` then reports metadata
  findings only.

## Action

`action.yml` runs the `ghcr.io/shikanime-x/prlint` image, which fetches the
pull request of the event, lints it and exposes the findings:

```yaml
      - id: prlint
        uses: shikanime-x/prlint@v0
        with:
          config: prlint.hujson
          format: github
```

- `config`: path to the policy file, relative to the repository root.
- `format`: `text`, `json` or `github`. The action defaults to `github`,
  which annotates the run; the CLI defaults to `text`.
- `findings` output: the findings as a JSON array, the `json` format below,
  `[]` when the pull request passes. The step fails on findings, so a later
  step that reads `${{ steps.prlint.outputs.findings }}` needs
  `continue-on-error: true` on the prlint step.

The action passes `GITHUB_TOKEN: ${{ github.token }}` to its container
itself; a workflow passes no `env`. The image needs read access to the
repository and its org default. The step exits 1 on findings, 2 on a
missing or invalid policy, an unreadable event or a failed fetch.

## CLI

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

`prlint lint --config <policy> --input <file>` applies the `metadata` and
`body` rules to that model. `--input -` reads standard input, so the two
commands compose:

```console
$ prlint fetch --repo shikanime-x/prlint --pr 18 | prlint lint --input -
metadata/issue/required: no issue is closed by the pull request
$ echo "exit $?"
exit 1
```

Without `--input`, `lint` only validates the policy and prints
`ok: policy loaded`. Every broken rule is one finding named by its rule id;
a pattern that is empty or does not compile is a policy error (exit 2)
reported with its path.

`--format` selects the reporter:

- `text` (default): `rule: message` per finding, or
  `rule file:line: message` when the finding has a location;
  `ok: no findings` when the pull request passes.
- `json`: the findings as a JSON array of `{ rule, message, location }`,
  `location` being `{ file, line }` and present only when known.
- `github`: one `::error file=PATH,line=N,title=RULE::MESSAGE` workflow
  command per finding, without the `file=` and `line=` properties when the
  finding has no location, and nothing when the pull request passes. Body
  findings point at the pseudo-file `pull_request_body.md`, which does not
  exist in the repository, so they carry no `file=` and `line=` properties
  and spell the location in the message instead:
  `::error title=body/sections/empty::pull_request_body.md:3: section ...`.
  `%`, `:`, `,` and line breaks are escaped in the command.

Exit codes: 0 without a finding, 1 with findings, 2 on an input or config
error.

The rule ids follow the policy keys: `metadata/title/max-length`,
`metadata/title/pattern`, `metadata/title/forbid-prefix`,
`metadata/title/matches-commit-subject`, `metadata/labels/required`,
`metadata/labels/forbidden`, `metadata/size/max-files`,
`metadata/size/max-additions`, `metadata/size/max-deletions`,
`metadata/issue/required`, `body/template/missing`, `body/sections/missing`,
`body/sections/order`, `body/sections/empty` and `body/sections/min-length`.
