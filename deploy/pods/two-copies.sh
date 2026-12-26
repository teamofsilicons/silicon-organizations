#!/bin/bash
# Two copies of the server from the same image, side by side on one database. It needs Docker, nothing else:
#
#   bash deploy/pods/two-copies.sh [IMAGE]
#
# Without IMAGE it builds organizations-pod. It checks that
#   1  what one copy saves, the other reads at once
#   2  a change through one copy reaches live views on the other
#   3  mails, notifications, ended votes and Accounts' events are handled once
#   4  a copy that is stopped loses no request, and sends its live views away
#   5  after a restart with nothing kept, everything is still there
# The result is printed per point. Then it starts test/run.sh, the test of every API call. The exit code is not zero if one check failed.
given="${1:-}"
. "$(dirname "$0")/test/pods.sh" "${given:-organizations-pod}"
world "$given"
two() { test_program two_copies.py "$@"; }
yes_if() { if "$@" > /dev/null 2>&1; then echo yes; else echo no; fi; }

echo "== Start"
refused_without_tables() {
  server $n-early 1 serve
  [ "$(docker wait $n-early)" != 0 ]
}
two host start "without migrate the server says so and stops" "$(yes_if refused_without_tables)"
migrate
copy 1
two alone 3
copy 2
two 1 1

is() { [ "$(docker inspect -f "$2" $n-copy-"$1")" = "$3" ]; }
for c in 1 2; do
  two host start "copy $c has a read-only disk" "$(yes_if is $c '{{.HostConfig.ReadonlyRootfs}}' true)"
  two host start "copy $c has 128 MB" "$(yes_if is $c '{{.HostConfig.Memory}}' 134217728)"
  user=$(docker top $n-copy-$c -eo uid,comm | awk 'NR==2 {print $1}')
  two host start "copy $c does not run as root" "$(yes_if [ "$user" != 0 ])" "user $user"
done

two 2 2
two 3 3
addresses=$(docker inspect -f "{{range .NetworkSettings.Networks}}'{{.IPAddress}}'{{end}}" $n-pod-1 $n-pod-2 | paste -sd, -)
most=$(sql "SELECT max(n) FROM (SELECT count(*) n FROM pg_stat_activity WHERE client_addr IN ($addresses) GROUP BY client_addr) c")
two host 3 "each copy has at most 5 database connections (most: $most)" "$(yes_if [ "${most:-9}" -le 5 ])"
memory=$(docker stats --no-stream --format '{{.MemUsage}}' $n-copy-1 $n-copy-2 | awk '{print $1}' | xargs)
echo "        memory after this work: $memory"

# Starts a phase, waits until it has written a file, and gives what is in it.
phase=""
start_phase() { # phase, point, file
  docker exec $n-runner rm -f /tmp/running /tmp/stopped /tmp/holder
  two "$1" "$2" &
  phase=$!
  for _ in $(seq 400); do
    ! docker exec $n-runner test -e "$3" || break
    kill -0 $phase 2> /dev/null || break
    sleep 0.2
  done
}
stop_copy_1() {
  local started code
  started=$(date +%s)
  docker kill -s TERM $n-copy-1 > /dev/null
  code=$(docker wait $n-copy-1)
  seconds=$(($(date +%s) - started))
  docker exec $n-runner touch /tmp/stopped
  wait $phase
  two ended 4 "$code" "$seconds"
}

start_phase kill 3 /tmp/holder
holder=$(docker exec $n-runner cat /tmp/holder)
docker kill -s KILL $n-copy-"$holder" > /dev/null
wait $phase
docker rm -f $n-copy-"$holder" > /dev/null
copy "$holder"

start_phase stop 4 /tmp/running
stop_copy_1

for c in 1 2; do
  two host start "copy $c was never ended for its memory" "$(yes_if is $c '{{.State.OOMKilled}}' false)"
  two host start "copy $c logs one JSON object per line" "$(docker logs $n-copy-$c 2>&1 | docker exec -i $n-runner python -c 'import json,sys
print("yes" if [json.loads(line) for line in sys.stdin] else "no")' 2> /dev/null || echo no)"
done
docker rm -f $n-copy-1 $n-copy-2 > /dev/null
copy 1
copy 2
two 5 5

start_phase late 4 /tmp/running
stop_copy_1
failed=0
two summary all || failed=1

echo
echo "== Every call of the API"
bash "$here/run.sh" "$image" || failed=1
exit $failed
