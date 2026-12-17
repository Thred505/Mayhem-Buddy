#!/usr/bin/env bash
# Tests for scripts/data-publish.sh against local bare repos. A post-receive hook serves each pushed
# commit's data/ as <served>/<sha>/data/* and <served>/main/data/*, read back through file:// URLs.
# No network. Run: bash scripts/data-publish-test.sh
set -uo pipefail
here=$(cd "$(dirname "$0")" && pwd)
pub="$here/data-publish.sh"
tmp=$(mktemp -d)
trap 'rm -rf "$tmp"' EXIT
export GIT_CONFIG_GLOBAL=/dev/null GIT_CONFIG_SYSTEM=/dev/null
export GIT_AUTHOR_NAME=Tester GIT_AUTHOR_EMAIL=t@example.com GIT_COMMITTER_NAME=Tester GIT_COMMITTER_EMAIL=t@example.com
passed=0
failed=0
ok() { passed=$((passed + 1)); }
not_ok() { failed=$((failed + 1)); printf 'not ok: %s\n' "$1"; }
check() { if [[ $2 -eq 0 ]]; then ok; else not_ok "$1"; fi; }

# setup <name>: sets origin, served, run (a clone of origin), art and rep (artifact and report dirs).
setup() {
  local d=$tmp/$1
  origin=$d/origin.git served=$d/served
  mkdir -p "$d" "$served"
  git init -q --bare -b main "$origin"
  cat > "$origin/hooks/post-receive" << HOOK
#!/usr/bin/env bash
while read -r old new ref; do
  [[ \$ref == refs/heads/main ]] || continue
  mkdir -p "$served/\$new" "$served/main"
  rm -rf "$served/main/data"
  git archive "\$new" data | tar -x -C "$served/\$new"
  git archive "\$new" data | tar -x -C "$served/main"
done
HOOK
  chmod +x "$origin/hooks/post-receive"
  git clone -q "$origin" "$d/seed" 2> /dev/null
  (
    cd "$d/seed" || exit 1
    git checkout -q -b main
    mkdir -p data/sources src
    echo '{"v":1}' > data/a.json
    echo old > data/sources/s.txt
    echo readme > README.md
    echo 'fn x() {}' > src/x.rs
    git add . && git commit -q -m seed && git push -q origin main 2> /dev/null
  )
  seed=$d/seed
  base=$(git -C "$seed" rev-parse HEAD)
  run=$d/run
  git clone -q "$origin" "$run" 2> /dev/null
  art=$d/art rep=$d/rep
  mkdir -p "$art" "$rep"
  cp -R "$seed/data" "$art/data"
  echo '{"v":2}' > "$art/data/a.json"
  mkmanifest
  printf 'Refresh the data\n\nA body line.\n' > "$rep/body.txt"
}
mkmanifest() { (cd "$art" && find data -type f | sort | xargs sha256sum) > "$rep/manifest.txt"; }
# go: runs the script in the run clone; sets rc, fd3 (file), err (file).
go() {
  fd3=$tmp/fd3 err=$tmp/err stdout=$tmp/stdout
  : > "$fd3"
  (cd "$run" && RAW_BASE="file://$served" READBACK_SECONDS=${READBACK_SECONDS:-5} RUN_URL=${RUN_URL:-} \
    bash "$pub" "$base" "$art" "$rep" 3> "$fd3" > "$stdout" 2> "$err")
  rc=$?
}
origin_head() { git -C "$origin" rev-parse main; }
has() { grep -qx "$1" "$fd3"; }

# happy path
setup happy
RUN_URL=https://github.com/o/r/actions/runs/123 go
check "happy: exit 0" $rc
if has outcome=published; then ok; else not_ok "happy: outcome published"; fi
head=$(origin_head)
if has "commit=$head"; then ok; else not_ok "happy: commit line"; fi
if [[ $(git -C "$origin" rev-list --count "$base..$head") -eq 1 ]]; then ok; else not_ok "happy: one commit on seed"; fi
if [[ $(git -C "$origin" log -1 --format='%an <%ae>' "$head") == 'github-actions[bot] <41898282+github-actions[bot]@users.noreply.github.com>' ]]; then ok; else not_ok "happy: bot author"; fi
msg=$(git -C "$origin" log -1 --format=%B "$head")
if [[ $msg == *'A body line.'* && $msg == *'Built and checked by the Data workflow: https://github.com/o/r/actions/runs/123'* ]]; then ok; else not_ok "happy: body and run line"; fi
outside=$(git -C "$origin" diff --name-only "$base" "$head" | grep -v '^data/' || true)
if [[ -z $outside ]]; then ok; else not_ok "happy: only data/ changed"; fi
if [[ ! -s $stdout ]]; then ok; else not_ok "happy: stdout empty"; fi

# a bad run url is left out
setup badurl
RUN_URL='https://example.com/x;rm' go
check "bad RUN_URL: published" $rc
if ! grep -q 'Built and checked' <<< "$(git -C "$origin" log -1 --format=%B)"; then ok; else not_ok "bad RUN_URL: left out"; fi

# moved by a README commit
setup moved1
(cd "$seed" && echo more >> README.md && git commit -qam readme && git push -q origin main 2> /dev/null)
moved=$(origin_head)
go
if [[ $rc -eq 3 ]]; then ok; else not_ok "moved (README): exit 3"; fi
if has outcome=moved; then ok; else not_ok "moved (README): outcome"; fi
if [[ $(origin_head) == "$moved" ]]; then ok; else not_ok "moved (README): origin untouched"; fi

# moved by a rename x.rs -> x.md
setup moved2
(cd "$seed" && git mv src/x.rs src/x.md && git commit -qm rename && git push -q origin main 2> /dev/null)
go
if [[ $rc -eq 3 ]]; then ok; else not_ok "moved (rename): exit 3"; fi

# base not an ancestor of origin/main
setup moved3
(cd "$seed" && git checkout -q --orphan other && git commit -q -m other --allow-empty && git push -q -f origin other:main 2> /dev/null)
go
if [[ $rc -eq 3 ]]; then ok; else not_ok "base not ancestor: exit 3"; fi

# the push loses a race: the hook-less trick, origin moves between fetch and push
setup race
cat > "$origin/hooks/pre-receive" << 'HOOK'
#!/usr/bin/env bash
echo "! [remote rejected] main -> main (fetch first)" >&2
exit 1
HOOK
chmod +x "$origin/hooks/pre-receive"
go
if [[ $rc -eq 3 ]]; then ok; else not_ok "push rejected as stale: exit 3"; fi

# manifest line that doesn't match
setup badsum
echo tampered > "$art/data/a.json"
go
if [[ $rc -eq 1 ]]; then ok; else not_ok "manifest mismatch: exit 1"; fi
if [[ $(origin_head) == "$base" ]]; then ok; else not_ok "manifest mismatch: nothing pushed"; fi

# manifest path outside data/
setup outside
echo x > "$art/README.md"
(cd "$art" && sha256sum README.md) >> "$rep/manifest.txt"
go
if [[ $rc -eq 1 ]]; then ok; else not_ok "path outside data/: exit 1"; fi
if [[ $(origin_head) == "$base" ]]; then ok; else not_ok "path outside data/: nothing pushed"; fi

# a file in the artifact the manifest doesn't list
setup extra
echo x > "$art/data/extra.json"
go
if [[ $rc -eq 1 ]]; then ok; else not_ok "unlisted file: exit 1"; fi

# body with a local path
setup path
echo 'built in /tmp/work' >> "$rep/body.txt"
go
if [[ $rc -eq 1 ]]; then ok; else not_ok "local path in body: exit 1"; fi
if [[ $(origin_head) == "$base" ]]; then ok; else not_ok "local path: nothing pushed"; fi

# the read-back sees one wrong file
setup wrong
cat > "$origin/hooks/post-receive" << HOOK
#!/usr/bin/env bash
while read -r old new ref; do
  mkdir -p "$served/\$new" "$served/main"
  git archive "\$new" data | tar -x -C "$served/\$new"
  git archive "\$new" data | tar -x -C "$served/main"
  echo wrong > "$served/\$new/data/a.json"
done
HOOK
start=$SECONDS
go
if [[ $rc -eq 4 ]]; then ok; else not_ok "wrong served file: exit 4"; fi
if has outcome=unverified; then ok; else not_ok "wrong served file: unverified"; fi
if [[ $((SECONDS - start)) -le 8 ]]; then ok; else not_ok "wrong served file: within the deadline"; fi
if grep -q '^commit=' "$fd3"; then ok; else not_ok "wrong served file: commit still reported"; fi

# main served wrong while the commit is right
setup wrongmain
cat > "$origin/hooks/post-receive" << HOOK
#!/usr/bin/env bash
while read -r old new ref; do
  mkdir -p "$served/\$new" "$served/main"
  git archive "\$new" data | tar -x -C "$served/\$new"
  git archive "\$new" data | tar -x -C "$served/main"
  echo wrong > "$served/main/data/a.json"
done
HOOK
go
if [[ $rc -eq 4 ]]; then ok; else not_ok "wrong main: exit 4"; fi

# a rule refuses the push
setup rule
cat > "$origin/hooks/pre-receive" << 'HOOK'
#!/usr/bin/env bash
echo "remote: error: GH013: Repository rule violations found" >&2
exit 1
HOOK
chmod +x "$origin/hooks/pre-receive"
go
if [[ $rc -eq 5 ]]; then ok; else not_ok "rule refusal: exit 5"; fi
if has outcome=refused; then ok; else not_ok "rule refusal: outcome refused"; fi
if ! grep -q '^commit=' "$fd3"; then ok; else not_ok "rule refusal: no commit line"; fi

# artifact equal to main's data/
setup same
rm -rf "$art/data" && cp -R "$seed/data" "$art/data" && mkmanifest
go
if [[ $rc -eq 6 ]]; then ok; else not_ok "unchanged: exit 6"; fi
if has outcome=unchanged; then ok; else not_ok "unchanged: outcome"; fi
if [[ $(origin_head) == "$base" ]]; then ok; else not_ok "unchanged: nothing pushed"; fi

# a file dropped from data/ is dropped from the commit
setup dropped
rm "$art/data/sources/s.txt" && mkmanifest
go
if [[ $rc -eq 0 ]]; then ok; else not_ok "dropped file: published"; fi
if ! git -C "$origin" cat-file -e main:data/sources/s.txt 2> /dev/null; then ok; else not_ok "dropped file: gone from main"; fi

# the script never forces
if ! grep -qE -- '--force|git push.*[[:space:]]-f|git push.*[[:space:]]\+' "$pub"; then ok; else not_ok "no force in the script"; fi

printf 'data-publish-test: %d passed, %d failed\n' "$passed" "$failed"
[[ $failed -eq 0 ]]
