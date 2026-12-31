#!/usr/bin/env bash
# Re-run a failed run of .github/workflows/release.yml when the ONLY thing that failed is that GitHub gave a job no
# runner. usage: release-retry.sh <run-id>   (called by .github/workflows/release-retry.yml)
#
# GitHub cancels a job that gets no macOS runner within 15 minutes, and the run then ends as a failure: every failed
# release run from 2026-12-14 to 2026-12-24 was one of these. Such a job is `cancelled` with runner id 0 and no step.
# Anything else (a failed step, a job stopped while it ran, a run cancelled by hand) is not re-run.
#
# It waits for each re-run and decides again itself. The end of a re-run also triggers `workflow_run` again (seen on
# run 51635356503, 2026-12-24; GitHub's docs do not say it): that copy waits in the run's concurrency group and then
# finds nothing to do, because the state is read from the API each time. Tests: scripts/test-release-ci.sh.
set -euo pipefail

run="${1:?usage: release-retry.sh <run-id>}"
repo="${GITHUB_REPOSITORY:?}"
poll="${RELEASE_RETRY_POLL_SECONDS:-60}"
MAX_ATTEMPT=3 # the first run and two re-runs
MAX_POLLS=90  # at 60 s: 15 minutes without a runner, or a wait in the queue and the build (up to an hour on a Mac)

stop() { echo "release-retry: run $run: $1"; exit 0; }

while :; do
  # `-` for a missing value: `read` joins empty fields when the separator is a tab
  info="$(gh api "repos/$repo/actions/runs/$run" \
    --jq '[.status, .conclusion // "-", .run_attempt, .event, .head_branch // "-", .head_sha, .path] | map(tostring) | join("\t")')"
  IFS=$'\t' read -r status conclusion attempt event branch sha path <<<"$info"

  [[ "$path" == .github/workflows/release.yml && "$event" == push && "$branch" == master ]] ||
    stop "not a master push of release.yml ($event, $branch, $path)"
  [[ "$status" == completed ]] || stop "attempt $attempt is $status"
  [[ "$conclusion" == failure ]] || stop "attempt $attempt ended as $conclusion"

  bad="$(gh api "repos/$repo/actions/runs/$run/attempts/$attempt/jobs?per_page=100" --jq '
    [.jobs[] | select(.conclusion != "success" and .conclusion != "skipped")]
    | if length > 0 and all(.[]; .conclusion == "cancelled" and (.runner_id // 0) == 0 and (.steps | length) == 0)
      then "no-runner" else "other" end')"
  [[ "$bad" == no-runner ]] || stop "attempt $attempt failed for another reason than a missing runner"

  if ((attempt >= MAX_ATTEMPT)); then
    echo "::warning::release: no runner in $attempt attempts; dev keeps its previous build"
    stop "no re-run left"
  fi
  # An older commit must not be published over a newer one.
  head="$(gh api "repos/$repo/commits/master" --jq .sha)"
  [[ "$sha" == "$head" ]] || stop "master has moved on to $head"

  echo "release-retry: run $run: attempt $attempt got no runner, starting attempt $((attempt + 1))"
  gh api -X POST "repos/$repo/actions/runs/$run/rerun-failed-jobs" --silent

  ended=
  for ((i = 0; i < MAX_POLLS; i++)); do
    sleep "$poll"
    state="$(gh api "repos/$repo/actions/runs/$run" --jq '"\(.status) \(.run_attempt)"')"
    [[ "$state" == "completed $((attempt + 1))" ]] && { ended=1; break; }
  done
  [[ -n "$ended" ]] || { echo "release-retry: run $run: attempt $((attempt + 1)) has not ended ($state)" >&2; exit 1; }
done
