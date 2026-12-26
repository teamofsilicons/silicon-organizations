#!/bin/bash
# All tests of the backend against a finished image. It builds nothing. It needs Docker, nothing else:
#
#   bash deploy/pods/test.sh IMAGE
#
# It ends with 0 only if every part ran and passed. A part that tested nothing has failed.
set -uo pipefail
cd "$(dirname "$0")" || exit 1
image="${1:-}"
[ -n "$image" ] || { echo "Say which image: bash deploy/pods/test.sh IMAGE" >&2; exit 2; }
docker image inspect "$image" > /dev/null || { echo "There is no Docker, or no image $image. Nothing was tested." >&2; exit 1; }
[ -f ../pod.yaml ] || { echo "deploy/pod.yaml is missing. Nothing was tested." >&2; exit 1; }

output=$(mktemp)
trap 'rm -f "$output"' EXIT
results=()
failed=0
# title, what its last lines must say when it really tested something, script
part() {
  local title=$1 proof=$2 script=$3 code said
  echo
  echo "######## $title"
  bash "$script" "$image" 2>&1 | tee "$output"
  code=${PIPESTATUS[0]}
  said=$(tail -n 60 "$output" | grep -E "$proof" | tail -1 | sed 's/^[= ]*//')
  if [ "$code" = 0 ] && [ -n "$said" ]; then
    results+=("PASSED  $title: $said")
  else
    results+=("FAILED  $title (exit code $code)")
    failed=1
  fi
}
some='[1-9][0-9]* checks, [1-9][0-9]* passed, 0 failed$'

part "The image alone" '^The image works alone\.$' try-image.sh
part "Every API call" "^== API test: $some" test/run.sh
part "One copy, ended in the middle of work" "^== One copy: $some" test/one-copy.sh
part "The database over TLS" "^== Database over TLS: $some" test/tls.sh
part "Two copies" "^== Two copies: $some" two-copies.sh

echo
echo "######## Result for $image"
printf '%s\n' "${results[@]}"
exit $failed
