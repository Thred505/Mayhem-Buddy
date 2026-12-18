# shellcheck shell=bash
# Sourced by the Data workflow's check, publish and report steps.
# intent: may this run publish and touch issues? Reads EVENT, REF, AUTOPUBLISH, IN_PUBLISH; prints true or false.
# Only main may. AUTOPUBLISH is the repository variable DATA_AUTOPUBLISH: "true" lets the schedule publish;
# unset or empty leaves only a manual run with publish on; anything else (false, False, no, ...) is the HOLD,
# and nothing publishes. Read lowercased and without spaces, failing closed.
# Tests: bash scripts/data-jobs-test.sh
intent() {
  local v p
  v=$(printf '%s' "${AUTOPUBLISH:-}" | tr -d '[:space:]' | tr '[:upper:]' '[:lower:]')
  p=$(printf '%s' "${IN_PUBLISH:-}" | tr -d '[:space:]' | tr '[:upper:]' '[:lower:]')
  if [[ ${REF:-} != refs/heads/main ]] || [[ -n $v && $v != true ]]; then echo false; return; fi
  if [[ ${EVENT:-} == schedule && $v == true ]] || [[ ${EVENT:-} == workflow_dispatch && $p == true ]]; then
    echo true; return
  fi
  echo false
}
