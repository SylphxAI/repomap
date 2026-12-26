#!/usr/bin/env bash
# Apply config/money-catalogue.json through this repository's pinned OIDC workflow.
set -euo pipefail

for tool in curl jq awk sed; do
  command -v "$tool" >/dev/null 2>&1 || { echo "::error::$tool is needed on the runner"; exit 1; }
done
# Recovery needs an empty catalogue, never merchant or processor setup.
if ! catalogue=$(jq -cse 'select(. == [{spec: {features: [], products: []}}]) | .[0]' config/money-catalogue.json); then
  echo "::error::expected one empty recovery catalogue"; exit 1
fi
missing=""
for name in ACCESS_NAME ACTIONS_ID_TOKEN_REQUEST_URL ACTIONS_ID_TOKEN_REQUEST_TOKEN; do
  if [ -z "${!name:-}" ]; then missing="$missing $name"; fi
done
if [ -n "$missing" ]; then
  echo "::error::missing:$missing. The OIDC variables need permissions: id-token: write."
  exit 1
fi
work="${RUNNER_TEMP:-/tmp}"

jwt=$(curl -sS --fail-with-body \
  -H "Authorization: Bearer ${ACTIONS_ID_TOKEN_REQUEST_TOKEN}" \
  "${ACTIONS_ID_TOKEN_REQUEST_URL}&audience=sylphx-access" | jq -r '.value')
if [ -z "$jwt" ] || [ "$jwt" = "null" ]; then
  echo "::error::GitHub did not return an OIDC token"; exit 1
fi
echo "::add-mask::${jwt}"
body=$(jq -cn --arg name "$ACCESS_NAME" --arg token "$jwt" '{name:$name,token:$token}')
code=$(curl -sS -o "$work/access.out" -w '%{http_code}' -X POST \
  "https://api.sylphx.com/v1/access/github/token" \
  -H 'Content-Type: application/json' --data "$body")
if [ "$code" -ge 300 ]; then
  echo "::error::Access refused the token exchange for ${ACCESS_NAME} (${code})"; exit 1
fi
key=$(jq -r '.api_key//empty' "$work/access.out")
if [ -z "$key" ]; then
  echo "::error::Access answered without an api_key"; exit 1
fi
echo "::add-mask::${key}"
resource=$(jq -r '.key.name//empty' "$work/access.out" | sed 's#/api_keys/.*$##')
active_after_ms=$(jq -r '.active_after_ms//0' "$work/access.out")
rm -f "$work/access.out"
case "$resource" in
  orgs/*/projects/*/envs/*) ;;
  *) echo "::error::the key is not scoped to an environment"; exit 1 ;;
esac
if [ "$active_after_ms" -gt 0 ]; then
  sleep "$(awk -v ms="$active_after_ms" 'BEGIN { printf "%.3f", ms/1000 }')"
fi

url="https://api.sylphx.com/v1/${resource}/price_catalogs/default?allow_missing=true"
for attempt in {1..8}; do
  code=$(curl -sS -o "$work/patch.out" -w '%{http_code}' -X PATCH "$url" \
    -H "Authorization: Bearer ${key}" -H 'Content-Type: application/json' --data "$catalogue")
  if [[ "$code" == 2?? ]]; then
    echo "recovery catalogue applied to ${resource##*/}"
    exit 0
  fi
  if [ "$code" != 401 ] || ! grep -q 'not_yet_propagated' "$work/patch.out" || [ "$attempt" = 8 ]; then
    echo "::error::PATCH price_catalogs/default answered ${code}"; exit 1
  fi
  echo "::warning::Access key not yet propagated; retrying PATCH after 15 s" >&2
  sleep 15
done
