#!/bin/bash
# Shared by the tests in this folder and ../two-copies.sh: starts PostgreSQL, the stand-ins and the copies. Source it.
#
# Everything has a name that begins with organizations-test, opens no port on this computer, and is
# removed at the end, also after a failure. Secrets are made up here and end with the containers.
set -euo pipefail
exec < /dev/null
here="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
n=organizations-test
python=python:3.13-alpine
postgres=postgres:18-alpine
image="${1:-organizations-pod}"
[ -t 1 ] || export DOCKER_CLI_HINTS=false

clean() {
  docker ps -aq --filter "name=^$n-" | xargs docker rm -fv > /dev/null 2>&1 || true
  docker volume ls -q --filter "name=^$n-" | xargs docker volume rm > /dev/null 2>&1 || true
  docker network rm $n > /dev/null 2>&1 || true
}
ended() {
  local code=$?
  if [ "$code" != 0 ]; then
    for c in 1 2; do
      echo "-- The last warnings and errors of copy $c"
      docker logs $n-copy-$c 2>&1 | grep -vE '"level":"(INFO|DEBUG)"' | tail -12 | cut -c1-500 || true
    done
  fi
  clean
  exit "$code"
}
random() { od -An -N"$1" -tx1 /dev/urandom | tr -d ' \n'; }
sql() { docker exec $n-db psql -U postgres -d organizations -Atc "$1"; }

# A small Python program in a container of its own: name, then what to run.
program() {
  local name=$1
  shift
  docker create --name "$name" --network $n "$@" > /dev/null
  docker cp -q "$here" "$name:/test"
  docker start "$name" > /dev/null
}

world() {
  trap ended EXIT
  trap 'exit 130' INT TERM
  clean
  [ -n "${1:-}" ] || docker build -q -t "$image" "$here/../../.." > /dev/null
  docker network create --internal $n > /dev/null # no internet: a wrong address reaches nobody
  app_secret="sa_app_test_$(random 24)"
  pages=https://organizations.test
  backend=https://backend.organizations.test
  settings=(
    -e ORGANIZATIONS_ENVIRONMENT=test
    -e ORGANIZATIONS_DELIVERY=live
    -e ORGANIZATIONS_DATABASE_URL=postgres://organizations@$n-db/organizations
    -e "ORGANIZATIONS_SESSION_KEY=$(random 32)"
    -e "ORGANIZATIONS_APP_SECRET=$app_secret"
    -e SILICON_ORGANIZATIONS_URL=$pages
    -e SILICON_ORGANIZATIONS_BACKEND_URL=$backend
    -e SILICON_ACCOUNTS_URL=https://accounts.test
    -e SILICON_ACCOUNTS_BACKEND_URL=http://127.0.0.1:9000
    -e SILICON_TING_BACKEND_URL=http://127.0.0.1:9001
    -e SILICON_CONTACTS_BACKEND_URL=http://127.0.0.1:9002
    -e SILICON_APPS_BACKEND_URL=http://127.0.0.1:9003
  )
  docker run -d --name $n-db --network $n -e POSTGRES_HOST_AUTH_METHOD=trust $postgres > /dev/null
  program $n-neighbours -e "ORGANIZATIONS_APP_SECRET=$app_secret" -e ORGANIZATIONS_PAGES=$pages $python python -u /test/neighbours.py
  program $n-runner -e COPIES=$n-pod-1:8080,$n-pod-2:8080 -e NEIGHBOURS=$n-neighbours -e PYTHONDONTWRITEBYTECODE=1 \
    -e DATABASE=postgres://organizations@$n-db/organizations \
    -e ORGANIZATIONS_PAGES=$pages -e ORGANIZATIONS_BACKEND=$backend $python sleep 100000
  for c in 1 2; do program $n-pod-$c $python python -u /test/pod.py $n-neighbours; done
  database_ready $n-db
}
database_ready() {
  for _ in $(seq 90); do docker exec "$1" pg_isready -q -h 127.0.0.1 -U postgres && break || sleep 1; done
  docker exec "$1" psql -qU postgres -c 'CREATE ROLE organizations LOGIN' -c 'CREATE DATABASE organizations OWNER organizations'
}

# The server as a pod runs it: read-only disk, not root, no special rights, 128 MB.
server() {
  local name=$1 pod=$2 command=$3
  docker run -d --name "$name" --network "container:$n-pod-$pod" --read-only --memory 128m --memory-swap 128m \
    --cap-drop ALL --security-opt no-new-privileges "${settings[@]}" "$image" "$command" > /dev/null
}
copy() { server $n-copy-"$1" "$1" serve; }
migrate() { # two at the same moment, as two copies of a new version might
  server $n-migrate-1 1 migrate
  server $n-migrate-2 2 migrate
  local first second
  first=$(docker wait $n-migrate-1)
  second=$(docker wait $n-migrate-2)
  if [ "$first$second" != 00 ]; then
    echo "migrate failed ($first, $second)"
    docker logs $n-migrate-1
    docker logs $n-migrate-2
    return 1
  fi
}
# Starts a part of a test in the background and waits until it has written a file, which says that the
# host may do its part now. Its process is in $phase.
phase=""
start_phase() { # file, program, arguments...
  local file=$1
  shift
  docker exec $n-runner rm -f /tmp/running /tmp/stopped /tmp/started /tmp/holder
  test_program "$@" &
  phase=$!
  for _ in $(seq 600); do
    ! docker exec $n-runner test -e "$file" || break
    kill -0 $phase 2> /dev/null || break
    sleep 0.2
  done
}
# Ends a copy with a signal: $code is its exit code, $seconds how long it took.
end_copy() { # number, signal
  local begin
  begin=$(date +%s)
  docker kill -s "$2" $n-copy-"$1" > /dev/null
  code=$(docker wait $n-copy-"$1")
  seconds=$(($(date +%s) - begin))
  docker exec $n-runner touch /tmp/stopped
}
test_program() { docker exec $n-runner python -u "/test/$1" "${@:2}"; }
