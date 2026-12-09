#!/usr/bin/env bash
set -o errexit
set -o nounset
set -o pipefail

config="${INPUT_CONFIG:-prlint.hujson}"
format="${INPUT_FORMAT:-github}"

if [ -z "${GITHUB_EVENT_PATH:-}" ]; then
	echo "prlint: GITHUB_EVENT_PATH is not set" >&2
	exit 2
fi

work="$(mktemp -d "${RUNNER_TEMP:-${TMPDIR:-${HOME:-.}}}/prlint.XXXXXX")"
trap 'rm -rf "$work"' EXIT

status=0
prlint fetch --event-file "$GITHUB_EVENT_PATH" >"$work/pull_request.json" || status=$?
if [ "$status" -ne 0 ]; then
	exit 2
fi

status=0
prlint lint --config "$config" --input "$work/pull_request.json" --format json >"$work/findings.json" || status=$?
if [ "$status" -eq 2 ]; then
	exit 2
fi

if [ -n "${GITHUB_OUTPUT:-}" ]; then
	printf 'findings=%s\n' "$(cat "$work/findings.json")" >>"$GITHUB_OUTPUT"
fi

status=0
prlint lint --config "$config" --input "$work/pull_request.json" --format "$format" || status=$?
exit "$status"
