#!/bin/bash
# One copy of the server alone. It is ended in the middle of work, and a new one starts with nothing kept.
# Nothing that was saved may be lost, and nothing may happen twice. It needs Docker, nothing else:
#
#   bash deploy/pods/test/one-copy.sh [IMAGE]
given="${1:-}"
. "$(dirname "$0")/pods.sh" "${given:-organizations-pod}"
world "$given"
migrate
copy 1
one() { test_program one_copy.py "$@"; }
one before
# The signal, and for how many seconds no copy runs.
for round in "TERM 0" "KILL 0" "TERM 30" "KILL 30"; do
  read -r signal away <<< "$round"
  start_phase /tmp/running one_copy.py round "$signal" "$away"
  end_copy 1 "$signal"
  docker rm -f $n-copy-1 > /dev/null
  sleep "$away"
  docker run --rm --network "container:$n-pod-1" "${settings[@]}" "$image" migrate > /dev/null 2>&1 || echo "migrate failed"
  copy 1
  docker exec $n-runner touch /tmp/started
  wait $phase
  one ended "$signal" "$code" "$seconds"
done
one after
