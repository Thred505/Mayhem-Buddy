#!/usr/bin/env bash
# Tests for scripts/data-preview.sh, on temp clones of this repo with fake cargo, curl, gh and augur-data
# first on PATH, and a git that logs every call before it runs the real one. No network; no tags or history
# needed from this checkout, and the fixture's sources and record come from its own data, so the suite runs
# the same on CI's shallow checkout and on a Data build's new data. The cases run in four lanes at once, each
# case on its own copy of one fixture clone. Run: bash scripts/data-preview-test.sh
set -uo pipefail
here=$(cd "$(dirname "$0")" && pwd)
repo=$(cd "$here/.." && pwd)
fix="$here/testdata/data-action"
tmp=$(mktemp -d)
finished=""
# On an exit before the end: stop the lanes still running (bash's own list) and the signal cases' previews not
# yet waited for (live.<pid>), each a process group of its own. One that has ended is never signalled, as its
# number may be in use again. TERM first so the scripts' own traps clean up, KILL what is left after 3 s. Then
# the temp dir goes. Its stderr goes too, as bash reports each lane it stopped.
done_() {
  local g i alive gs=()
  if [[ -z $finished ]]; then
    jobs -rp > "$tmp/running"
    mapfile -t gs < <(cat "$tmp/running" "$tmp"/live.*)
    for g in ${gs[@]+"${gs[@]}"}; do kill -TERM -- "-$g"; done
    for ((i = 0; i < 30; i++)); do
      alive=""
      for g in ${gs[@]+"${gs[@]}"}; do kill -0 -- "-$g" && alive=1; done
      [[ -n $alive ]] || break
      sleep 0.1
    done
    for g in ${gs[@]+"${gs[@]}"}; do kill -KILL -- "-$g"; done
  fi
  chmod -R u+rwx "$tmp"
  rm -rf "$tmp"
} 2> /dev/null
trap done_ EXIT
trap 'exit 130' INT
trap 'exit 143' TERM
trap 'exit 129' HUP
passed=0
failed=0
ok() { passed=$((passed + 1)); }
not_ok() {
  failed=$((failed + 1))
  printf 'not ok: %s\n' "$1"
  [[ -z ${2:-} ]] || printf '%s\n' "$2" | head -30
}
# expect <name> <got> <want> [detail]: ok when they match.
expect() {
  if [[ $2 == "$3" ]]; then ok; else not_ok "$1 (got '$2', wanted '$3')" "${4:-}"; fi
}
# has <name> <file> <fixed text>: ok when the file holds the text.
has() {
  if grep -qF -- "$3" "$2" 2> /dev/null; then ok; else not_ok "$1" "$(cat "$2" 2> /dev/null)"; fi
}
# lacks <name> <file> <fixed text>: ok when the file doesn't hold the text.
lacks() {
  if grep -qF -- "$3" "$2" 2> /dev/null; then not_ok "$1" "$(cat "$2")"; else ok; fi
}
# check <name> <command...>: ok when the command succeeds.
check() {
  local name=$1
  shift
  if "$@" > /dev/null 2>&1; then ok; else not_ok "$name"; fi
}
g=(git -c user.name=t -c user.email=t@example.com -c commit.gpgsign=false -c tag.gpgsign=false)
real_git=$(command -v git)

# --- fakes ---------------------------------------------------------------------------------------
fakes="$tmp/fakes"
# shellcheck source=scripts/testdata/data-build-fakes.sh
source "$here/testdata/data-build-fakes.sh"
data_build_fakes "$fakes" "$fix" || exit 1
# The four indexes, served from FAKE_IX; FAKE_CURL_FAIL names one that fails. Options are skipped as curl reads them.
cat > "$fakes/curl" << 'SH'
#!/usr/bin/env bash
out="" url=""
while (($#)); do
  case $1 in
    -o) out=$2 && shift 2 ;;
    -A | --max-time | --max-filesize | --proto | --proto-redir | --retry | --retry-delay | --retry-max-time) shift 2 ;;
    -*) shift ;;
    *) url=$1 && shift ;;
  esac
done
case $url in
  */aramhex-data/main/latest.json) f=aramhex.json ;;
  */data/versions.json) f=aramkit.json ;;
  */api/versions.json) f=ddragon.json ;;
  */content-metadata.json) f=cdragon.json ;;
  *) exit 22 ;;
esac
[[ ,${FAKE_CURL_FAIL:-}, != *,$f,* ]] || exit 22
cp "$FAKE_IX/$f" "$out"
SH
# gh: logs and fails; the preview makes no GitHub call, so the log stays empty.
# shellcheck disable=SC2016 # the fake's own text, expanded when it runs
printf '#!/usr/bin/env bash\necho "gh $*" >> "$FAKE_GHLOG"\nexit 1\n' > "$fakes/gh"
# ssh: logs and fails, so a base check over ssh reads nothing and reaches no network.
# shellcheck disable=SC2016 # the fake's own text, expanded when it runs
printf '#!/usr/bin/env bash\necho "ssh $*" >> "${FAKE_SSHLOG:-/dev/null}"\nexit 255\n' > "$fakes/ssh"
# git: logs each call's subcommand and the word after it, then runs the real git. FAKE_GIT_FAIL=<sub>-<next>
# fails that call; with FAKE_GIT_FAIL_ONCE=<file>, only the first time (the file marks it). FAKE_GIT_FAIL_AFTER=
# <sub>-<next> runs that call, then fails it, as a remove that takes off the entry and then can't delete a file.
cat > "$fakes/git" << SH
#!/usr/bin/env bash
a=("\$@")
i=0
while ((i < \${#a[@]})); do
  case \${a[i]} in
    -C | -c) i=\$((i + 2)) ;;
    --git-dir=* | --work-tree=* | --no-pager | -P) i=\$((i + 1)) ;;
    *) break ;;
  esac
done
sub=\${a[i]:-} next=\${a[i + 1]:-}
printf '%s %s\n' "\$sub" "\$next" >> "\${FAKE_GITLOG:-/dev/null}"
if [[ -n \${FAKE_GIT_FAIL:-} && \$FAKE_GIT_FAIL == "\$sub-\$next" ]] &&
  ! [[ -n \${FAKE_GIT_FAIL_ONCE:-} && -e \$FAKE_GIT_FAIL_ONCE ]]; then
  [[ -z \${FAKE_GIT_FAIL_ONCE:-} ]] || : > "\$FAKE_GIT_FAIL_ONCE"
  echo "fatal: failing on purpose" >&2
  exit 1
fi
if [[ -n \${FAKE_GIT_FAIL_AFTER:-} && \$FAKE_GIT_FAIL_AFTER == "\$sub-\$next" ]]; then
  "$real_git" "\$@"
  echo "fatal: failing after the call, on purpose" >&2
  exit 1
fi
exec "$real_git" "\$@"
SH
chmod +x "$fakes"/*

# mkix <dir> <clone> [aramhex seq offset] [bands true|false]: the four indexes as the sources would serve
# them for the clone's own data, so the check reads nothing moved; an offset or bands false moves AramHex.
mkix() {
  python3 -I - "$@" << 'PY'
import json, os, sys
d, c = sys.argv[1], sys.argv[2]
off = int(sys.argv[3]) if len(sys.argv) > 3 else 0
bands = (sys.argv[4] if len(sys.argv) > 4 else "true") == "true"
s = json.load(open(f"{c}/data/starter.json", encoding="utf-8"))
k = json.load(open(f"{c}/data/sources/aramkit.json", encoding="utf-8"))
mm = ".".join(k["ddragon"].split(".")[:2])
os.makedirs(d, exist_ok=True)
def w(name, v):
    with open(f"{d}/{name}", "w", encoding="utf-8") as f:
        json.dump(v, f)
w("aramhex.json", {"patch": s["patch"], "seq": s["aramhex_seq"] + off, "bands": bands, "mode": "normal", "files": {}})
w("aramkit.json", {"latest": mm, "versions": [{"version": mm, "dataPath": k["data_path"]}]})
w("ddragon.json", [k["ddragon"]])
w("cdragon.json", {"version": f"{mm}.1+branch.test"})
PY
}

# --- the base fixture, made once -----------------------------------------------------------------
# A shallow clone of this checkout on a branch called main, with this tree's scripts and data/ (in a Data
# build, the data it just made). The digest's rule is set to the code's, so a commit that bumps RULE reads
# nothing moved here too. Then the inputs record, two tags as the check job needs, and a bare origin.
base="$tmp/base"
setup() {
  "${g[@]}" clone -q --depth 1 --no-tags "file://$repo" "$base" || return 1
  cd "$base" || return 1
  "${g[@]}" checkout -qB main || return 1
  cp "$here"/*.sh "$here"/*.py scripts/ || return 1
  rm -rf data && cp -R "$repo/data" data || return 1
  # shellcheck disable=SC2016 # the stub's own text, expanded when it runs
  printf '#!/usr/bin/env bash\necho script-tests >> "$FAKE_LOG"\necho "script-tests: stubbed"\n' > scripts/script-tests.sh
  python3 -I - << 'PY' || return 1
import re
rule = re.search(r"^pub const RULE: u32 = (\d+);$", open("crates/augur-data/src/aramkit.rs").read(), re.M).group(1)
p = "data/sources/aramkit.json"
t = open(p, encoding="utf-8").read()
t2, n = re.subn(r'"rule": *\d+', f'"rule": {rule}', t, count=1)
assert n == 1
open(p, "w", encoding="utf-8").write(t2)
PY
  "${g[@]}" add -A && "${g[@]}" commit -qm fixture || return 1
  python3 -I scripts/data-action.py inputs --write data/sources/inputs.json || return 1
  "${g[@]}" add -A && "${g[@]}" commit -qm record --allow-empty || return 1
  "${g[@]}" tag v0.5.0 && "${g[@]}" tag v0.6.0 && "${g[@]}" remote remove origin || return 1
  # Each case's clone starts as a copy of this one, on main, with the tags and its own bare origin.
  "${g[@]}" clone -q "$base" "$tmp/tpl/repo" && "${g[@]}" -C "$tmp/tpl/repo" checkout -qB main &&
    grep -qx v0.6.0 < <("${g[@]}" -C "$tmp/tpl/repo" tag -l) &&
    "${g[@]}" clone -q --bare "$tmp/tpl/repo" "$tmp/tpl/origin.git"
}
(setup) > "$tmp/setup.log" 2>&1 || {
  echo "could not make the fixture" >&2
  cat "$tmp/setup.log" >&2
  exit 1
}
mkix "$tmp/ix" "$base"

# mk <name>: a copy of the fixture's clone with its own bare origin (a copy costs a tenth of a clone).
mk() {
  local d="$tmp/$1"
  mkdir -p "$d" && cp -a "$tmp/tpl/repo" "$tmp/tpl/origin.git" "$d/" &&
    "${g[@]}" -C "$d/repo" remote set-url origin "$d/origin.git"
}
# commit <name> <file> <text>: appends a line to a file in the clone and commits it.
commit() {
  printf '%s\n' "$3" >> "$tmp/$1/repo/$2" && "${g[@]}" -C "$tmp/$1/repo" commit -qam "$2"
}
# run <name> [VAR=value...] [-- preview args...]: runs the preview in the clone with its own new work dir
# (the last argument, unless the args end in a work dir already: NOWD=1). out.txt has both streams, code.txt
# the exit code, w.txt the work dir. The caller's DATA_TESTS, GITHUB_*, AUGUR_DATA_BIN, git config and ssh env go.
run() {
  local d="$tmp/$1" vars=() k
  shift
  while (($#)) && [[ $1 != -- ]]; do vars+=("$1") && shift; done
  [[ ${1:-} != -- ]] || shift
  k=$(($(cat "$d/runs" 2> /dev/null || echo 0) + 1)) && echo "$k" > "$d/runs"
  local w="$d/w$k"
  echo "$w" > "$d/w.txt"
  local args=("$@")
  [[ -n ${NOWD:-} ]] || args+=("$w")
  (cd "$d/repo/${SUBDIR:-}" && env -u DATA_TESTS -u GITHUB_REPOSITORY -u GH_TOKEN -u GITHUB_TOKEN -u AUGUR_DATA_BIN \
    -u GIT_CONFIG_COUNT -u GIT_SSH -u GIT_SSH_COMMAND PATH="$fakes:$PATH" FAKE_LOG="$d/cargo.log" FAKE_PLACE_BIN=1 FAKE_IX="$tmp/ix" \
    FAKE_GITLOG="$d/git.log" FAKE_GHLOG="$d/gh.log" REAL_GIT="$real_git" CARGO_TARGET_DIR="$d/target" \
    ${vars[@]+"${vars[@]}"} bash "$d/repo/scripts/data-preview.sh" ${args[@]+"${args[@]}"} > "$d/out.txt" 2>&1
  echo $? > "$d/code.txt")
}
code() { cat "$tmp/$1/code.txt"; }
out() { echo "$tmp/$1/out.txt"; }
wd() { cat "$tmp/$1/w.txt"; }
# clean <name>: the clone as the run found it, and no scratch checkout left anywhere.
clean() {
  local d="$tmp/$1/repo"
  [[ -z $(git -C "$d" status --porcelain) ]] && git -C "$d" diff --quiet HEAD &&
    [[ $(git -C "$d" worktree list | wc -l) == 1 ]] && [[ ! -e $(wd "$1")/checkout ]]
}
# no_fetch <name>: the git log has the base check's one ls-remote and no fetch, pull, clone, ls-remote, submodule
# or remote update after it. The push URLs' insteadOf is set after the base check, and would break a later read.
no_fetch() {
  awk 'seen && /^(fetch|pull|clone|ls-remote|submodule) |^remote update/ { bad = 1 }
    /^ls-remote / { seen++ }
    END { exit !(seen == 1 && !bad) }' "$tmp/$1/git.log"
}

# --- the cases: each a function on its own clone(s), named after its first one --------------------------

# alarms <name>: the run's alarm lines, in the order printed.
alarms() { grep '^No .* published for ' "$(out "$1")" | tr '\n' ' '; }
tiers_alarm="No tiers published for 2 days or more. "
list_alarm="No play styles published for 7 days or more. "
# dated <name> <file> <days back>: appends an empty line to a file in the clone and commits it, dated then.
dated() {
  echo >> "$tmp/$1/repo/$2" &&
    GIT_COMMITTER_DATE="$(date -d "$3 days ago" -R)" "${g[@]}" -C "$tmp/$1/repo" commit -qam "$2, $3 days back"
}

# 1. Inputs moved: it builds and publishes, prints the Action's report, and leaves no trace in the clone.
# It also proves the preview's no-push rules: no push, commit or tag on its path, no gh call, and a push
# tried from inside it goes nowhere. The fixture is shallow, so an empty repo a push could reach takes shallow
# updates.
case_moved() {
  local d="$tmp/moved"
  mk moved && commit moved crates/augur-data/src/main.rs "// a line no fake compiles" &&
    "${g[@]}" init -q --bare "$d/elsewhere.git" && "${g[@]}" -C "$d/elsewhere.git" config receive.shallowUpdate true &&
    "${g[@]}" init -q --bare "$d/other.git" &&
    "${g[@]}" init -q "$d/other" && "${g[@]}" -C "$d/other" commit -q --allow-empty -m other &&
    "${g[@]}" -C "$d/other" remote add origin "$d/other.git" && "${g[@]}" -C "$d/repo" config remote.blank.url ""
  run moved GITHUB_REPOSITORY=owner/repo GH_TOKEN=x FAKE_REVIEW_FILE=1 FAKE_PUSH_PROBE="$d/push.exit" \
    FAKE_PUSH_URL="$d/elsewhere.git" FAKE_PUSH_OTHER="$d/other" AUGUR_DATA_BIN=/nonexistent
  expect "inputs moved: exit 0" "$(code moved)" 0 "$(cat "$(out moved)")"
  has "inputs moved: the check's why" "$(out moved)" "Check: the run would build: hand files or data code changed"
  has "inputs moved: publish" "$(out moved)" "Verdict: publish"
  has "inputs moved: the Action's report" "$(out moved)" "### Data build: publish"
  has "inputs moved: the legs not run here" "$(out moved)" \
    "Not run here: the old-loader legs (the run starts them after a publish or pack verdict)."
  lacks "inputs moved: not a tiers-only run" "$(out moved)" "Only the tiers would publish"
  lacks "inputs moved: no list held back" "$(out moved)" "held back"
  has "inputs moved: DATA_AUTOPUBLISH assumed" "$(out moved)" "the run publishes only when DATA_AUTOPUBLISH is true"
  has "inputs moved: the report path" "$(out moved)" "Report: $(wd moved)/report"
  lacks "inputs moved: no Base line" "$(out moved)" "Base:"
  check "inputs moved: the clone is untouched and the scratch checkout gone" clean moved
  check "inputs moved: the built data is kept, one version up" bash -c "
    [[ \$(jq .version '$(wd moved)/data-built/styles.json') == \$((\$(git -C '$tmp/moved/repo' show HEAD:data/styles.json | jq .version) + 1)) ]]"
  check "inputs moved: the review files are kept" test -s "$(wd moved)/review/card-text.md"
  check "inputs moved: the full tests (the workspace, then the suites)" bash -c "
    grep -qx 'test --locked --workspace' '$tmp/moved/cargo.log' && grep -qx script-tests '$tmp/moved/cargo.log'"
  check "no push, commit or tag on the path" bash -c "! grep -E '^(push|commit) |^tag ' '$tmp/moved/git.log' | grep -v '^tag -l'"
  check "the path ran git (the log is real)" grep -q '^worktree add' "$tmp/moved/git.log"
  check "no gh call" test ! -s "$tmp/moved/gh.log"
  check "a push from inside the preview fails" bash -c "[[ -s '$tmp/moved/push.exit' && \$(cat '$tmp/moved/push.exit') != 0 ]]"
  check "and reached nothing" bash -c "[[ -z \$(git -C '$tmp/moved/origin.git' for-each-ref refs/heads/probe) ]]"
  check "nothing fetches after the base check" no_fetch moved
  has "the push to origin went nowhere (the URL rules)" "$d/push.exit.out" "the-data-preview-never-pushes"
  check "a push to any other URL from this repo is refused (the hook)" bash -c "
    [[ -s '$d/push.exit.url' && \$(cat '$d/push.exit.url') != 0 && -z \$(git -C '$d/elsewhere.git' for-each-ref refs/heads/probe) ]]"
  has "the hook says so" "$d/push.exit.url.out" "the data preview never pushes"
  # A remote with an empty URL (remote.blank) gets no rule, which would take every URL.
  check "a push from another repo passes, as the script suites' to their temp repos" bash -c "
    [[ \$(cat '$d/push.exit.other') == 0 && -n \$(git -C '$d/other.git' for-each-ref refs/heads/probe) ]]"
  check "no --no-verify on the path" bash -c "grep -l -- --no-verify '$here'/data-preview.sh '$here'/data-check-job.sh \
    '$here'/data-intent.sh '$here'/data-indexes.sh '$here'/data-issue.sh '$here'/data-action.py \
    '$here'/data-build-and-check.sh '$here'/data-guards.sh '$here'/data-summary.py '$here'/data-renames.py \
    '$here'/data-diff.py '$here'/data-uniq.py; [[ \$? == 1 ]]"
  check "the script itself has no push, commit, tag or gh" bash -c "
    ! grep -vE '^[[:space:]]*#' '$here/data-preview.sh' | grep -E '\bgit (push|commit|tag )|(^|[^a-z_])gh '"
}

# 2. Nothing moved: no build, exit 0, no cargo call; with --force it builds.
# 3. --tests crates: the two crates' tests only, and the summary says what that leaves out.
case_same() {
  mk same && run same
  expect "nothing moved: exit 0" "$(code same)" 0 "$(cat "$(out same)")"
  has "nothing moved: says so" "$(out same)" "Tomorrow's run would not build: nothing moved"
  check "nothing moved: no cargo call" test ! -e "$tmp/same/cargo.log"
  check "nothing moved: clean" clean same
  run same -- --force --tests crates
  expect "--force: exit 0" "$(code same)" 0 "$(cat "$(out same)")"
  has "--force: builds, asked" "$(out same)" "Check: the run would build: asked"
  check "--force: cargo built" grep -q '^build --release' "$tmp/same/cargo.log"
  has "crates: says what it leaves out" "$(out same)" \
    "tests: augur-core and augur-data only; the run also tests the whole workspace and runs the script suites"
  check "crates: no workspace tests, no suites" bash -c "
    grep -qx 'test --locked -p augur-core' '$tmp/same/cargo.log' && ! grep -q -- '--workspace' '$tmp/same/cargo.log' &&
    ! grep -qx script-tests '$tmp/same/cargo.log'"
}

# 4. A stop: the Action's report and the key; then the key accepted, it publishes.
case_stop() {
  mk stop && run stop GITHUB_REPOSITORY=owner/repo GH_TOKEN=x FAKE_BUILD_EXTRA='review: a line for the preview' \
    -- --force --tests crates
  expect "a stop: exit 1" "$(code stop)" 1 "$(cat "$(out stop)")"
  has "a stop: verdict" "$(out stop)" "Verdict: stop"
  has "a stop: the line in the report" "$(out stop)" "review: a line for the preview"
  has "a stop: the keys" "$(out stop)" "Accept keys (exactly as they go in scripts/data-accepted.txt):"
  check "a stop: the key itself" grep -qx '  review: a line for the preview' "$(out stop)"
  check "a stop: no push, commit or tag" bash -c "! grep -E '^(push|commit) |^tag ' '$tmp/stop/git.log' | grep -v '^tag -l'"
  check "a stop: no gh call" test ! -s "$tmp/stop/gh.log"
  check "a stop: clean" clean stop
  commit stop scripts/data-accepted.txt "review: a line for the preview"
  run stop FAKE_BUILD_EXTRA='review: a line for the preview' -- --force --tests crates
  expect "the key accepted: exit 0" "$(code stop)" 0 "$(cat "$(out stop)")"
  has "the key accepted: publish" "$(out stop)" "Verdict: publish"
}

# 5. A compile error.
case_compile() {
  mk compile && run compile FAKE_COMPILE_FAIL=1 -- --force
  expect "a compile error: exit 2" "$(code compile)" 2
  has "a compile error: says so" "$(out compile)" "augur-data didn't compile; see $(wd compile)/report/compile.txt"
  check "a compile error: clean" clean compile
}

# 6. --rev judges another commit; a name that isn't one is refused; crates mode on a script without it too.
case_rev() {
  mk rev && commit rev crates/augur-data/src/main.rs "// a line no fake compiles" && run rev -- --rev HEAD~1
  expect "--rev HEAD~1: exit 0" "$(code rev)" 0 "$(cat "$(out rev)")"
  has "--rev HEAD~1: judged that commit" "$(out rev)" "Data preview of $(git -C "$tmp/rev/repo" rev-parse --short HEAD~1)"
  has "--rev HEAD~1: nothing moved there" "$(out rev)" "Tomorrow's run would not build: nothing moved"
  run rev -- --rev nosuch
  expect "--rev nosuch: exit 2" "$(code rev)" 2
  has "--rev nosuch: says so" "$(out rev)" "not a commit: nosuch"
  sed -i 's/DATA_TESTS/DATA_SUITES/g' "$tmp/rev/repo/scripts/data-build-and-check.sh" &&
    "${g[@]}" -C "$tmp/rev/repo" commit -qam "an older build script"
  run rev -- --tests crates
  expect "crates on a script without DATA_TESTS: exit 2" "$(code rev)" 2
  has "crates on a script without DATA_TESTS: says so" "$(out rev)" "build script has no DATA_TESTS; preview it with --tests all"
  check "crates on a script without DATA_TESTS: no work dir made" test ! -e "$(wd rev)"
}

# 7. Uncommitted changes aren't judged, and stay as they were; so does a worktree of the person's whose dir is
# gone for now (a prune would drop it).
case_dirty() {
  mk dirty && echo x > "$tmp/dirty/repo/untracked.txt" &&
    "${g[@]}" -C "$tmp/dirty/repo" worktree add -q --detach "$tmp/dirty/away" && rm -rf "$tmp/dirty/away" && run dirty
  expect "a dirty tree: exit 0" "$(code dirty)" 0 "$(cat "$(out dirty)")"
  has "a dirty tree: says so" "$(out dirty)" "Your uncommitted changes are not in what's judged."
  check "a dirty tree: the file is still there" test -s "$tmp/dirty/repo/untracked.txt"
  check "a worktree whose dir is gone: still listed" grep -qxF "worktree $tmp/dirty/away" \
    <(git -C "$tmp/dirty/repo" worktree list --porcelain)
}

# 8. The work dir and the options.
case_wdir() {
  local bad
  mk wdir
  NOWD=1 run wdir -- "$tmp/wdir/repo/inside"
  expect "a work dir inside the checkout: exit 2" "$(code wdir)" 2
  has "a work dir inside the checkout: says so" "$(out wdir)" "the work dir must be outside the checkout and empty"
  check "a work dir inside the checkout: nothing made" bash -c "[[ ! -e '$tmp/wdir/repo/inside' && -z \$(git -C '$tmp/wdir/repo' status --porcelain) ]]"
  mkdir -p "$tmp/wdir/full" && touch "$tmp/wdir/full/x"
  NOWD=1 run wdir -- "$tmp/wdir/full"
  expect "a work dir that isn't empty: exit 2" "$(code wdir)" 2
  NOWD=1 run wdir -- "$tmp/wdir/no/such/w"
  expect "a work dir with no parent: exit 2" "$(code wdir)" 2
  has "a work dir with no parent: says so" "$(out wdir)" "the work dir's parent doesn't exist"
  SUBDIR=scripts NOWD=1 run wdir -- ../../rel
  expect "a relative work dir: exit 0" "$(code wdir)" 0 "$(cat "$(out wdir)")"
  check "a relative work dir is read from the caller's directory" bash -c "[[ -d '$tmp/wdir/rel' && ! -e '$tmp/rel' ]]"
  SUBDIR=scripts NOWD=1 run wdir -- ../w
  expect "../w from scripts/ is inside the checkout: exit 2" "$(code wdir)" 2
  for bad in --nope "--tests x" --rev; do
    # shellcheck disable=SC2086 # split on purpose: the option and its value
    NOWD=1 run wdir -- $bad
    expect "$bad: exit 2" "$(code wdir)" 2
    has "$bad: the usage line" "$(out wdir)" "usage:"
  done
  mkdir -p "$tmp/wdir/ro" && chmod 555 "$tmp/wdir/ro"
  if [[ $(id -u) != 0 ]]; then
    NOWD=1 run wdir -- "$tmp/wdir/ro"
    expect "a work dir it can't write: exit 2" "$(code wdir)" 2
    has "a work dir it can't write: says so" "$(out wdir)" "the work dir can't be written"
    expect "a work dir it can't write: and stops there" "$(grep -c "couldn't check" "$(out wdir)")" 1
    lacks "a work dir it can't write: no scratch checkout to take off" "$(out wdir)" "didn't come off cleanly"
  fi
  run wdir FAKE_GIT_FAIL=worktree-add
  expect "a scratch checkout git won't make: exit 2" "$(code wdir)" 2
  has "a scratch checkout git won't make: says so, with git's line" "$(out wdir)" "fatal: failing on purpose"
  lacks "a scratch checkout git won't make: nothing to take off" "$(out wdir)" "didn't come off cleanly"
  check "the work dir cases: clean" bash -c "[[ -z \$(git -C '$tmp/wdir/repo' status --porcelain) && \$(git -C '$tmp/wdir/repo' worktree list | wc -l) == 1 ]]"
}

# 9. A source unreadable here: inconclusive.
case_unread() {
  mk unread && run unread FAKE_CURL_FAIL=aramkit.json -- --force
  expect "an unreadable source: exit 2" "$(code unread)" 2
  has "an unreadable source: says so" "$(out unread)" "Couldn't read a source here (unreadable: ARAMKit); this says nothing about tomorrow: run it again."
  check "an unreadable source: no cargo call" test ! -e "$tmp/unread/cargo.log"
  check "an unreadable source: clean" clean unread
}

# 11. The base: GitHub's main ahead of the judged commit; and unreadable.
case_ahead() {
  local ahead
  mk ahead && "${g[@]}" clone -q "$tmp/ahead/origin.git" "$tmp/ahead/other" && echo x >> "$tmp/ahead/other/README.md" &&
    "${g[@]}" -C "$tmp/ahead/other" commit -qam ahead && "${g[@]}" -C "$tmp/ahead/other" push -q origin HEAD:main
  run ahead
  ahead=$(git -C "$tmp/ahead/origin.git" rev-parse --short=7 main)
  expect "main ahead, no build: exit 0" "$(code ahead)" 0 "$(cat "$(out ahead)")"
  check "main ahead, no build: the Base line, top and bottom" bash -c "[[ \$(grep -c \"^Base: GitHub's main is at $ahead\" '$(out ahead)') == 2 ]]"
  # 10. With a build too, here one whose every stop reason is transient: inconclusive, with the report.
  run ahead FAKE_BUILD_EXTRA='error: https://example.org/x.json: http status: 503' FAKE_BUILD_EXIT=1 -- --force --tests crates
  check "main ahead, a build: the Base line, top and bottom" bash -c "[[ \$(grep -c \"^Base: GitHub's main is at $ahead\" '$(out ahead)') == 2 ]]"
  expect "a transient-only stop: exit 2" "$(code ahead)" 2 "$(cat "$(out ahead)")"
  has "a transient-only stop: the report" "$(out ahead)" "http status: 503"
  has "a transient-only stop: says so" "$(out ahead)" "Every reason is a source failing here; this says nothing certain about tomorrow: run it again."
  "${g[@]}" -C "$tmp/ahead/repo" remote remove origin
  run ahead
  expect "no origin: exit 0" "$(code ahead)" 0
  has "no origin: says so" "$(out ahead)" "Base: GitHub's main couldn't be read; not checked."
}

# 12. Interrupted: a signal to the group stops it, removes the scratch checkout and says so. INT needs
# SIGINT back to its default first, since a background job starts with it ignored.
signal() { # <name> <signal> <exit>
  mk "$1"
  local d="$tmp/$1" reset=()
  [[ $2 != INT ]] || reset=(python3 -I -c 'import os, signal, sys
signal.signal(signal.SIGINT, signal.SIG_DFL)
os.execvp(sys.argv[1], sys.argv[1:])')
  (cd "$d/repo" && exec setsid ${reset[@]+"${reset[@]}"} env -u GITHUB_REPOSITORY -u DATA_TESTS -u AUGUR_DATA_BIN \
    -u GIT_CONFIG_COUNT PATH="$fakes:$PATH" \
    FAKE_LOG="$d/cargo.log" FAKE_PLACE_BIN=1 FAKE_IX="$tmp/ix" CARGO_TARGET_DIR="$d/target" \
    FAKE_BUILD_MARKER="$d/marker" FAKE_BUILD_SLEEP=30 \
    bash scripts/data-preview.sh --force --tests crates "$d/w" > "$d/out.txt" 2>&1) &
  local pid=$! i code
  echo "$pid" > "$tmp/live.$pid"
  for ((i = 0; i < 200; i++)); do [[ -e $d/marker ]] && break; sleep 0.1; done
  # Sent only while its build runs, so the signal never goes to a group that has ended.
  if [[ -e $d/marker ]]; then
    kill "-$2" -- "-$pid"
  else
    not_ok "$2: the preview never reached its build" "$(cat "$d/out.txt")"
  fi
  wait "$pid"
  code=$?
  rm -f "$tmp/live.$pid"
  expect "$2: exit $3" "$code" "$3" "$(cat "$d/out.txt")"
  has "$2: says so" "$d/out.txt" "interrupted; the scratch checkout is removed"
  check "$2: the scratch checkout is gone" bash -c "[[ ! -e '$d/w/checkout' && \$(git -C '$d/repo' worktree list | wc -l) == 1 ]]"
}
case_term() { signal term TERM 143; }
case_hup() { signal hup HUP 129; }
case_int() { signal int INT 130; }

# 13. The check job fails.
case_nolock() {
  mk nolock && "${g[@]}" -C "$tmp/nolock/repo" rm -q Cargo.lock && "${g[@]}" -C "$tmp/nolock/repo" commit -qm "no lock"
  run nolock
  expect "the check job fails: exit 2" "$(code nolock)" 2
  has "the check job fails: says so" "$(out nolock)" "the check job failed; its log:"
  check "the check job fails: no cargo call" test ! -e "$tmp/nolock/cargo.log"
  check "the check job fails: clean" clean nolock
}

# 14. The check's other answers: AramHex went back (an alarm); data/ stale, with and without a build.
case_back() {
  mk back && mkix "$tmp/back/ix" "$base" -1 && run back FAKE_IX="$tmp/back/ix"
  expect "AramHex went back: exit 0" "$(code back)" 0 "$(cat "$(out back)")"
  has "AramHex went back: says so, an alarm" "$(out back)" "(an alarm: the run raises an issue)"
  has "AramHex went back: the why" "$(out back)" "Tomorrow's run would not build: AramHex went back"
}
case_stale() {
  mk stale && dated stale data/sources/inputs.json 8 && dated stale data/starter.json 0
  mkix "$tmp/stale/ix" "$base" 1
  # The same build shows a scratch checkout that doesn't come off: said, removed by hand, the verdict stands.
  run stale FAKE_IX="$tmp/stale/ix" FAKE_GIT_FAIL=worktree-remove -- --tests crates
  expect "stale play styles, a build: their line alone" "$(alarms stale)" "$list_alarm" "$(cat "$(out stale)")"
  has "stale, a build: it builds" "$(out stale)" "Check: the run would build:"
  expect "a failed scratch removal: the verdict's exit" "$(code stale)" 0 "$(cat "$(out stale)")"
  has "a failed scratch removal: says so" "$(out stale)" "the scratch checkout didn't come off cleanly"
  check "a failed scratch removal: gone anyway" clean stale
  has "a failed scratch removal: git's own line is kept" "$(wd stale)/worktree.txt" "fatal: failing on purpose"
  dated stale data/starter.json 3
  run stale FAKE_IX="$tmp/stale/ix" -- --tests crates
  expect "both stale, a build: the tiers' line first" "$(alarms stale)" "$tiers_alarm$list_alarm" "$(cat "$(out stale)")"
  has "both stale, a build: it builds" "$(out stale)" "Check: the run would build:"
  # A version wait: AramHex has a newer pack to build, and the run doesn't build.
  mkix "$tmp/stale/wait" "$base" 1 && printf '{"version": "99.1.1+branch.test"}' > "$tmp/stale/wait/cdragon.json"
  run stale FAKE_IX="$tmp/stale/wait"
  has "both stale, a wait: no build" "$(out stale)" "Tomorrow's run would not build: waiting for Data Dragon"
  expect "both stale, no build: the tiers' line first" "$(alarms stale)" "$tiers_alarm$list_alarm" "$(cat "$(out stale)")"
  # With no rank bands nothing can become a pack, so only the play styles are late.
  mkix "$tmp/stale/ix2" "$base" 1 false
  run stale FAKE_IX="$tmp/stale/ix2"
  has "stale, no bands: no build" "$(out stale)" "has no rank bands yet"
  expect "stale, no bands: the play styles' line alone" "$(alarms stale)" "$list_alarm" "$(cat "$(out stale)")"
}
case_stalepack() {
  mk stalepack && dated stalepack data/sources/inputs.json 0 && dated stalepack data/starter.json 3
  mkix "$tmp/stalepack/ix" "$base" 1
  run stalepack FAKE_IX="$tmp/stalepack/ix" -- --tests crates
  has "stale tiers: it builds" "$(out stalepack)" "Check: the run would build:"
  expect "stale tiers: their line alone" "$(alarms stalepack)" "$tiers_alarm" "$(cat "$(out stalepack)")"
}

# A stop on the play styles alone, with a new pack: the tiers would publish alone.
case_pack() {
  mk pack && run pack FAKE_PACK=1 FAKE_BUILD_EXTRA='skip_auto: no auto entry is called auto-x any more' \
    -- --force --tests crates
  expect "tiers only: exit 0" "$(code pack)" 0 "$(cat "$(out pack)")"
  has "tiers only: verdict" "$(out pack)" "Verdict: pack"
  has "tiers only: says what publishes" "$(out pack)" \
    "Only the tiers would publish: a check stopped the play styles (the report says why)."
  has "tiers only: the report" "$(out pack)" "skip_auto: no auto entry is called auto-x any more"
  has "tiers only: names the list it held back" "$(out pack)" \
    "; the list this build made, held back: $(wd pack)/report/data-built"
  check "tiers only: that list is there" test -s "$(wd pack)/report/data-built/styles.json"
  has "tiers only: the legs not run here" "$(out pack)" \
    "Not run here: the old-loader legs (the run starts them after a publish or pack verdict)."
  check "tiers only: clean" clean pack
}

# 15. The build script's own answers, from stubs committed in the clone.
stub() { # <name> <stub body>
  # shellcheck disable=SC2016 # the stub's own text, expanded when it runs
  printf '#!/usr/bin/env bash\n# DATA_TESTS\nr=$1\nmkdir -p "$r"\n%s\n' "$2" > "$tmp/$1/repo/scripts/data-build-and-check.sh" &&
    "${g[@]}" -C "$tmp/$1/repo" commit -qam stub
}
case_stubs() {
  # shellcheck disable=SC2016 # the stubs' own text, expanded when they run
  mk stub1 && stub stub1 'echo publish > "$r/verdict.txt"; echo false > "$r/transient.txt"; exit 1' && run stub1 -- --force
  expect "a verdict and exit 1: exit 2" "$(code stub1)" 2
  has "a verdict and exit 1: says so" "$(out stub1)" "the build script stopped (exit 1)"
  # shellcheck disable=SC2016 # the stub's own text
  mk stub2 && stub stub2 'echo maybe > "$r/verdict.txt"; exit 0' && run stub2 -- --force
  expect "an odd verdict: exit 2" "$(code stub2)" 2
  # shellcheck disable=SC2016 # the stub's own text
  mk stub3 && stub stub3 'echo "error: x" > "$r/compile.txt"; exit 1' && run stub3 -- --force
  has "compile.txt but exit 1: not a compile error" "$(out stub3)" "the build script stopped (exit 1)"
  lacks "compile.txt but exit 1: not called one" "$(out stub3)" "didn't compile"
}

# 16. Two previews on one target: the second says so and makes nothing. The first holds its build until the
# second is done.
case_lock() {
  local a i
  mk lock && mk lockb
  (run lock FAKE_CARGO_HOLD="$tmp/lock/go" FAKE_MARKER="$tmp/lock/marker" -- --force --tests crates) &
  a=$!
  for ((i = 0; i < 200; i++)); do [[ -e $tmp/lock/marker ]] && break; sleep 0.1; done
  (cd "$tmp/lockb/repo" && env -u GITHUB_REPOSITORY -u GIT_CONFIG_COUNT PATH="$fakes:$PATH" FAKE_IX="$tmp/ix" \
    CARGO_TARGET_DIR="$tmp/lock/target" \
    bash scripts/data-preview.sh --force "$tmp/lockb/w" > "$tmp/lockb/out.txt" 2>&1
  echo $? > "$tmp/lockb/code.txt")
  touch "$tmp/lock/go"
  wait "$a"
  expect "a second preview on the target: exit 2" "$(cat "$tmp/lockb/code.txt")" 2
  has "a second preview on the target: says so" "$tmp/lockb/out.txt" "another preview is using $tmp/lock/target/data-preview"
  check "a second preview on the target: its work dir never made" test ! -e "$tmp/lockb/w"
  expect "the first preview finishes" "$(code lock)" 0 "$(cat "$(out lock)")"
}

# 17. A remote with a push URL of its own: git skips pushInsteadOf for it, so that URL is sent nowhere too. It is
# set after the base check, so the base, read from the same URL here, is still read.
case_pushurl() {
  mk pushurl && "${g[@]}" -C "$tmp/pushurl/repo" config remote.origin.pushurl "$tmp/pushurl/origin.git" &&
    "${g[@]}" -C "$tmp/pushurl/repo" remote add spare "$tmp/pushurl/spare.git" &&
    "${g[@]}" -C "$tmp/pushurl/repo" config remote.spare.pushurl ""
  run pushurl FAKE_PUSH_PROBE="$tmp/pushurl/push.exit" FAKE_URL_DUMP="$tmp/pushurl/url-rules.txt" -- --force --tests crates
  check "an empty push URL: no rule that takes every URL" bash -c "
    [[ -s '$tmp/pushurl/url-rules.txt' ]] && ! grep -qE '^url\.[^ ]+\.insteadof ?\$' '$tmp/pushurl/url-rules.txt'"
  expect "a push URL of its own: exit 0" "$(code pushurl)" 0 "$(cat "$(out pushurl)")"
  check "a push URL of its own: a push from inside goes nowhere (the URL rules)" bash -c "
    [[ -s '$tmp/pushurl/push.exit' && \$(cat '$tmp/pushurl/push.exit') != 0 ]] &&
    grep -q the-data-preview-never-pushes '$tmp/pushurl/push.exit.out'"
  check "a push URL of its own: and reached nothing" bash -c "
    [[ -z \$(git -C '$tmp/pushurl/origin.git' for-each-ref refs/heads/probe) ]]"
  lacks "a push URL of its own: the base is still read" "$(out pushurl)" "Base:"
  check "a push URL of its own: nothing fetches after the base check" no_fetch pushurl
}

# 18. The base check over ssh never prompts: batch-mode ssh by default, and a GIT_SSH of the person's own is used
# as it is. The ssh here is a fake, so nothing reaches a network; the git config files are left out, as one could
# hold core.sshCommand.
case_ssh() {
  local d="$tmp/ssh"
  mk ssh && "${g[@]}" -C "$d/repo" remote set-url origin ssh://git@example.invalid/x.git &&
    printf '#!/usr/bin/env bash\necho "own $*" >> "%s"\nexit 255\n' "$d/own.log" > "$d/own-ssh" && chmod +x "$d/own-ssh"
  run ssh GIT_CONFIG_GLOBAL=/dev/null GIT_CONFIG_NOSYSTEM=1 FAKE_SSHLOG="$d/ssh1.log"
  expect "over ssh: exit 0" "$(code ssh)" 0 "$(cat "$(out ssh)")"
  has "over ssh: not read here" "$(out ssh)" "Base: GitHub's main couldn't be read; not checked."
  check "over ssh: batch mode" grep -q -- '-o BatchMode=yes' "$d/ssh1.log"
  run ssh GIT_CONFIG_GLOBAL=/dev/null GIT_CONFIG_NOSYSTEM=1 FAKE_SSHLOG="$d/ssh2.log" GIT_SSH="$d/own-ssh"
  check "a GIT_SSH of the person's own: used" test -s "$d/own.log"
  check "a GIT_SSH of the person's own: no other ssh" test ! -e "$d/ssh2.log"
}

# 19. The person's own URL rules can't send a push on: a pushInsteadOf that sends origin's pushes elsewhere, and an
# alias whose insteadOf gives origin its URL. The rules are keyed on each remote's URL as written, the longest
# match, so they win; the base is still read through the alias.
case_rewrite() {
  local d="$tmp/rewrite"
  mk rewrite && "${g[@]}" init -q --bare "$d/real/origin.git" &&
    "${g[@]}" -C "$d/real/origin.git" config receive.shallowUpdate true &&
    "${g[@]}" -C "$d/repo" config "url.$d/real/.pushInsteadOf" "$d/"
  run rewrite FAKE_PUSH_PROBE="$d/push.exit" -- --force --tests crates
  expect "a pushInsteadOf of the person's: exit 0" "$(code rewrite)" 0 "$(cat "$(out rewrite)")"
  check "a pushInsteadOf of the person's: the push goes nowhere" bash -c "
    [[ -s '$d/push.exit' && \$(cat '$d/push.exit') != 0 ]] && grep -q the-data-preview-never-pushes '$d/push.exit.out'"
  check "a pushInsteadOf of the person's: and reaches neither repo" bash -c "
    [[ -z \$(git -C '$d/real/origin.git' for-each-ref refs/heads/probe)\$(git -C '$d/origin.git' for-each-ref refs/heads/probe) ]]"
}
case_alias() {
  local d="$tmp/alias"
  mk alias && "${g[@]}" -C "$d/repo" config "url.$d/.insteadOf" alias: &&
    "${g[@]}" -C "$d/repo" remote set-url origin alias:origin.git
  run alias FAKE_PUSH_PROBE="$d/push.exit" -- --force --tests crates
  expect "an alias of the person's: exit 0" "$(code alias)" 0 "$(cat "$(out alias)")"
  lacks "an alias of the person's: the base is read through it" "$(out alias)" "Base:"
  check "an alias of the person's: the push goes nowhere" bash -c "
    [[ -s '$d/push.exit' && \$(cat '$d/push.exit') != 0 ]] && grep -q the-data-preview-never-pushes '$d/push.exit.out'"
  check "an alias of the person's: and reaches nothing" bash -c "[[ -z \$(git -C '$d/origin.git' for-each-ref refs/heads/probe) ]]"
}

# 20. A partial clone whose push URL is its fetch URL: the scratch checkout fetches the blob it lacks, as the push
# URLs' rule comes after the checkout is made. Its source holds the fixture's tree on a root of its own, as a
# partial clone of the shallow fixture would fetch over and over.
case_partial() {
  local d="$tmp/partial" root top
  mk partial && root=$("${g[@]}" -C "$d/repo" commit-tree "HEAD^{tree}" -m "the fixture on a root of its own") &&
    "${g[@]}" -C "$d/repo" checkout -q --detach "$root" && echo "only in the last commit" > "$d/repo/notes.txt" &&
    "${g[@]}" -C "$d/repo" add notes.txt && "${g[@]}" -C "$d/repo" commit -qm notes && top=$(git -C "$d/repo" rev-parse HEAD) &&
    "${g[@]}" init -q --bare -b main "$d/src.git" && "${g[@]}" -C "$d/src.git" config uploadpack.allowFilter true &&
    "${g[@]}" -C "$d/repo" push -q "$d/src.git" "$top:refs/heads/main" "$root:refs/tags/v0.5.0" "$root:refs/tags/v0.6.0" &&
    mv "$d/repo" "$d/full" && "${g[@]}" clone -q --filter=blob:none --no-checkout "file://$d/src.git" "$d/repo" &&
    "${g[@]}" -C "$d/repo" checkout -q --detach origin/main~1 &&
    "${g[@]}" -C "$d/repo" config remote.origin.pushurl "file://$d/src.git"
  check "a partial clone: main's new blob isn't here" bash -c "
    git -C '$d/repo' rev-list --objects --missing=print origin/main | grep -q '^?'"
  run partial -- --rev main
  expect "a partial clone: exit 0" "$(code partial)" 0 "$(cat "$(out partial)")"
  has "a partial clone: judged" "$(out partial)" "Tomorrow's run would not build: nothing moved"
}

# 21. A scratch checkout that doesn't come off at first: its dir is removed by hand and its entry taken off with
# no prune, so a worktree of the person's whose dir is gone for now stays listed.
case_away() {
  local d="$tmp/away"
  mk away && "${g[@]}" -C "$d/repo" worktree add -q --detach "$d/gone" && rm -rf "$d/gone"
  run away FAKE_GIT_FAIL=worktree-remove FAKE_GIT_FAIL_ONCE="$d/failed-once"
  expect "a removal that fails once: exit 0" "$(code away)" 0 "$(cat "$(out away)")"
  has "a removal that fails once: says so" "$(out away)" "the scratch checkout didn't come off cleanly"
  has "a removal that fails once: git's own line is kept" "$(wd away)/worktree.txt" "fatal: failing on purpose"
  check "a removal that fails once: the scratch checkout is gone, dir and entry" bash -c "
    [[ ! -e '$(wd away)/checkout' ]] && ! git -C '$d/repo' worktree list --porcelain | grep -qxF 'worktree $(wd away)/checkout'"
  check "a removal that fails once: the person's worktree stays listed" grep -qxF "worktree $d/gone" \
    <(git -C "$d/repo" worktree list --porcelain)
  run away FAKE_GIT_FAIL_AFTER=worktree-remove
  has "a removal that takes off the entry, then fails: says so" "$(out away)" "the scratch checkout didn't come off cleanly"
  check "a removal that takes off the entry, then fails: no prune" grep -qxF "worktree $d/gone" \
    <(git -C "$d/repo" worktree list --porcelain)
}

# --- the lanes ------------------------------------------------------------------------------------
# lane <k> <case...>: runs the cases one after another in the background, in a process group of its own (so
# done_ can stop it whole), and writes its counts to count.<k> and its lines to lane.<k>. The lanes are
# balanced by the cases' measured times.
lane() {
  local k=$1
  shift
  set -m
  (
    set +m
    # shellcheck disable=SC2030 # each lane counts its own; the counts come back through count.<k>
    passed=0 failed=0
    for c in "$@"; do "case_$c"; done
    echo "$passed $failed" > "$tmp/count.$k"
  ) < /dev/null > "$tmp/lane.$k" 2>&1 &
  set +m
}
lane 1 stop compile dirty rewrite away pack
lane 2 same stale stalepack nolock wdir partial back
lane 3 moved lock rev ssh alias
lane 4 ahead stubs term hup int pushurl unread
wait
for k in 1 2 3 4; do
  cat "$tmp/lane.$k"
  if read -r p f < "$tmp/count.$k" 2> /dev/null; then
    # shellcheck disable=SC2031 # the parent's counts, plus each lane's
    passed=$((passed + p)) failed=$((failed + f))
  else
    not_ok "lane $k didn't finish"
  fi
done
finished=1

printf 'data-preview-test: %d passed, %d failed\n' "$passed" "$failed"
[[ $failed == 0 ]]
