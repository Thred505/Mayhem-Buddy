#!/usr/bin/env bash
# Tests for the Data workflow's job scripts: data-intent.sh, data-indexes.sh, data-check-job.sh and
# data-report-job.sh. They run in a temp git repo with a fake curl and a fake gh first on PATH, and
# data-issue.sh behind a wrapper that logs each call before it runs the real one. No network.
# Run: bash scripts/data-jobs-test.sh
set -uo pipefail
here=$(cd "$(dirname "$0")" && pwd)
tmp=$(mktemp -d)
trap 'rm -rf "$tmp"' EXIT
passed=0
failed=0
ok() { passed=$((passed + 1)); }
not_ok() {
  failed=$((failed + 1))
  printf 'not ok: %s\n' "$1"
  [[ -z ${2:-} ]] || printf '%s\n' "$2" | head -20
}
# expect <name> <got> <want>: ok when they match.
expect() {
  if [[ $2 == "$3" ]]; then ok; else not_ok "$1" "got:  '$2'
want: '$3'"; fi
}
# has <name> <file> <fixed text>: ok when the file holds the text.
has() {
  if grep -qF -- "$3" "$2" 2> /dev/null; then ok; else not_ok "$1" "$(cat "$2" 2> /dev/null)"; fi
}
# lacks <name> <file> <fixed text>: ok when the file doesn't hold the text.
lacks() {
  if grep -qF -- "$3" "$2" 2> /dev/null; then not_ok "$1" "$(cat "$2")"; else ok; fi
}

# --- fakes -------------------------------------------------------------------------------------
mkdir -p "$tmp/bin" "$tmp/ix" "$tmp/issue"
cat > "$tmp/bin/curl" << 'SH'
#!/usr/bin/env bash
# Writes the fixture for the URL to the -o file. FAKE_CURL_FAIL names fixtures that fail (after
# leaving an empty file behind, as a cut transfer can). FAKE_CURL_BLIP names fixtures whose first try
# fails; with --retry the next try serves it, inside the same call, as curl's retries are. Real curl -o prints nothing on stdout; this
# one does, so a script that lets curl's stdout through fails its test.
printf '%s\n' "$*" >> "$CURL_LOG"
echo "fake curl stdout"
out="" url="" retries=0
while (($#)); do
  case $1 in
    -o) out=$2; shift 2 ;;
    --retry) retries=$2; shift 2 ;;
    -A | --max-time | --max-filesize | --proto | --proto-redir | --retry-delay | --retry-max-time) shift 2 ;;
    -*) shift ;;
    *) url=$1; shift ;;
  esac
done
case $url in
  https://raw.githubusercontent.com/czgreat/aramhex-data/main/latest.json) f=aramhex.json ;;
  https://data.aramkit.com/data/versions.json) f=aramkit.json ;;
  https://ddragon.leagueoflegends.com/api/versions.json) f=ddragon.json ;;
  https://raw.communitydragon.org/latest/content-metadata.json) f=cdragon.json ;;
  *) echo "curl: (6) Could not resolve host" >&2; exit 6 ;;
esac
if [[ " ${FAKE_CURL_FAIL:-} " == *" $f "* || (" ${FAKE_CURL_BLIP:-} " == *" $f "* && $retries == 0) ]]; then
  : > "$out"
  echo "curl: (22) The requested URL returned error: 503" >&2
  exit 22
fi
cp "$FAKE_IX/$f" "$out"
SH
cat > "$tmp/bin/gh" << 'SH'
#!/bin/sh
exec python3 -I "$0.py" "$@"
SH
cat > "$tmp/bin/gh.py" << 'PY'
import json, os, sys
a = sys.argv[1:]
with open(os.environ["GH_LOG"], "a") as f:
    f.write(" ".join(a) + "\n")
fail = os.environ.get("GH_FAIL")
if fail and fail in " ".join(a):
    sys.stderr.write("gh: boom\n")
    sys.exit(1)
def opt(name):
    return a[a.index(name) + 1] if name in a else None
path = os.environ["GH_STATE"]
state = json.load(open(path)) if os.path.exists(path) else {}
def save():
    json.dump(state, open(path, "w"))
def issues():
    return [i for v in state.values() if isinstance(v, list) for i in v]
if a[:2] == ["issue", "list"]:
    print(json.dumps(state.get(opt("--label"), [])))
elif a[:2] == ["issue", "create"]:
    n = state.get("next", 100)
    state["next"] = n + 1
    state.setdefault(opt("--label"), []).append(
        {"number": n, "author": {"login": "github-actions[bot]", "is_bot": True}, "body": open(opt("--body-file")).read()})
    save()
elif a[:2] == ["issue", "edit"]:
    for i in issues():
        if i["number"] == int(a[2]):
            i["body"] = open(opt("--body-file")).read()
    save()
elif a[:2] == ["issue", "close"]:
    for k, v in state.items():
        if isinstance(v, list):
            state[k] = [i for i in v if i["number"] != int(a[2])]
    save()
elif a[:2] in (["issue", "comment"], ["label", "create"]):
    pass
else:
    sys.exit(2)
PY
chmod +x "$tmp/bin/curl" "$tmp/bin/gh"
export PATH="$tmp/bin:$PATH" GITHUB_REPOSITORY=o/r CURL_LOG="$tmp/curl.log" FAKE_IX="$tmp/ix" \
  GH_STATE="$tmp/gh.json" GH_LOG="$tmp/gh.log" ISSUE_LOG="$tmp/issue.log" ISSUE_DIR="$tmp/issue" \
  REAL_ISSUE="$here/data-issue.sh"
unset GH_FAIL FAKE_CURL_FAIL FAKE_CURL_BLIP EVENT REF AUTOPUBLISH IN_PUBLISH IN_FORCE GITHUB_STEP_SUMMARY

PATH_NOW=data/16.24-20261215-9ef25a21d7a7
CD=16.24.8469498+branch.releases-16-24.content.release
mkix() { # [aramhex patch] [aramhex seq]: the four indexes as the sources serve them
  printf '{"patch": "%s", "seq": %s, "bands": true, "mode": "normal", "files": {}}\n' "${1:-16.24}" "${2:-28}" > "$tmp/ix/aramhex.json"
  printf '{"latest": "16.24", "versions": [{"version": "16.24", "dataPath": "%s"}]}\n' "$PATH_NOW" > "$tmp/ix/aramkit.json"
  printf '["16.24.1", "16.23.1"]\n' > "$tmp/ix/ddragon.json"
  printf '{"version": "%s"}\n' "$CD" > "$tmp/ix/cdragon.json"
}
LINE="dd 16.24.1 | cd $CD | aramhex 16.24 seq 28 | aramkit $PATH_NOW | rule 9"
# mklock <our version> <serde version>: a Cargo.lock with one crate of ours and one from crates.io, and the
# root Cargo.toml at our version.
mklock() {
  printf 'version = 4\n\n[[package]]\nname = "augur-data"\nversion = "%s"\n\n[[package]]\nname = "serde"\nversion = "%s"\nsource = "registry+https://github.com/rust-lang/crates.io-index"\n' \
    "$1" "$2" > "$W/Cargo.lock"
  printf '[workspace]\nmembers = ["crates/augur-data"]\n\n[workspace.package]\nversion = "%s"\n' "$1" > "$W/Cargo.toml"
}

# mkrepo <days since data/ changed> [digest data_path]: the temp repo the job scripts run in. data/
# was last committed that long ago; a later commit adds the scripts, so HEAD is newer than data/.
W="$tmp/w"
g=(git -c user.name=t -c user.email=t@example.com -c commit.gpgsign=false -c tag.gpgsign=false)
mkrepo() {
  local when=$(($(date +%s) - $1 * 86400 - 60))
  rm -rf "$W" && mkdir -p "$W/data/sources" "$W/scripts" "$W/crates/augur-data/src" || return 1
  printf '{"patch": "16.24", "aramhex_seq": 27}\n' > "$W/data/starter.json"
  printf '{"rule": 9, "ddragon": "16.24.1", "data_path": "%s"}\n' "${2:-$PATH_NOW}" > "$W/data/sources/aramkit.json"
  printf 'pub const RULE: u32 = 9;\n' > "$W/crates/augur-data/src/aramkit.rs"
  printf '{"styles": []}\n' > "$W/data/styles.edits.json" && mklock 0.7.3 1.0.0 || return 1
  # The first, dated commit gets its record: written from that commit, then amended in with the same dates
  # (the record isn't an input, so it stays true).
  (cd "$W" && "${g[@]}" init -q && "${g[@]}" add data crates Cargo.lock Cargo.toml &&
    GIT_AUTHOR_DATE="@$when +0000" GIT_COMMITTER_DATE="@$when +0000" "${g[@]}" commit -qm data) || return 1
  python3 -I "$here/data-action.py" inputs --repo "$W" --write "$W/data/sources/inputs.json" || return 1
  (cd "$W" && "${g[@]}" add data &&
    GIT_AUTHOR_DATE="@$when +0000" GIT_COMMITTER_DATE="@$when +0000" "${g[@]}" commit -q --amend --no-edit &&
    "${g[@]}" tag v0.4.0 && "${g[@]}" tag v0.4.1 && "${g[@]}" tag v0.5.0 && "${g[@]}" tag v0.6.0) || return 1
  cp "$here/data-intent.sh" "$here/data-indexes.sh" "$here/data-check-job.sh" "$here/data-report-job.sh" \
    "$here/data-action.py" "$W/scripts/" || return 1
  cat > "$W/scripts/data-issue.sh" << 'SH'
#!/usr/bin/env bash
# Logs the call (mode, then the hash and key, or the commit) and keeps its text file, then runs the real one.
case ${1:-} in
  stopped | notice) cp "$2" "$ISSUE_DIR/$1.txt"; printf '%s\t%s\t%s\n' "$1" "${3-}" "${4-}" ;;
  *) printf '%s\t%s\n' "${1:-}" "${2-}" ;;
esac >> "$ISSUE_LOG"
exec bash "$REAL_ISSUE" "$@"
SH
  (cd "$W" && "${g[@]}" add scripts && "${g[@]}" commit -qm scripts) || return 1
}
key_of() { python3 -I "$here/data-action.py" key --sources "$1" --tree "$(python3 -I "$here/data-action.py" tree --repo "$W")"; }
# commit_data <days ago> <file under data/> <text>: writes the file and commits it, dated that long ago.
commit_data() {
  local when
  when=$(date -u -d "$1 days ago" -R)
  printf '%s\n' "$3" > "$W/data/$2" &&
    (cd "$W" && "${g[@]}" add data && GIT_AUTHOR_DATE="$when" GIT_COMMITTER_DATE="$when" "${g[@]}" commit -qm "$2")
}
gh_reset() { echo '{}' > "$GH_STATE"; }
# gh_issue <label> <body>: an open issue of the Actions bot's.
gh_issue() {
  python3 -I - "$GH_STATE" "$1" "$2" << 'PY'
import json, sys
p, label, body = sys.argv[1:]
s = json.load(open(p))
s.setdefault(label, []).append({"number": 7, "author": {"login": "github-actions[bot]", "is_bot": True}, "body": body})
json.dump(s, open(p, "w"))
PY
}
hex() { local s; s=$(printf '%64s' ''); printf '%s' "${s// /$1}"; }
H0=$(hex a) K=$(hex 1) K2=$(hex 2) ZERO=$(hex 0)
C=$(hex c | cut -c1-40)

# --- intent ------------------------------------------------------------------------------------
# intent_is <want> <event> <ref> <DATA_AUTOPUBLISH> <publish input>; "-" leaves a name unset.
intent_is() {
  local got
  # shellcheck disable=SC2034 # the names are read by intent(), sourced in the same subshell
  got=$(
    unset EVENT REF AUTOPUBLISH IN_PUBLISH
    [[ $2 == - ]] || EVENT=$2
    [[ $3 == - ]] || REF=$3
    [[ $4 == - ]] || AUTOPUBLISH=$4
    [[ $5 == - ]] || IN_PUBLISH=$5
    # shellcheck source=scripts/data-intent.sh
    source "$here/data-intent.sh" && intent
  )
  expect "intent: event '$2', ref '$3', DATA_AUTOPUBLISH '$4', publish '$5'" "$got" "$1"
}
M=refs/heads/main
intent_is false schedule $M - -
intent_is false schedule $M "" -
intent_is false schedule $M false -
intent_is true schedule $M true -
intent_is false schedule $M False -
intent_is true schedule $M TRUE -
intent_is true schedule $M " true" -
intent_is true schedule $M " True
" -
intent_is false schedule $M yes -
intent_is false schedule $M 1 -
intent_is false workflow_dispatch $M - false
intent_is false workflow_dispatch $M - -
intent_is true workflow_dispatch $M - true
intent_is true workflow_dispatch $M "" true
intent_is true workflow_dispatch $M true true
intent_is false workflow_dispatch $M true false
intent_is false workflow_dispatch $M false true
intent_is false workflow_dispatch $M False true
intent_is false workflow_dispatch $M no true
intent_is false schedule refs/heads/feature true -
intent_is false workflow_dispatch refs/heads/feature - true
intent_is false workflow_dispatch refs/heads/mainline - true
intent_is false workflow_dispatch refs/tags/v0.6.15 - true
intent_is false workflow_dispatch - - true
intent_is false push $M true true
# (stdin from /dev/null and --norc: some builds of bash read a bashrc when stdin is a socket, as under ssh)
got=$(env -i PATH="$PATH" bash --norc -uc 'source "$1" && intent' _ "$here/data-intent.sh" < /dev/null 2> "$tmp/intent.err")
expect "intent with every name unset, under set -u" "$got" false
lacks "intent with every name unset: no unbound variable" "$tmp/intent.err" "unbound variable"

# --- data-indexes.sh ---------------------------------------------------------------------------
mkix
mkrepo 1 || { echo "could not make the temp repo" >&2; exit 1; }
: > "$CURL_LOG"
(cd / && bash "$W/scripts/data-indexes.sh" "$tmp/got" > "$tmp/ix.out" 2> "$tmp/ix.err")
expect "indexes: exit 0" $? 0
for f in aramhex.json aramkit.json ddragon.json cdragon.json; do
  if cmp -s "$tmp/ix/$f" "$tmp/got/$f"; then ok; else not_ok "indexes: $f fetched into the folder"; fi
done
expect "indexes: four fetches" "$(grep -c . "$CURL_LOG")" 4
expect "indexes: each fetch bounded and named" \
  "$(grep -cF -- '-sSfL --proto =https --proto-redir =https --max-time 40 --retry 2 --retry-delay 5 --retry-max-time 90 --retry-all-errors --max-filesize 1048576 -A Mayhem-Buddy data check -o ' "$CURL_LOG")" 4
urls=$(grep -oE 'https://[^ ]+$' "$CURL_LOG" | sort | tr '\n' ' ')
expect "indexes: the four URLs" "$urls" "https://data.aramkit.com/data/versions.json https://ddragon.leagueoflegends.com/api/versions.json https://raw.communitydragon.org/latest/content-metadata.json https://raw.githubusercontent.com/czgreat/aramhex-data/main/latest.json "
expect "indexes: nothing on stdout" "$(cat "$tmp/ix.out")" ""
# a blip on one index is tried again, so the folder still gets all four
rm -rf "$tmp/got"
(cd / && FAKE_CURL_BLIP=aramhex.json bash "$W/scripts/data-indexes.sh" "$tmp/got" > /dev/null 2> "$tmp/ix.err")
if cmp -s "$tmp/ix/aramhex.json" "$tmp/got/aramhex.json"; then ok; else not_ok "indexes: a one-off blip is retried"; fi
rm -rf "$tmp/got"
(cd / && FAKE_CURL_FAIL=aramkit.json bash "$W/scripts/data-indexes.sh" "$tmp/got" > /dev/null 2> "$tmp/ix.err")
expect "indexes: a failed fetch still exits 0" $? 0
if [[ ! -e $tmp/got/aramkit.json && -s $tmp/got/aramhex.json ]]; then ok; else not_ok "indexes: a failed fetch leaves no file"; fi
has "indexes: curl's error on stderr" "$tmp/ix.err" "curl: (22)"
(cd / && bash "$W/scripts/data-indexes.sh" > "$tmp/ix.out" 2> "$tmp/ix.err")
expect "indexes, no folder: exit 0" $? 0
expect "indexes, no folder: the sources line" "$(cat "$tmp/ix.out")" "$LINE"
expect "indexes, no folder: one line" "$(wc -l < "$tmp/ix.out" | tr -d ' ')" 1
(cd / && FAKE_CURL_FAIL=cdragon.json bash "$W/scripts/data-indexes.sh" > "$tmp/ix.out" 2> /dev/null)
expect "indexes, no folder, a source unreadable: exit 0" $? 0
expect "indexes, no folder, a source unreadable: one empty line" "$(od -An -c "$tmp/ix.out" | tr -d ' ')" '\n'

# --- data-check-job.sh -------------------------------------------------------------------------
P_BOOL='^(true|false)$'
P_WHY='^[A-Za-z0-9 ._:;,>/+|#-]{0,300}$'
P_KEY='^[0-9a-f]{64}$'
P_BASE='^[0-9a-f]{40}$'
P_TAGS='^\["v[0-9.]+"(,"v[0-9.]+")?,"[0-9a-f]{40}"\]$'
P_LEGS='^[0-9]+$'
# valid <name>: every line of the check's stdout is key=value with a value its pattern takes.
valid() {
  local line k v p bad=""
  while IFS= read -r line; do
    k=${line%%=*} v=${line#*=}
    case $k in
      publish | build | alarm | stale | stale_pack) p=$P_BOOL ;;
      why) p=$P_WHY ;;
      key) p=$P_KEY ;;
      base) p=$P_BASE ;;
      tags) p=$P_TAGS ;;
      legs) p=$P_LEGS ;;
      *) bad+="$line"$'\n'; continue ;;
    esac
    [[ $line == *=* && $v =~ $p ]] || bad+="$line"$'\n'
  done < "$tmp/check.out"
  if [[ -z $bad ]]; then ok; else not_ok "$1: only key=value lines that pass their patterns" "$bad"; fi
}
out() { sed -n "s/^$1=//p" "$tmp/check.out"; }
# check_job [VAR=value...]: runs the check job in the temp repo, a scheduled run with the variable true
# unless the arguments say otherwise.
CSUM="$tmp/check-summary.md"
check_job() {
  : > "$CURL_LOG"
  : > "$GH_LOG"
  : > "$ISSUE_LOG"
  : > "$CSUM"
  (cd "$W" && env EVENT=schedule REF=refs/heads/main AUTOPUBLISH=true IN_PUBLISH= IN_FORCE= GITHUB_STEP_SUMMARY="$CSUM" "$@" \
    bash scripts/data-check-job.sh > "$tmp/check.out" 2> "$tmp/check.err")
  rc=$?
}
gh_reset

# The HOLD: a scheduled run with the variable unset or false fetches nothing and builds nothing.
for v in "" false; do
  check_job AUTOPUBLISH="$v"
  expect "check, HOLD '$v': exit 0" $rc 0
  expect "check, HOLD '$v': five lines" "$(cat "$tmp/check.out")" "publish=false
build=false
alarm=false
stale=false
stale_pack=false"
  expect "check, HOLD '$v': no fetch" "$(grep -c . "$CURL_LOG")" 0
  expect "check, HOLD '$v': the summary says held" "$(cat "$CSUM")" "Held: DATA_AUTOPUBLISH is not true"
done
(cd "$W" && env -u AUTOPUBLISH EVENT=schedule REF=refs/heads/main bash scripts/data-check-job.sh > "$tmp/check.out" 2> "$tmp/check.err")
expect "check, HOLD with the variable unset: exit 0" $? 0
expect "check, HOLD with the variable unset: publish=false" "$(out publish)" false
valid "check, HOLD with the variable unset"

# A scheduled run, the variable true: AramHex moved, so it builds.
check_job
expect "check: exit 0" $rc 0
valid "check"
expect "check: publish" "$(out publish)" true
expect "check: build" "$(out build)" true
expect "check: alarm" "$(out alarm)" false
expect "check: stale" "$(out stale)" false
expect "check: stale_pack" "$(out stale_pack)" false
expect "check: why" "$(out why)" "AramHex 16.24 seq 27 -> 16.24 seq 28"
expect "check: key" "$(out key)" "$(key_of "$LINE")"
base=$(git -C "$W" rev-parse HEAD)
expect "check: base" "$(out base)" "$base"
expect "check: tags" "$(out tags)" "[\"v0.5.0\",\"v0.6.0\",\"$base\"]"
expect "check: legs" "$(out legs)" 3
expect "check: the keys, in order" "$(cut -d= -f1 "$tmp/check.out" | tr '\n' ' ')" "publish build alarm stale stale_pack why key base tags legs "
expect "check: four fetches" "$(grep -c . "$CURL_LOG")" 4
has "check: read the stopped key" "$ISSUE_LOG" "stopped-key"
expect "check: the summary line" "$(cat "$CSUM")" "Check: build true: AramHex 16.24 seq 27 -> 16.24 seq 28"

# The legs the check takes: one or two releases, then main. More, or main alone, fails it closed.
cat > "$W/scripts/data-action.py" << PY
import os, runpy, sys
if sys.argv[1:2] == ["tags"]:
    print(os.environ["FAKE_TAGS"])
else:
    sys.argv[0] = "$here/data-action.py"
    runpy.run_path(sys.argv[0], run_name="__main__")
PY
check_job FAKE_TAGS="[\"v0.4.1\",\"v0.5.0\",\"v0.6.0\",\"$base\"]"
expect "check, three tags: exit 1" $rc 1
has "check, three tags: says bad tags" "$tmp/check.err" "bad tags"
lacks "check, three tags: no tags line" "$tmp/check.out" "tags="
check_job FAKE_TAGS="[\"$base\"]"
expect "check, main alone: exit 1" $rc 1
has "check, main alone: says bad tags" "$tmp/check.err" "bad tags"
check_job FAKE_TAGS="[\"v0.6.0\",\"$base\"]"
expect "check, one tag: exit 0" $rc 0
valid "check, one tag"
expect "check, one tag: legs" "$(out legs)" 2
cp "$here/data-action.py" "$W/scripts/data-action.py"

# A manual run without publish is a dry run that still builds.
check_job EVENT=workflow_dispatch AUTOPUBLISH= IN_PUBLISH=false
expect "check, dry run: publish" "$(out publish)" false
expect "check, dry run: build" "$(out build)" true
valid "check, dry run"
expect "check, dry run: the summary line" "$(cat "$CSUM")" "Check: build true: AramHex 16.24 seq 27 -> 16.24 seq 28"

# Third-party text can't reach the outputs: $(x) in the digest's path and in AramHex's patch.
# shellcheck disable=SC2016 # the text is meant to stay unexpanded: it is what a hostile source would send
INJECT='$(touch pwned)'
mkrepo 1 "data/$INJECT"
check_job
expect "check, \$(x) in the digest: exit 0" $rc 0
valid "check, \$(x) in the digest"
lacks "check, \$(x) in the digest: no \$( in the outputs" "$tmp/check.out" "${INJECT:0:2}"
if [[ -z $(find "$tmp" -name pwned) ]]; then ok; else not_ok "check: nothing ran the \$(x)"; fi
mkrepo 1
mkix "$INJECT"
check_job
valid "check, \$(x) in AramHex's patch"
expect "check, \$(x) in AramHex's patch: AramHex unreadable" "$(out why)" "unreadable: AramHex"
lacks "check, \$(x) in AramHex's patch: no \$( in the outputs" "$tmp/check.out" "${INJECT:0:2}"
mkix

# Every name unset: no death on set -u.
(cd "$W" && env -u EVENT -u REF -u AUTOPUBLISH -u IN_PUBLISH -u IN_FORCE bash scripts/data-check-job.sh > "$tmp/check.out" 2> "$tmp/check.err")
expect "check, every name unset: exit 0" $? 0
valid "check, every name unset"
expect "check, every name unset: publish=false" "$(out publish)" false
lacks "check, every name unset: no unbound variable" "$tmp/check.err" "unbound variable"
expect "check, every name unset: alarm and stale" "$(grep -cE '^(alarm|stale)=' "$tmp/check.out")" 2

# A source unreadable: no build, the zero key.
check_job FAKE_CURL_FAIL=ddragon.json
expect "check, Data Dragon unreadable: exit 0" $rc 0
valid "check, Data Dragon unreadable"
expect "check, Data Dragon unreadable: build" "$(out build)" false
expect "check, Data Dragon unreadable: why" "$(out why)" "unreadable: Data Dragon"
expect "check, Data Dragon unreadable: key" "$(out key)" "$ZERO"
check_job FAKE_CURL_FAIL=ddragon.json EVENT=workflow_dispatch AUTOPUBLISH= IN_PUBLISH=false
expect "check, dry run, Data Dragon unreadable: the summary says why" "$(cat "$CSUM")" "Check: build false: unreadable: Data Dragon"

# The stopped key: the same sources and main build nothing; force builds anyway.
K_NOW=$(key_of "$LINE")
gh_reset
gh_issue data-build "Data build stopped

<!-- reasons $H0 -->
<!-- stopped $K_NOW -->"
check_job
expect "check, stopped here: build" "$(out build)" false
expect "check, stopped here: why" "$(out why)" "stopped on these sources and this main; waiting for one to move"
valid "check, stopped here"
expect "check, stopped here: the summary line" "$(cat "$CSUM")" \
  "Check: build false: stopped on these sources and this main; waiting for one to move"
check_job IN_FORCE=true
expect "check, stopped here, force: build" "$(out build)" true
expect "check, stopped here, force: why" "$(out why)" "AramHex 16.24 seq 27 -> 16.24 seq 28; asked"
# A gh failure reads as no stored key: the run builds, and says why on stderr.
check_job GH_FAIL="issue list"
expect "check, gh failing: exit 0" $rc 0
expect "check, gh failing: build" "$(out build)" true
valid "check, gh failing"
gh_reset

# What the check can't run on stops it.
rm "$W/data/starter.json"
check_job
if [[ $rc -ne 0 ]]; then ok; else not_ok "check: no starter.json fails the job"; fi
valid "check, no starter.json"
mkrepo 1
rm -rf "$W/.git"
(cd "$W" && "${g[@]}" init -q && "${g[@]}" add scripts crates && "${g[@]}" commit -qm "no data" &&
  "${g[@]}" tag v0.4.1) || not_ok "a repo without data/ history"
check_job
if [[ $rc -ne 0 ]]; then ok; else not_ok "check: no commit of data/ fails the job"; fi
valid "check, no commit of data/"

# Our own inputs (data-action.py inputs). The indexes as the data has them (AramHex seq 27): no source moved.
mkrepo 1 && mkix 16.24 27 && gh_reset
check_job
expect "check, nothing moved: build, why" "$(out build) $(out why)" "false nothing moved"
# Only a hand file changed. A scheduled run builds on that alone; so do a dispatch with publish ticked and
# force not (the run that built nothing before this) and a dry run.
printf '{"styles": [{"id": "x"}]}\n' > "$W/data/styles.edits.json"
(cd "$W" && "${g[@]}" add data && "${g[@]}" commit -qm hand)
check_job
expect "check, a hand file changed: exit 0" $rc 0
valid "check, a hand file changed"
expect "check, a hand file changed: build, why" "$(out build) $(out why)" "true hand files or data code changed"
expect "check, a hand file changed: the summary" "$(cat "$CSUM")" "Check: build true: hand files or data code changed"
check_job EVENT=workflow_dispatch IN_PUBLISH=true IN_FORCE=false
expect "check, dispatch with publish, a hand file changed: publish" "$(out publish)" true
expect "check, dispatch with publish, a hand file changed: build, why" "$(out build) $(out why)" "true hand files or data code changed"
check_job EVENT=workflow_dispatch AUTOPUBLISH= IN_PUBLISH=false
expect "check, dry run, a hand file changed: publish" "$(out publish)" false
expect "check, dry run, a hand file changed: build, why" "$(out build) $(out why)" "true hand files or data code changed"
# The publish: data/ only, with the record the build wrote at that main. The next check: nothing moved.
python3 -I "$here/data-action.py" inputs --repo "$W" --write "$W/data/sources/inputs.json"
printf '{"v": 2}\n' > "$W/data/styles.json"
(cd "$W" && "${g[@]}" add data && "${g[@]}" commit -qm publish)
check_job
expect "check, right after the publish: build, why" "$(out build) $(out why)" "false nothing moved"
# Generated data, the scripts or our own version (the lock's line and the root Cargo.toml's) alone move nothing.
printf '{"v": 3}\n' > "$W/data/styles.json" && echo '# x' >> "$W/scripts/data-intent.sh" && mklock 0.7.4 1.0.0
(cd "$W" && "${g[@]}" add data scripts Cargo.lock Cargo.toml && "${g[@]}" commit -qm other)
check_job
expect "check, generated data, scripts, our version: build, why" "$(out build) $(out why)" "false nothing moved"
# Generator code moves them; a stop on it holds until main or a source moves.
echo '// x' >> "$W/crates/augur-data/src/aramkit.rs"
(cd "$W" && "${g[@]}" add crates && "${g[@]}" commit -qm code)
check_job
expect "check, generator code: build, why" "$(out build) $(out why)" "true hand files or data code changed"
gh_issue data-build "Data build stopped

<!-- reasons $H0 -->
<!-- stopped $(out key) -->"
check_job
expect "check, stopped on an inputs change: build" "$(out build)" false
expect "check, stopped on an inputs change: why" "$(out why)" \
  "stopped on these sources and this main; waiting for one to move"
gh_reset
# A dependency's lock entry moves them.
python3 -I "$here/data-action.py" inputs --repo "$W" --write "$W/data/sources/inputs.json"
(cd "$W" && "${g[@]}" add data && "${g[@]}" commit -qm publish2)
check_job
expect "check, after the second publish: build" "$(out build)" false
mklock 0.7.4 1.0.1
(cd "$W" && "${g[@]}" add Cargo.lock Cargo.toml && "${g[@]}" commit -qm dependency)
check_job
expect "check, a dependency moved: build, why" "$(out build) $(out why)" "true hand files or data code changed"
# No record (the data published before this, or a deleted seed): build once.
rm "$W/data/sources/inputs.json" && (cd "$W" && "${g[@]}" add -A data && "${g[@]}" commit -qm gone)
check_job
expect "check, no record: build, why" "$(out build) $(out why)" "true no record of the hand files and data code"
# The inputs can't be read (git answers everything but ls-tree): the check fails closed.
mkrepo 1 && gh_reset
real_git=$(command -v git)
mkdir -p "$tmp/nogit" && printf '#!/usr/bin/env bash\ncase " $* " in *" ls-tree "*) exit 128 ;; esac\nexec %q "$@"\n' \
  "$real_git" > "$tmp/nogit/git" && chmod +x "$tmp/nogit/git"
check_job PATH="$tmp/nogit:$PATH"
expect "check, inputs unreadable: exit 1" $rc 1
lacks "check, inputs unreadable: no build line" "$tmp/check.out" "build="

# The tiers and the play styles age apart. The tiers' commit 3 days old, the list's today, AramHex one seq above
# and the key already stopped on: only the tiers are late.
mkrepo 1 && mkix && gh_reset
commit_data 3 starter.json '{"patch": "16.24", "aramhex_seq": 27, "v": 2}' && commit_data 0 styles.json '{"v": 2}'
gh_issue data-build "Data build stopped

<!-- reasons $H0 -->
<!-- stopped $(key_of "$LINE") -->"
check_job
expect "check, tiers late: exit 0" $rc 0
valid "check, tiers late"
expect "check, tiers late: build, alarm, stale, stale_pack" \
  "$(out build) $(out alarm) $(out stale) $(out stale_pack)" "false false false true"
# A tiers commit today doesn't make 9-day-old play styles look fresh.
mkrepo 9 && gh_reset
commit_data 0 starter.json '{"patch": "16.24", "aramhex_seq": 27, "v": 2}'
check_job
expect "check, play styles late: stale, stale_pack" "$(out stale) $(out stale_pack)" "true false"
# A new patch's first seq moves tags.auto.json with the tiers: that commit is still the pack's alone, so it neither
# renews the play styles' age nor stands for their pack (this record has no seq).
mkrepo 9 && gh_reset
commit_data 9 styles.json '{"v": 1}'
printf '{"v": 2}\n' > "$W/data/tags.auto.json"
commit_data 0 starter.json '{"patch": "16.24", "aramhex_seq": 28}'
expect "check, tiers and tags commit: both files in it" "$(git -C "$W" diff --name-only HEAD~1 HEAD | tr '\n' ' ')" \
  "data/starter.json data/tags.auto.json "
check_job
expect "check, tiers and tags commit: stale, stale_pack" "$(out stale) $(out stale_pack)" "true false"
expect "check, tiers and tags commit: build, why" "$(out build) $(out why)" \
  "true play styles built from 16.24 seq 27 -> AramHex 16.24 seq 28"
# A tiers-only commit keeps the stop key.
mkrepo 1
check_job
k=$(out key)
commit_data 0 starter.json '{"patch": "16.24", "aramhex_seq": 27, "v": 2}'
check_job
expect "check, a tiers commit: the same key" "$(out key)" "$k"
# A record with no seq: the list's is the pack its last commit had, not the newer tiers published since.
commit_data 0 starter.json '{"patch": "16.24", "aramhex_seq": 28}'
check_job
expect "check, tiers ahead of the list: build, why" "$(out build) $(out why)" \
  "true play styles built from 16.24 seq 27 -> AramHex 16.24 seq 28"
# No commit of the tiers to date them by.
mkrepo 1
rm -rf "$W/.git"
(cd "$W" && "${g[@]}" init -q && "${g[@]}" add data/sources scripts crates Cargo.lock Cargo.toml &&"${g[@]}" commit -qm "no tiers" &&
  "${g[@]}" tag v0.4.1) || not_ok "a repo without the tiers' history"
check_job
expect "check, no commit of starter.json: exit 1" $rc 1
has "check, no commit of starter.json: says so" "$tmp/check.err" "no commit of data/starter.json to date it by"
mkix
gh_reset

# --- data-report-job.sh ------------------------------------------------------------------------
mkrepo 1
base=$(git -C "$W" rev-parse HEAD)
R="$tmp/report"
SUMMARY="$tmp/summary.md"
# leg <index> <ref> <exit> <OK count> [log text] [note]: one old-loader leg's files, as its step writes them.
leg() {
  printf '%s exit %s, %s of 4 OK\n' "$2" "$3" "$4" > "$R/old-loaders/ol-$1.txt"
  printf '%s\n' "${5:-test result: ok. 4 passed; 0 failed}" > "$R/old-loaders/log-$1.txt"
  printf '%s' "${6:-}" > "$R/old-loaders/notes-$1.txt"
}
# notice_md: a notice classify wrote for a publish.
notice_md() {
  cat > "$R/notice.md" << 'MD'
### Data build notes

```text
Notes
- a card lean
```
MD
}
# mkreport: the report folder of a build that passed, three legs that passed.
mkreport() {
  rm -rf "$R" && mkdir -p "$R/old-loaders"
  printf '%s\n' "$K" > "$R/key.txt"
  : > "$R/reasons.txt"
  cat > "$R/report.md" << 'MD'
### Data build: publish

```text
Styles: 3 changed
```
MD
  leg 0 v0.4.1 0 4
  leg 1 v0.5.0 0 4
  leg 2 "$base" 0 4
}
FAILED_LOG='test result: FAILED. 2 passed; 2 failed'
# rep [VAR=value...]: runs the report job on $R as after a clean scheduled publish, but for the arguments.
rep() {
  : > "$GH_LOG"
  : > "$ISSUE_LOG"
  : > "$SUMMARY"
  rm -f "$ISSUE_DIR"/*.txt
  (cd "$W" && env EVENT=schedule REF=refs/heads/main AUTOPUBLISH=true IN_PUBLISH= CHECK=success BUILD_WANTED=true \
    ALARM=false STALE=false STALE_PACK=false WHY="AramHex 16.24 seq 27 -> 16.24 seq 28" KEY="$K2" LEGS=3 BUILD_RESULT=success \
    VERDICT=publish TRANSIENT=false LOADERS=success PUBLISH=success OUTCOME=published COMMIT="$C" \
    RUN_URL=https://github.com/o/r/actions/runs/1 GITHUB_STEP_SUMMARY="$SUMMARY" "$@" \
    bash scripts/data-report-job.sh "$R" > "$tmp/rep.out" 2> "$tmp/rep.err")
  rc=$?
}
calls() { cut -f1 "$ISSUE_LOG" | tr '\n' ' ' | sed 's/ $//'; }
stop_hash() { awk -F'\t' '$1 == "stopped" { print $2 }' "$ISSUE_LOG"; }
stop_key() { awk -F'\t' '$1 == "stopped" { print $3 }' "$ISSUE_LOG"; }
TEXT="$ISSUE_DIR/stopped.txt"
# stops <name> <text> <key, or empty> [VAR=value...]: the run raises the data-build issue with that text and key.
stops() {
  local name=$1 text=$2 key=$3
  shift 3
  rep "$@"
  expect "$name: exit 0" $rc 0
  expect "$name: one data-build call" "$(calls)" stopped
  has "$name: the text" "$TEXT" "$text"
  expect "$name: the key" "$(stop_key)" "$key"
}
# quiet <name> <summary line> [VAR=value...]: the run raises nothing, asks to close an alarm that was for an
# unreadable source, and writes the line to its summary.
SETTLED='The sources read fine again; nothing else was waiting.'
quiet() {
  local name=$1 line=$2
  shift 2
  rep "$@"
  expect "$name: exit 0" $rc 0
  expect "$name: one call, settled" "$(cat "$ISSUE_LOG")" "settled"$'\t'"$SETTLED"
  has "$name: the summary line" "$SUMMARY" "$line"
  lacks "$name: nothing closed, so no line about it" "$SUMMARY" "$SETTLED"
}
NOBUILD=(BUILD_RESULT=skipped VERDICT= TRANSIENT= LOADERS=skipped PUBLISH=skipped OUTCOME= COMMIT=)
NOPUB=(LOADERS=skipped PUBLISH=skipped OUTCOME= COMMIT=)

gh_reset
mkreport
# Intent false: no issue, no gh call.
for args in "AUTOPUBLISH=" "AUTOPUBLISH=false" "REF=refs/heads/feature" "EVENT=workflow_dispatch AUTOPUBLISH= IN_PUBLISH=false"; do
  read -ra a <<< "$args"
  rep "${a[@]}" CHECK=failure
  expect "report, intent false ($args): exit 0" $rc 0
  expect "report, intent false ($args): no issue call" "$(calls)" ""
  expect "report, intent false ($args): no gh call" "$(grep -c . "$GH_LOG")" 0
done
rep EVENT=workflow_dispatch AUTOPUBLISH= IN_PUBLISH=true CHECK=failure
expect "report, a manual publish: it raises" "$(calls)" stopped

# The mapping.
stops "report, check failed" "The check job failed." "" CHECK=failure
has "report, check failed: the run's link" "$TEXT" "Run: https://github.com/o/r/actions/runs/1"
stops "report, alarm" "Waiting: AramHex went back: 16.23 seq 3 under ours 16.24 seq 27" "" BUILD_WANTED=false ALARM=true \
  WHY="AramHex went back: 16.23 seq 3 under ours 16.24 seq 27" "${NOBUILD[@]}"
quiet "report, nothing moved" "No build: nothing moved" BUILD_WANTED=false WHY="nothing moved" "${NOBUILD[@]}"
stops "report, build cancelled" "The build job was cancelled." "" BUILD_RESULT=cancelled VERDICT= "${NOPUB[@]}"
stops "report, build failed" "The build job ended: failure." "" BUILD_RESULT=failure VERDICT= "${NOPUB[@]}"
stops "report, verdict stop, keyed" "A check stopped the publish." "$K" VERDICT=stop TRANSIENT=false "${NOPUB[@]}"
has "report, verdict stop: report.md in the text" "$TEXT" "Styles: 3 changed"
lacks "report, verdict stop: no old loader line" "$TEXT" "old loader"
stops "report, verdict stop, transient" "A check stopped the publish." "" VERDICT=stop TRANSIENT=true "${NOPUB[@]}"
stops "report, verdict stop, no transient output" "A check stopped the publish." "" VERDICT=stop TRANSIENT= "${NOPUB[@]}"
stops "report, no verdict" "A check stopped the publish." "" VERDICT= TRANSIENT= "${NOPUB[@]}"
quiet "report, verdict unchanged" "The build changed nothing in data/." VERDICT=unchanged "${NOPUB[@]}"

leg 0 v0.4.1 101 2 "$FAILED_LOG"
leg 2 "$base" 101 0 "$FAILED_LOG"
stops "report, two legs failing" "An old Augur couldn't read the new data." "$K" LOADERS=failure PUBLISH=skipped OUTCOME= COMMIT=
has "report, two legs failing: v0.4.1 named" "$TEXT" "- old loader: v0.4.1 exit 101, 2 of 4 OK"
has "report, two legs failing: the base named" "$TEXT" "- old loader: $base exit 101, 0 of 4 OK"
lacks "report, two legs failing: the passing leg not named" "$TEXT" "v0.5.0"
mkreport
rm "$R/old-loaders/ol-2.txt"
stops "report, a leg left no result" "- old loader: 1 leg(s) left no result" "" LOADERS=failure PUBLISH=skipped OUTCOME= COMMIT=
mkreport
leg 1 v0.5.0 101 0 "error: failed to download from \`https://index.crates.io/\`"
stops "report, a leg that failed before cargo tested" "- old loader: v0.5.0 exit 101, 0 of 4 OK" "" LOADERS=failure \
  PUBLISH=skipped OUTCOME= COMMIT=
leg 1 v0.5.0 101 0 "error: could not compile \`augur-core\` (test \"old_loader\") due to 2 previous errors"
stops "report, a leg that didn't compile" "- old loader: v0.5.0 exit 101, 0 of 4 OK" "$K" LOADERS=failure \
  PUBLISH=skipped OUTCOME= COMMIT=
# legfails <name> <key, or empty> <log text>: one leg failing with that log; keyed or transient.
legfails() {
  leg 1 v0.5.0 101 0 "$3"
  stops "report, a leg's log: $1" "- old loader: v0.5.0 exit 101, 0 of 4 OK" "$2" LOADERS=failure \
    PUBLISH=skipped OUTCOME= COMMIT=
}
legfails "the lock file" "$K" "error: the lock file /w/Cargo.lock needs to be updated but --locked was passed to prevent this"
legfails "no test target" "$K" "error: no test target named \`old_loader\` in \`augur-core\` package"
legfails "no such package" "$K" "error: package ID specification \`augur-core\` did not match any packages"
legfails "a crate that won't download" "" "error: failed to get \`serde\` as a dependency of package \`augur-core v0.4.1\`"
legfails "a fetch that failed" "" "error: failed to fetch \`https://github.com/o/r\`"
legfails "a spurious network error" "" "warning: spurious network error (2 tries remaining): [7] Couldn't connect to server
error: failed to download from \`https://static.crates.io/crates/x/1.0.0/download\`"
legfails "a host that didn't resolve" "" "error: [6] Couldn't resolve host name (Couldn't resolve host 'index.crates.io')"
legfails "a timeout" "" "error: [28] Timeout was reached (Operation timed out after 30000 milliseconds)"
legfails "a reset connection" "" "error: [56] Failure when receiving data from the peer (Connection reset by peer)"
legfails "a network error, then a lock file error" "$K" "error: failed to download from \`https://index.crates.io/\`
error: the lock file /w/Cargo.lock needs to be updated but --locked was passed to prevent this"
legfails "no error line" "" "Updating crates.io index"
leg 1 v0.5.0 101 0 "error: the lock file /w/Cargo.lock needs to be updated but --locked was passed to prevent this"
rm "$R/old-loaders/log-1.txt"
stops "report, a failing leg with no log" "- old loader: v0.5.0 exit 101, 0 of 4 OK" "" LOADERS=failure \
  PUBLISH=skipped OUTCOME= COMMIT=
mkreport
stops "report, legs cancelled" "The old-loader legs were cancelled." "" LOADERS=cancelled PUBLISH=skipped OUTCOME= COMMIT=
stops "report, publish skipped" "The publish job ended: skipped." "" PUBLISH=skipped OUTCOME= COMMIT=
stops "report, publish cancelled" \
  "The publish job was cancelled; check main for a Data commit before dispatching again." "" PUBLISH=cancelled OUTCOME= COMMIT=

rep
expect "report, published: exit 0" $rc 0
expect "report, published: closes the issue" "$(cat "$ISSUE_LOG")" "published"$'\t'"$C"
has "report, published: the summary line" "$SUMMARY" "Published $C."
notice_md
rep
expect "report, published with a notice: exit 0" $rc 0
expect "report, published with a notice: both calls" "$(calls)" "published notice"
has "report, published with a notice: its text" "$ISSUE_DIR/notice.txt" "a card lean"
mkreport
leg 0 v0.4.1 0 4 "" "OLD-LOADER NOTE (augur-core 0.4.1): the built-in pack drops 2 cards: Alpha Card, Beta Card"
rep
expect "report, published, a leg's note: exit 0" $rc 0
expect "report, published, a leg's note: both calls" "$(calls)" "published notice"
has "report, published, a leg's note: in the notice" "$ISSUE_DIR/notice.txt" "Alpha Card, Beta Card"
mkreport

quiet "report, main moved" "Main moved during the run" OUTCOME=moved COMMIT=
stops "report, main moved while stale" "No play styles published for 7 days or more. This run: Main moved during the run" "" \
  OUTCOME=moved COMMIT= STALE=true
# A tiers-only publish: the issue stays open with the play styles' stop, keyed as the build's; nothing closes it.
stops "report, tiers alone" "The play styles stopped; the tiers were published alone." "$K" VERDICT=pack
has "report, tiers alone: the summary" "$SUMMARY" "Published the tiers alone: $C."
stops "report, tiers alone, transient" "The play styles stopped; the tiers were published alone." "" VERDICT=pack TRANSIENT=true
stops "report, tiers alone, a leg failed" "An old Augur couldn't read the new data." "" VERDICT=pack LOADERS=failure \
  PUBLISH=skipped OUTCOME= COMMIT=
# The two alarms on a quiet run, each named.
stops "report, tiers late" "No tiers published for 2 days or more. This run: No build: nothing moved" "" \
  BUILD_WANTED=false WHY="nothing moved" STALE_PACK=true "${NOBUILD[@]}"
stops "report, both late" \
  "No tiers published for 2 days or more. No play styles published for 7 days or more. This run: No build: nothing moved" "" \
  BUILD_WANTED=false WHY="nothing moved" STALE_PACK=true STALE=true "${NOBUILD[@]}"
quiet "report, data/ already main's" "data/ already equals main's" OUTCOME=unchanged COMMIT=
stops "report, push refused" "The push to main failed" "$K" PUBLISH=failure OUTCOME=refused COMMIT=
stops "report, unverified" "Pushed $C, but a raw file didn't read back with its sha256." "" PUBLISH=failure OUTCOME=unverified
stops "report, failed before main took the commit" \
  "The publish failed before main took the commit; nothing published. The next run tries again." "" PUBLISH=failure \
  OUTCOME=failed COMMIT=
stops "report, no outcome" \
  "The publish ended without an outcome (none); check main for a Data commit before dispatching again." "" OUTCOME= COMMIT=
stops "report, no outcome, a commit" "Pushed $C; the read-back didn't finish." "" PUBLISH=failure OUTCOME=
stops "report, an unknown outcome" \
  "The publish ended without an outcome (sideways); check main for a Data commit before dispatching again." "" \
  OUTCOME=sideways COMMIT=

# An alarm for an unreadable source alone: the run that raised it, then one that reads every source.
unread=(BUILD_WANTED=false WHY="unreadable: AramHex" "${NOBUILD[@]}")
good=(BUILD_WANTED=false WHY="nothing moved" "${NOBUILD[@]}")
rep "${unread[@]}"
expect "unreadable, not late: exit 0" $rc 0
expect "unreadable, not late: no issue call" "$(calls)" ""
# open_issues: how many data-build issues the fake gh holds.
open_issues() { python3 -I -c 'import json, sys; print(len(json.load(open(sys.argv[1])).get("data-build", [])))' "$GH_STATE"; }
# settles <name> <issues left open> <summary line, yes or no>: a good quiet run over what gh holds.
settles() {
  rep "${good[@]}"
  expect "$1: exit 0" $rc 0
  expect "$1: issues left open" "$(open_issues)" "$2"
  if [[ $3 == yes ]]; then has "$1: the summary line" "$SUMMARY" "$SETTLED"; else lacks "$1: no line" "$SUMMARY" "$SETTLED"; fi
}
gh_reset
rep "${unread[@]}" ALARM=true
expect "unreadable, late: raised" "$(calls)" stopped
rep "${unread[@]}"
expect "unreadable again: the alarm stays" "$(open_issues)" 1
settles "the next good read" 0 yes
# The same alarm over an earlier one: the newest text is what counts.
rep CHECK=failure
rep "${unread[@]}" ALARM=true
settles "a good read after a rewritten issue" 0 yes
rep "${unread[@]}" ALARM=true
rep CHECK=failure
settles "a later stop of another kind" 1 no
gh_reset
rep VERDICT=stop TRANSIENT=false "${NOPUB[@]}"
rep "${unread[@]}" ALARM=true
settles "a stopped key kept from a build stop" 1 no
gh_reset
rep "${unread[@]}" ALARM=true
rep "${good[@]}" GH_FAIL="issue close"
# Closing it can wait a day: the run stays green, says so, and leaves the alarm for the next one.
UNSETTLED="Couldn't close any alarm raised for an unreadable source; the next run tries again."
expect "gh failing: a quiet run's close: exit 0" $rc 0
has "gh failing: a quiet run's close: the summary warns" "$SUMMARY" "$UNSETTLED"
has "gh failing: a quiet run's close: the log warns" "$tmp/rep.err" "$UNSETTLED"
lacks "gh failing: a quiet run's close: no line that it closed" "$SUMMARY" "$SETTLED"
expect "gh failing: no gh call after the failed one" "$(tail -n 1 "$GH_LOG" | cut -d' ' -f1-2)" "issue close"
expect "gh failing: the alarm stays" "$(open_issues)" 1
settles "the good read after a failed close" 0 yes
rep "${good[@]}" STALE_PACK=true GH_FAIL="issue create"
if [[ $rc -ne 0 ]]; then ok; else not_ok "gh failing: a late alarm on a quiet run exits non-zero"; fi
gh_reset

# Hashes: the same stop gives the same hash whatever the run; a different stop, another.
alarm=(BUILD_WANTED=false ALARM=true WHY="AramHex went back: 16.23 seq 3 under ours 16.24 seq 27" "${NOBUILD[@]}")
rep "${alarm[@]}"
h1=$(stop_hash)
# (another repo in the URL too: the digits alone would read the same once normalized)
rep "${alarm[@]}" RUN_URL=https://github.com/o/other/actions/runs/2
expect "hash: an alarm twice, two runs" "$(stop_hash)" "$h1"
rep CHECK=failure
h1=$(stop_hash)
rep CHECK=failure RUN_URL=https://github.com/o/r/actions/runs/3
expect "hash: a transient stop twice, two runs" "$(stop_hash)" "$h1"
rep PUBLISH=failure OUTCOME=refused COMMIT=
h1=$(stop_hash)
leg 0 v0.4.1 101 2 "$FAILED_LOG"
rep LOADERS=failure PUBLISH=skipped OUTCOME= COMMIT=
h2=$(stop_hash)
if [[ -n $h1 && $h1 != "$h2" ]]; then ok; else not_ok "hash: refused, then a legs stop: two hashes"; fi
leg 0 v0.4.1 101 3 "$FAILED_LOG"
rep LOADERS=failure PUBLISH=skipped OUTCOME= COMMIT= RUN_URL=https://github.com/o/r/actions/runs/4
expect "hash: the same leg failing again, another count" "$(stop_hash)" "$h2"
mkreport
leg 1 v0.5.0 101 2 "$FAILED_LOG"
rep LOADERS=failure PUBLISH=skipped OUTCOME= COMMIT=
if [[ -n $h2 && $h2 != "$(stop_hash)" ]]; then ok; else not_ok "hash: a legs stop on v0.4.1, then on v0.5.0: two hashes"; fi
mkreport
leg 2 "$base" 101 0 "$FAILED_LOG"
rep LOADERS=failure PUBLISH=skipped OUTCOME= COMMIT=
h1=$(stop_hash)
leg 2 "$(hex d | cut -c1-40)" 101 0 "$FAILED_LOG"
rep LOADERS=failure PUBLISH=skipped OUTCOME= COMMIT=
if [[ -n $h1 && $h1 != "$(stop_hash)" ]]; then ok; else not_ok "hash: the base leg failing on another main: another hash"; fi
mkreport
printf 'B reason\na reason\n_x reason\n' > "$R/reasons.txt"
if [[ $(printf 'B\na\n' | LC_ALL=en_US.UTF-8 sort 2> /dev/null | head -1) == a ]]; then
  rep VERDICT=stop TRANSIENT=false "${NOPUB[@]}" LC_ALL=C
  h1=$(stop_hash)
  rep VERDICT=stop TRANSIENT=false "${NOPUB[@]}" LC_ALL=en_US.UTF-8
  if [[ -n $h1 && $h1 == "$(stop_hash)" ]]; then ok; else not_ok "hash: the same stop under two locales: one hash"; fi
else
  echo "note: no en_US.UTF-8 locale here, so the sort-locale check proves nothing on this machine"
fi
mkreport

# The stale path keeps the stored key: the check stops on it, the report raises the stale alarm.
mkrepo 9
K_NOW=$(key_of "$LINE")
gh_reset
gh_issue data-build "Data build stopped

<!-- reasons $H0 -->
<!-- stopped $K_NOW -->"
check_job
expect "stale: the check's build, alarm, stale" "$(out build) $(out alarm) $(out stale)" "false false true"
stale=(BUILD_WANTED="$(out build)" ALARM="$(out alarm)" STALE="$(out stale)" STALE_PACK="$(out stale_pack)"
  WHY="$(out why)" KEY="$(out key)" LEGS="$(out legs)" "${NOBUILD[@]}")
rep "${stale[@]}"
expect "stale: exit 0" $rc 0
expect "stale: one comment" "$(grep -c '^issue comment' "$GH_LOG")" 1
has "stale: the text" "$TEXT" \
  "No tiers published for 2 days or more. No play styles published for 7 days or more. This run: No build: stopped on these sources"
expect "stale: no key passed" "$(stop_key)" ""
(cd "$W" && bash scripts/data-issue.sh stopped-key > "$tmp/key.out" 2> /dev/null)
expect "stale: the stored key stays" "$(cat "$tmp/key.out")" "$K_NOW"
rep "${stale[@]}" RUN_URL=https://github.com/o/r/actions/runs/5
expect "stale, again: no gh call but the label check and the list" "$(grep -vcE '^(issue list|label create) ' "$GH_LOG")" 0
mkrepo 1
gh_reset

# A failing gh fails the run, so GitHub tells the owner.
rep CHECK=failure GH_FAIL="issue create"
if [[ $rc -ne 0 ]]; then ok; else not_ok "gh failing: a stop exits non-zero"; fi
gh_reset
gh_issue data-build "Data build stopped

<!-- reasons $H0 -->"
rep GH_FAIL="issue close"
if [[ $rc -ne 0 ]]; then ok; else not_ok "gh failing: a publish's close exits non-zero"; fi
gh_reset
notice_md
rep GH_FAIL="data-notice"
if [[ $rc -ne 0 ]]; then ok; else not_ok "gh failing: a notice exits non-zero"; fi
expect "gh failing: the notice came after the close" "$(calls)" "published notice"
mkreport
gh_reset

# The key when the report folder didn't download: the check's, unless it is the zero key.
rm "$R/key.txt"
stops "key: no key.txt, the check's key" "The push to main failed" "$K2" PUBLISH=failure OUTCOME=refused COMMIT=
stops "key: no key.txt, the zero key" "The push to main failed" "" PUBLISH=failure OUTCOME=refused COMMIT= KEY="$ZERO"
stops "key: no key.txt, a bad key" "The push to main failed" "" PUBLISH=failure OUTCOME=refused COMMIT= KEY=zzz
mkreport
stops "key: key.txt over the check's key" "The push to main failed" "$K" PUBLISH=failure OUTCOME=refused COMMIT=

printf 'data-jobs-test: %d passed, %d failed\n' "$passed" "$failed"
[[ $failed -eq 0 ]]
