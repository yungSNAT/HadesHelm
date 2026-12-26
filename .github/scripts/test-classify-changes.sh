#!/usr/bin/env bash
set -euo pipefail

SCRIPT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
CLASSIFIER="$SCRIPT_DIR/classify-changes.sh"
# shellcheck source=.github/scripts/classify-changes.sh
source "$CLASSIFIER"

TMP_ROOT="$(mktemp -d)"
trap 'rm -rf "$TMP_ROOT"' EXIT

assert_eq() {
  local label="$1" got="$2" want="$3"
  if [[ "$got" != "$want" ]]; then
    echo "FAIL: $label (got=$got want=$want)" >&2
    exit 1
  fi
}

assert_paths() {
  local label="$1" want="$2"
  shift 2
  local list_file="$TMP_ROOT/list"
  : > "$list_file"
  local p
  for p in "$@"; do
    printf '%s\0' "$p" >> "$list_file"
  done
  assert_eq "$label" "$(classify_stream "$list_file")" "$want"
}

git_clean() {
  git -c commit.gpgsign=false -c core.hooksPath=/dev/null "$@"
}

run_classifier_in() {
  local dir="$1" event="$2" checkout="$3" base="$4" head="$5"
  local out_file="$TMP_ROOT/github_output"
  : > "$out_file"
  (
    cd "$dir"
    GITHUB_OUTPUT="$out_file" EVENT_NAME="$event" CHECKOUT_OUTCOME="$checkout" \
      BASE_SHA="$base" HEAD_SHA="$head" bash "$CLASSIFIER"
  )
  cat "$out_file"
}

test_stream_allowlist() {
  local empty_file="$TMP_ROOT/empty"
  : > "$empty_file"
  assert_eq "empty stream fails closed" "$(classify_stream "$empty_file")" "true"
  assert_eq "empty register stream fails closed" "$(classify_register "$empty_file")" "true"
  local reg_list="$TMP_ROOT/reg_list"
  printf '%s\0' "site/index.html" "docs/plan.md" "tests/cli.rs" > "$reg_list"
  assert_eq "site+docs+tests skips register" "$(classify_register "$reg_list")" "false"
  printf '%s\0' "src/lib.rs" > "$reg_list"
  assert_eq "src edit runs register" "$(classify_register "$reg_list")" "true"
  printf '%s\0' "build.rs" > "$reg_list"
  assert_eq "build.rs edit runs register" "$(classify_register "$reg_list")" "true"
  printf '%s\0' "Cargo.lock" > "$reg_list"
  assert_eq "Cargo.lock edit runs register" "$(classify_register "$reg_list")" "true"
  printf '%s\0' "registry/au/example.toml" > "$reg_list"
  assert_eq "registry edit runs register" "$(classify_register "$reg_list")" "true"
  printf '%s\0' "xtask/src/main.rs" > "$reg_list"
  assert_eq "xtask edit runs register" "$(classify_register "$reg_list")" "true"
  printf '%s\0' ".github/workflows/ci.yml" > "$reg_list"
  assert_eq "ci.yml edit runs register" "$(classify_register "$reg_list")" "true"
  printf '%s\0' "docs/../registry/au/a.toml" > "$reg_list"
  assert_eq "unsafe path runs register" "$(classify_register "$reg_list")" "true"
  assert_paths "allowed docs" "false" SECURITY.md docs/provenance.md \
    skills/hadeshelm/SKILL.md .github/assets/banner.svg .github/assets/badges/rust.svg
  assert_paths "mixed docs and code" "true" SECURITY.md src/main.rs
  local p
  for p in VERSION RELEASE_NOTES.md README.md llms.txt docs/plan.md site/index.html registry/README.md \
    LICENSE-DATA .github/workflows/ci.yml .github/scripts/classify-changes.sh; do
    assert_paths "excluded $p" "true" "$p"
  done
}

test_stream_unsafe_paths() {
  local p
  for p in "" "/README.md" "README.md/" ".github//assets/a.svg" ".github/assets/../workflows/ci.yml" \
    ".github/assets/./a.svg" ".github/assets/con.svg" ".github/assets/CON.svg" \
    ".github/assets/aux/a.svg" ".github/assets/prn.svg" ".github/assets/nul.svg" \
    ".github/assets/conin\$.svg" ".github/assets/CONOUT\$.svg" ".github/assets/com0.svg" ".github/assets/lpt0.svg" \
    ".github/assets/com1.svg" ".github/assets/LPT9.svg" ".github/assets/con .svg" \
    $'.github/assets/com\xc2\xb9.svg' $'.github/assets/lpt\xc2\xb2.svg' $'.github/assets/com\xc2\xb3.svg' \
    ".github/assets/dir./a.svg" ".github/assets/dir /a.svg" ".github/assets/a.svg " \
    ".github/assets/a:b.svg" ".github/assets/a<b.svg" ".github/assets/a>b.svg" \
    '.github/assets/a"b.svg' '.github/assets/a\b.svg' ".github/assets/a|b.svg" \
    ".github/assets/a?b.svg" ".github/assets/a*b.svg" \
    $'.github/assets/a\nb.svg' $'.github/assets/a\rb.svg' $'.github/assets/a\tb.svg' \
    $'.github/assets/a\x01b.svg' $'.github/assets/a\x7fb.svg'; do
    assert_paths "unsafe path rejected" "true" "$p"
  done
}

init_fixture_repo() {
  local repo="$1"
  mkdir -p "$repo/docs" "$repo/src"
  git_clean -C "$repo" init -q -b main
  git_clean -C "$repo" config user.email test@example.com
  git_clean -C "$repo" config user.name Test
  echo "base" > "$repo/SECURITY.md"
  echo "base" > "$repo/docs/plan.md"
  echo "base" > "$repo/src/lib.rs"
  git_clean -C "$repo" add .
  git_clean -C "$repo" commit -q -m "base"
  git_clean -C "$repo" rev-parse HEAD
}

test_git_error_paths() {
  local repo="$1" base_sha="$2"
  local both_true=$'code=true\nregister=true'
  assert_eq "push event" "$(run_classifier_in "$repo" push skipped "" "")" "$both_true"
  assert_eq "workflow_dispatch" "$(run_classifier_in "$repo" workflow_dispatch skipped "" "")" "$both_true"
  assert_eq "schedule event" "$(run_classifier_in "$repo" schedule skipped "" "")" "$both_true"
  assert_eq "checkout failure" "$(run_classifier_in "$repo" pull_request failure "" "")" "$both_true"
  assert_eq "non-git dir" "$(run_classifier_in "$TMP_ROOT" pull_request success "$base_sha" "$base_sha")" "$both_true"
  assert_eq "invalid sha" "$(run_classifier_in "$repo" pull_request success deadbeef cafebabe)" "$both_true"

  git_clean -C "$repo" checkout -q -b pr-empty "$base_sha"
  git_clean -C "$repo" commit -q --allow-empty -m "empty"
  local empty_sha
  empty_sha="$(git_clean -C "$repo" rev-parse HEAD)"
  assert_eq "empty commit" "$(run_classifier_in "$repo" pull_request success "$base_sha" "$empty_sha")" "$both_true"
}

test_git_diff_paths() {
  local repo="$1" base_sha="$2"
  git_clean -C "$repo" checkout -q -b pr-cherry "$base_sha"
  echo "same code" >> "$repo/src/lib.rs"
  echo "doc edit" >> "$repo/SECURITY.md"
  git_clean -C "$repo" commit -q -am "code and doc"
  local pr_cherry moved_base pr_doc pr_plan
  pr_cherry="$(git_clean -C "$repo" rev-parse HEAD)"

  git_clean -C "$repo" checkout -q main
  echo "same code" >> "$repo/src/lib.rs"
  git_clean -C "$repo" commit -q -am "main got code"
  moved_base="$(git_clean -C "$repo" rev-parse HEAD)"

  git_clean -C "$repo" checkout -q -b merge-cherry "$moved_base"
  git_clean -C "$repo" merge -q --no-ff pr-cherry -m "merge cherry"
  assert_eq "cherry-pick merge catches code" "$(run_classifier_in "$repo" pull_request success "$moved_base" "$pr_cherry")" $'code=true\nregister=true'

  git_clean -C "$repo" checkout -q -b pr-doc "$base_sha"
  echo "only doc" >> "$repo/SECURITY.md"
  git_clean -C "$repo" commit -q -am "only doc"
  pr_doc="$(git_clean -C "$repo" rev-parse HEAD)"
  assert_eq "fallback docs-only" "$(run_classifier_in "$repo" pull_request success "$base_sha" "$pr_doc")" $'code=false\nregister=false'

  git_clean -C "$repo" checkout -q -b merge-doc "$moved_base"
  git_clean -C "$repo" merge -q --no-ff pr-doc -m "merge doc"
  assert_eq "merge docs-only onto moved main" "$(run_classifier_in "$repo" pull_request success "$moved_base" "$pr_doc")" $'code=false\nregister=false'

  git_clean -C "$repo" checkout -q -b pr-plan "$base_sha"
  echo "plan edit" >> "$repo/docs/plan.md"
  git_clean -C "$repo" commit -q -am "plan edit"
  pr_plan="$(git_clean -C "$repo" rev-parse HEAD)"
  assert_eq "docs/plan.md runs full CI without register" "$(run_classifier_in "$repo" pull_request success "$base_sha" "$pr_plan")" $'code=true\nregister=false'
}

test_stream_allowlist
test_stream_unsafe_paths
FIXTURE_REPO="$TMP_ROOT/repo"
BASE_COMMIT="$(init_fixture_repo "$FIXTURE_REPO")"
test_git_error_paths "$FIXTURE_REPO" "$BASE_COMMIT"
test_git_diff_paths "$FIXTURE_REPO" "$BASE_COMMIT"
echo "classify-changes tests passed"
