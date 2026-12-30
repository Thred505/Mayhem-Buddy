#!/usr/bin/env bash
# Keeps one GitHub issue per label for the Data workflow, through gh (GH_TOKEN, GITHUB_REPOSITORY).
#   data-issue.sh stopped <text-file> <reasons-hash> [<stopped-key>]   the data-build issue
#   data-issue.sh notice <text-file> <reasons-hash>                    the data-notice issue
#   data-issue.sh published <commit>                                   close the open data-build issue
#   data-issue.sh settled <comment-text>                               close it if it was raised for an
#                                                                      unreadable source alone
#   data-issue.sh stopped-key                                          print the stored stopped key, or nothing
# Only the Actions bot's own open issue of a label counts; a person's issue is left alone. Markers live only
# in that issue's body, as its last lines; comments carry only text.
set -uo pipefail
repo=${GITHUB_REPOSITORY:?GITHUB_REPOSITORY is not set}
footer='Closing this issue makes the next run build again.'

# The names gh shows for the Actions bot in an issue's author.login. The first two are trusted by name;
# the plain "github-actions" only when gh also says author.is_bot is true (a person can register that
# name). A first dry run on the real repository confirms which one it uses; anything else is a person.
BOT_LOGINS='github-actions[bot] app/github-actions'
BOT_PLAIN_LOGIN='github-actions'

tmp=$(mktemp -d) || exit 1
trap 'rm -rf "$tmp"' EXIT

die() { echo "$1" >&2; exit 1; }

# find_issue <label>: sets number, cur_hash, cur_key and writes the body without its marker lines to
# $tmp/body-rest.txt. number is empty when the bot has no open issue of the label.
find_issue() {
  local label=$1 json out
  json=$(gh issue list --repo "$repo" --label "$label" --state open --limit 100 \
    --json number,author,body) || die "gh issue list failed"
  out=$(BOT_LOGINS=$BOT_LOGINS BOT_PLAIN_LOGIN=$BOT_PLAIN_LOGIN REST=$tmp/body-rest.txt python3 -I -c '
import json, os, re, sys
bots = os.environ["BOT_LOGINS"].split()
items = json.load(sys.stdin)
def is_bot(i):
    a = i.get("author") or {}
    login = a.get("login")
    return login in bots or (login == os.environ["BOT_PLAIN_LOGIN"] and a.get("is_bot") is True)
mine = [i for i in items if is_bot(i)]
mine.sort(key=lambda i: i["number"])
if not mine:
    print("number=")
    open(os.environ["REST"], "w").close()
    sys.exit(0)
issue = mine[0]
lines = (issue.get("body") or "").replace("\r", "").split("\n")
# Trailing marker lines count only when they sit outside a code fence.
end = len(lines)
while end > 0 and lines[end - 1].strip() == "":
    end -= 1
pat = re.compile(r"^<!-- (reasons|stopped) ([0-9a-f]{64}) -->$")
start = end
while start > 0 and pat.match(lines[start - 1]):
    start -= 1
fenced = sum(1 for l in lines[:start] if l.lstrip().startswith("```")) % 2 == 1
found = {}
if not fenced:
    for l in lines[start:end]:
        m = pat.match(l)
        found[m.group(1)] = m.group(2)
rest = lines[:start] if not fenced else lines[:end]
while rest and rest[-1].strip() == "":
    rest.pop()
open(os.environ["REST"], "w").write("\n".join(rest) + ("\n" if rest else ""))
print("number=%d" % issue["number"])
print("hash=%s" % found.get("reasons", ""))
print("key=%s" % found.get("stopped", ""))
' <<< "$json") || die "could not read the issue list"
  number=; cur_hash=; cur_key=
  local line
  while IFS= read -r line; do
    case $line in
      number=*) number=${line#number=} ;;
      hash=*) cur_hash=${line#hash=} ;;
      key=*) cur_key=${line#key=} ;;
    esac
  done <<< "$out"
}

# defuse <file>: quoted text must not carry a marker opener.
defuse() { sed 's/<!--/<!- -/g' "$1" | tr -d '\r'; }

# write_markers <hash> <key>: the marker lines.
write_markers() {
  printf '<!-- reasons %s -->\n' "$1"
  [[ -z $2 ]] || printf '<!-- stopped %s -->\n' "$2"
}

# ensure_label <label>: the label exists before anything lists by it, so a repo that never had it can't
# fail the first stop or publish. "Already exists" is the usual answer, and it is fine.
ensure_label() {
  gh label create "$1" --repo "$repo" --description "Raised by the Data workflow" > /dev/null 2>&1 || true
}

# raise <label> <title> <text-file> <hash> <key>
raise() {
  local label=$1 title=$2 text=$3 hash=$4 key=$5
  [[ -r $text ]] || die "no text file: $text"
  [[ $hash =~ ^[0-9a-f]{64}$ ]] || die "bad reasons hash"
  [[ -z $key || $key =~ ^[0-9a-f]{64}$ ]] || die "bad stopped key"
  ensure_label "$label"
  find_issue "$label"
  if [[ -z $number ]]; then
    { defuse "$text"; printf '\n%s\n\n' "$footer"; write_markers "$hash" "$key"; } > "$tmp/body.txt"
    gh issue create --repo "$repo" --label "$label" --title "$title" --body-file "$tmp/body.txt" > /dev/null \
      || die "gh issue create failed"
    return 0
  fi
  # A stop with no key keeps the stored key.
  local newkey=${key:-$cur_key}
  if [[ $hash != "$cur_hash" ]]; then
    defuse "$text" > "$tmp/comment.txt"
    gh issue comment "$number" --repo "$repo" --body-file "$tmp/comment.txt" > /dev/null \
      || die "gh issue comment failed"
    { cat "$tmp/comment.txt"; printf '\n%s\n\n' "$footer"; write_markers "$hash" "$newkey"; } > "$tmp/body.txt"
  elif [[ $newkey != "$cur_key" ]]; then
    { cat "$tmp/body-rest.txt"; echo; write_markers "$hash" "$newkey"; } > "$tmp/body.txt"
  else
    return 0
  fi
  gh issue edit "$number" --repo "$repo" --body-file "$tmp/body.txt" > /dev/null \
    || die "gh issue edit failed"
}

case ${1:-} in
  stopped)
    [[ $# -ge 3 && $# -le 4 ]] || die "usage: stopped <text-file> <reasons-hash> [<stopped-key>]"
    raise data-build "Data build stopped" "$2" "$3" "${4:-}" ;;
  notice)
    [[ $# -eq 3 ]] || die "usage: notice <text-file> <reasons-hash>"
    raise data-notice "Data build notes" "$2" "$3" "" ;;
  published)
    [[ $# -eq 2 ]] || die "usage: published <commit>"
    ensure_label data-build
    find_issue data-build
    if [[ -n $number ]]; then
      gh issue close "$number" --repo "$repo" --comment "Published in $2." > /dev/null \
        || die "gh issue close failed"
    fi ;;
  settled)
    [[ $# -eq 2 ]] || die "usage: settled <comment-text>"
    ensure_label data-build
    find_issue data-build
    # A stored key is a build stop's: closing its issue would make the next run build and stop again.
    [[ -n $number && -z $cur_key ]] || exit 0
    first=$(awk 'stop && NF { print; exit } /^## Data build stopped$/ { stop = 1 }' "$tmp/body-rest.txt")
    [[ $first == "Waiting: unreadable: "* ]] || exit 0
    gh issue close "$number" --repo "$repo" --comment "$2" > /dev/null || die "gh issue close failed"
    printf '%s\n' "$2" ;;
  stopped-key)
    find_issue data-build
    [[ -z $cur_key ]] || printf '%s\n' "$cur_key" ;;
  *) die "usage: data-issue.sh stopped|notice|published|settled|stopped-key ..." ;;
esac
