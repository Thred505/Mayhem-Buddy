#!/usr/bin/env bash
# Tests for scripts/data-issue.sh with a stub gh first on PATH. The stub keeps its issues in a file,
# logs every call, and applies create/edit. No network. Run: bash scripts/data-issue-test.sh
set -uo pipefail
here=$(cd "$(dirname "$0")" && pwd)
issue="$here/data-issue.sh"
tmp=$(mktemp -d)
trap 'rm -rf "$tmp"' EXIT
mkdir "$tmp/bin"
passed=0
failed=0
ok() { passed=$((passed + 1)); }
not_ok() { failed=$((failed + 1)); printf 'not ok: %s\n' "$1"; }
check() { # <name> <condition exit code>
  if [[ $2 -eq 0 ]]; then ok; else not_ok "$1"; fi
}

cat > "$tmp/bin/gh" << 'SH'
#!/bin/sh
exec python3 -I "$0.py" "$@"
SH
cat > "$tmp/bin/gh.py" <<'PY'
import json, os, sys
a = sys.argv[1:]
state_path, log = os.environ["GH_STATE"], os.environ["GH_LOG"]
with open(log, "a") as f:
    f.write(" ".join(a) + "\n")
if os.environ.get("GH_FAIL") and os.environ["GH_FAIL"] in " ".join(a):
    sys.stderr.write("gh: boom\n")
    sys.exit(1)
def opt(name):
    return a[a.index(name) + 1] if name in a else None
state = json.load(open(state_path))
def save():
    json.dump(state, open(state_path, "w"))
def body_of(path):
    return open(path).read()
def record(kind, n, path):
    with open(log + ".bodies", "a") as f:
        f.write("== %s %s\n%s\n" % (kind, n, body_of(path)))
labels = state.setdefault("label names", {})  # a dict: the issue lists are the only list values
if a[:2] == ["issue", "list"]:
    # GH_LABELS_STRICT: listing by a label the repo doesn't have fails, as gh might
    if os.environ.get("GH_LABELS_STRICT") and opt("--label") not in labels:
        sys.stderr.write("could not find label %s\n" % opt("--label"))
        sys.exit(1)
    print(json.dumps(state.get(opt("--label"), [])))
elif a[:2] == ["issue", "create"]:
    label = opt("--label")
    items = state.setdefault(label, [])
    n = state.get("next", 100)
    state["next"] = n + 1
    record("create", n, opt("--body-file"))
    items.append({"number": n, "author": {"login": "github-actions[bot]", "is_bot": True}, "body": body_of(opt("--body-file"))})
    save()
elif a[:2] == ["issue", "edit"]:
    n = int(a[2])
    record("edit", n, opt("--body-file"))
    for items in state.values():
        if isinstance(items, list):
            for i in items:
                if i["number"] == n:
                    i["body"] = body_of(opt("--body-file"))
    save()
elif a[:2] == ["issue", "comment"]:
    record("comment", a[2], opt("--body-file"))
elif a[:2] == ["issue", "close"]:
    pass
elif a[:2] == ["label", "create"]:
    if a[2] in labels:
        sys.stderr.write("label already exists\n")
        sys.exit(1)
    labels[a[2]] = True
    save()
else:
    sys.exit(2)
PY
chmod +x "$tmp/bin/gh"
export PATH="$tmp/bin:$PATH" GH_STATE="$tmp/state.json" GH_LOG="$tmp/log" GITHUB_REPOSITORY=o/r

h1=$(printf 'a%.0s' {1..64}); h2=$(printf 'b%.0s' {1..64})
k1=$(printf '1%.0s' {1..64}); k2=$(printf '2%.0s' {1..64})
printf 'The build stopped: reason one\n' > "$tmp/t1.txt"
printf 'The build stopped: reason two\n' > "$tmp/t2.txt"
reset() { echo '{}' > "$GH_STATE"; : > "$GH_LOG"; : > "$GH_LOG.bodies"; unset GH_FAIL; }
calls() { grep -c "^$1" "$GH_LOG" || true; }
run() { bash "$issue" "$@" 2> "$tmp/err" > "$tmp/out"; }
# mkissue <label> <number> <login> <body> [is_bot: true|false, default true unless the login is "someone"]
mkissue() {
  python3 -I - "$GH_STATE" "$1" "$2" "$3" "$4" "${5:-}" << 'PY'
import json, sys
p, label, n, login, body, bot = sys.argv[1:]
isbot = (bot == "true") if bot else login != "someone"
s = json.load(open(p))
s.setdefault(label, []).append({"number": int(n), "author": {"login": login, "is_bot": isbot}, "body": body.replace("\\r", "\r").replace("\\n", "\n")})
json.dump(s, open(p, "w"))
PY
}
marker() { printf '<!-- reasons %s -->' "$1"; }

# no issue: create with both markers, then stopped-key prints the key
reset
run stopped "$tmp/t1.txt" "$h1" "$k1"; rc=$?
check "create exits 0" $rc
if grep -q '^label create data-build' "$GH_LOG"; then ok; else not_ok "label create called"; fi
if grep -q '^issue create .*--label data-build.*--body-file' "$GH_LOG"; then ok; else not_ok "issue create with label and body-file"; fi
grep -v "^$" "$GH_LOG.bodies" | tail -n 2 > "$tmp/last2"
want="$(marker "$h1")
<!-- stopped $k1 -->"
if [[ $(cat "$tmp/last2") == "$want" ]]; then ok; else not_ok "body ends with both markers"; fi
if grep -q 'Closing this issue makes the next run build again.' "$GH_LOG.bodies"; then ok; else not_ok "body has the footer"; fi
run stopped-key
if [[ $(cat "$tmp/out") == "$k1" ]]; then ok; else not_ok "stopped-key prints the key"; fi
# same hash, same key: no call beyond the label check and the list
: > "$GH_LOG"
run stopped "$tmp/t1.txt" "$h1" "$k1"
if [[ $(grep -vcE '^(issue list|label create) ' "$GH_LOG") -eq 0 ]]; then ok; else not_ok "same hash and key: only the label check and a list"; fi
# same hash, new key: edit only
: > "$GH_LOG"; : > "$GH_LOG.bodies"
run stopped "$tmp/t1.txt" "$h1" "$k2"
if grep -q 'reason one' "$GH_LOG.bodies" && grep -q "stopped $k2" "$GH_LOG.bodies"; then ok; else not_ok "key-only edit keeps the text and writes the new key"; fi
if [[ $(calls 'issue edit') -eq 1 ]]; then ok; else not_ok "new key: one edit"; fi
if [[ $(calls 'issue comment') -eq 0 ]]; then ok; else not_ok "new key: no comment"; fi
run stopped-key
if [[ $(cat "$tmp/out") == "$k2" ]]; then ok; else not_ok "stopped-key prints the new key"; fi
# different hash: comment + edit
: > "$GH_LOG"
run stopped "$tmp/t2.txt" "$h2" "$k2"
if [[ $(calls 'issue comment') -eq 1 && $(calls 'issue edit') -eq 1 ]]; then ok; else not_ok "new hash: comment and edit"; fi
# a keyed stop then a transient one: the stopped marker is kept
: > "$GH_LOG"
run stopped "$tmp/t1.txt" "$h1"
run stopped-key
if [[ $(cat "$tmp/out") == "$k2" ]]; then ok; else not_ok "transient stop keeps the key"; fi
if [[ $(calls 'issue edit') -eq 1 && $(calls 'issue comment') -eq 1 ]]; then ok; else not_ok "transient stop rewrote the reasons marker"; fi
# transient stop with the same hash: nothing
: > "$GH_LOG"
run stopped "$tmp/t1.txt" "$h1"
if [[ $(grep -vcE '^(issue list|label create) ' "$GH_LOG") -eq 0 ]]; then ok; else not_ok "transient repeat: no issue write"; fi

# CRLF body edited on the web
reset
mkissue data-build 7 github-actions[bot] "text\r\n\r\n$(marker "$h1")\r\n<!-- stopped $k1 -->\r\n"
run stopped-key
if [[ $(cat "$tmp/out") == "$k1" ]]; then ok; else not_ok "CRLF body: key read"; fi
# the login names
for login in github-actions app/github-actions; do
  reset
  mkissue data-build 7 "$login" "text\n\n$(marker "$h1")\n<!-- stopped $k1 -->\n"
  run stopped-key
  if [[ $(cat "$tmp/out") == "$k1" ]]; then ok; else not_ok "login $login counts"; fi
done
# a person's marker is ignored; the bot creates its own
reset
mkissue data-build 7 someone "text\n\n$(marker "$h1")\n<!-- stopped $k1 -->\n"
run stopped-key
if [[ ! -s $tmp/out ]]; then ok; else not_ok "person's issue: no key"; fi
run stopped "$tmp/t1.txt" "$h1" "$k2"
if [[ $(calls 'issue create') -eq 1 && $(calls 'issue edit') -eq 0 ]]; then ok; else not_ok "person's issue: bot creates its own"; fi
# two open issues: the bot's
reset
mkissue data-build 5 someone "x\n\n<!-- stopped $k2 -->\n"
mkissue data-build 9 github-actions[bot] "x\n\n$(marker "$h1")\n<!-- stopped $k1 -->\n"
run stopped-key
if [[ $(cat "$tmp/out") == "$k1" ]]; then ok; else not_ok "two issues: the bot's key"; fi
# a marker in a comment is not in the body: nothing to read (the list carries no comments)
# a marker inside the quoted fence
reset
mkissue data-build 7 github-actions[bot] "intro\n\`\`\`text\nsomething\n<!-- stopped $k1 -->\n"
run stopped-key
if [[ ! -s $tmp/out ]]; then ok; else not_ok "marker inside a fence: ignored"; fi
# a marker not at the end of the body
reset
mkissue data-build 7 github-actions[bot] "<!-- stopped $k1 -->\nmore text after\n"
run stopped-key
if [[ ! -s $tmp/out ]]; then ok; else not_ok "marker not in the last lines: ignored"; fi
# text containing a marker opener is defused
reset
printf 'quote <!-- stopped %s -->\n' "$k1" > "$tmp/t3.txt"
run stopped "$tmp/t3.txt" "$h1"
if ! grep -q 'quote <!--' "$GH_LOG.bodies"; then ok; else not_ok "marker opener left in the text"; fi
run stopped-key
if [[ ! -s $tmp/out ]]; then ok; else not_ok "quoted marker in the text is defused"; fi
# failing gh
for what in "issue list" "issue create"; do
  reset
  GH_FAIL=$what run stopped "$tmp/t1.txt" "$h1" "$k1"; rc=$?
  if [[ $rc -ne 0 ]]; then ok; else not_ok "failing '$what' exits non-zero"; fi
done
reset
mkissue data-build 7 github-actions[bot] "x\n\n$(marker "$h1")\n"
GH_FAIL="issue edit" run stopped "$tmp/t1.txt" "$h1" "$k1"; rc=$?
if [[ $rc -ne 0 ]]; then ok; else not_ok "failing edit exits non-zero"; fi
GH_FAIL="issue comment" run stopped "$tmp/t2.txt" "$h2" "$k1"; rc=$?
if [[ $rc -ne 0 ]]; then ok; else not_ok "failing comment exits non-zero"; fi
GH_FAIL="issue close" run published abc123; rc=$?
if [[ $rc -ne 0 ]]; then ok; else not_ok "failing close exits non-zero"; fi

# a user named github-actions (is_bot false) is ignored; with is_bot true it counts
reset
mkissue data-build 7 github-actions "x\n\n<!-- stopped $k1 -->\n" false
run stopped-key
if [[ ! -s $tmp/out ]]; then ok; else not_ok "plain login with is_bot false: ignored"; fi
run stopped "$tmp/t1.txt" "$h1" "$k2"
if [[ $(calls 'issue create') -eq 1 ]] && ! grep -qE '^issue (comment|edit) 7' "$GH_LOG"; then ok; else not_ok "plain login is_bot false: the bot creates its own, #7 untouched"; fi
# the list asks for no comments; a person's issue gets no comment or edit
listcalls=$(grep '^issue list' "$GH_LOG")
if ! grep -q comments <<< "$listcalls"; then ok; else not_ok "issue list asks for comments"; fi
reset
mkissue data-build 7 someone "x\n"
run stopped "$tmp/t2.txt" "$h2" "$k1"
if ! grep -qE '^issue (comment|edit|close) 7' "$GH_LOG"; then ok; else not_ok "a person's issue is touched"; fi

# published
reset
run published abc123
if [[ $(calls 'issue close') -eq 0 ]]; then ok; else not_ok "published with no issue: no close"; fi
mkissue data-build 7 github-actions[bot] "x\n\n$(marker "$h1")\n"
run published abc123
if grep -qF 'issue close 7 --repo o/r --comment Published in abc123.' "$GH_LOG"; then ok; else not_ok "published closes with the commit"; fi

# settled: closes only an issue raised for an unreadable source alone, with no stopped key
said='The sources read fine again; nothing else was waiting.'
waiting() { printf '## Data build stopped\\n\\n%s\\n\\nRun: u\\n\\n%s\\n' "$1" "$(marker "$h1")"; }
for line in 'Waiting: unreadable: AramHex' 'Waiting: unreadable: AramHex, aramkit'; do
  reset
  mkissue data-build 7 github-actions[bot] "$(waiting "$line")"
  run settled "$said"; rc=$?
  check "settled ($line): exit 0" $rc
  if grep -qF "issue close 7 --repo o/r --comment $said" "$GH_LOG"; then ok; else not_ok "settled ($line): closes with the text"; fi
  if [[ $(cat "$tmp/out") == "$said" ]]; then ok; else not_ok "settled ($line): prints the text it closed with"; fi
done
# left_open <name> <body>: settled exits 0, closes nothing and prints nothing.
left_open() {
  reset
  mkissue data-build 7 github-actions[bot] "$2"
  run settled "$said"; rc=$?
  check "settled, $1: exit 0" $rc
  if [[ $(calls 'issue close') -eq 0 && ! -s $tmp/out ]]; then ok; else not_ok "settled, $1: left open, nothing printed"; fi
}
left_open "a stopped key" "$(waiting 'Waiting: unreadable: AramHex')\n<!-- stopped $k1 -->"
left_open "a build stop" "$(waiting 'The play styles stopped; the tiers were published alone.')"
left_open "another wait" "$(waiting 'Waiting: AramHex went back: 16.23 seq 3 under ours 16.24 seq 27')"
left_open "the words further down" "$(waiting 'A check stopped the publish.\n\nWaiting: unreadable: AramHex')"
left_open "no heading" "Waiting: unreadable: AramHex\n\n$(marker "$h1")"
reset
run settled "$said"; rc=$?
check "settled, no open issue: exit 0" $rc
if [[ $(calls 'issue close') -eq 0 && ! -s $tmp/out ]]; then ok; else not_ok "settled, no open issue: nothing"; fi
reset
mkissue data-build 7 someone "$(waiting 'Waiting: unreadable: AramHex')"
run settled "$said"; rc=$?
check "settled, a person's issue: exit 0" $rc
if ! grep -qE '^issue (comment|edit|close) ' "$GH_LOG"; then ok; else not_ok "settled: a person's issue is touched"; fi
reset
mkissue data-build 7 github-actions[bot] "$(waiting 'Waiting: unreadable: AramHex')"
GH_FAIL="issue close" run settled "$said"; rc=$?
if [[ $rc -ne 0 && ! -s $tmp/out ]]; then ok; else not_ok "settled: a failing close exits non-zero and prints nothing"; fi

# notice twice with one hash: one comment (and the first creates)
reset
run notice "$tmp/t1.txt" "$h1"
if grep -q '^issue create .*--label data-notice' "$GH_LOG"; then ok; else not_ok "notice creates on data-notice"; fi
if ! grep -q '<!-- stopped' "$GH_LOG.bodies"; then ok; else not_ok "notice body has no stopped marker"; fi
run notice "$tmp/t1.txt" "$h1"
if [[ $(calls 'issue comment') -eq 0 ]]; then ok; else not_ok "notice same hash: no comment"; fi
run notice "$tmp/t2.txt" "$h2"
if [[ $(calls 'issue comment') -eq 1 ]]; then ok; else not_ok "notice new hash: one comment"; fi

# A repo without the label yet, where listing by a missing label fails: the label comes first.
reset
GH_LABELS_STRICT=1 run stopped "$tmp/t1.txt" "$h1" "$k1"; rc=$?
check "missing label: the first stop exits 0" $rc
if [[ $(calls 'issue create') -eq 1 ]]; then ok; else not_ok "missing label: the first stop raises its issue"; fi
first_label=$(grep -n '^label create data-build' "$GH_LOG" | head -1 | cut -d: -f1)
first_list=$(grep -n '^issue list' "$GH_LOG" | head -1 | cut -d: -f1)
if [[ -n $first_label && -n $first_list && $first_label -lt $first_list ]]; then ok; else not_ok "missing label: label create before the first list"; fi
GH_LABELS_STRICT=1 run stopped "$tmp/t1.txt" "$h1" "$k1"; rc=$?
check "missing label: the second stop, the label there, exits 0" $rc
if [[ $(calls 'issue create') -eq 1 ]]; then ok; else not_ok "missing label: the second stop raises no second issue"; fi
reset
GH_LABELS_STRICT=1 run published abc123; rc=$?
check "missing label: a publish that never stopped exits 0" $rc
if [[ $(calls 'issue close') -eq 0 ]]; then ok; else not_ok "missing label: a publish closes nothing"; fi
reset
GH_LABELS_STRICT=1 run notice "$tmp/t1.txt" "$h1"; rc=$?
check "missing label: the first notice exits 0" $rc

printf 'data-issue-test: %d passed, %d failed\n' "$passed" "$failed"
[[ $failed -eq 0 ]]
