#!/bin/bash
# Tries the image `organizations-pod` alone, without internet: `serve` refuses a missing or a live address
# and an empty database, `migrate` fills it (twice is
# fine), one copy gets ready with a read-only disk, and it stops within 25 seconds of the signal.
#
#   docker build -t organizations-pod . && bash deploy/pods/try-image.sh
#
# Everything it starts is named organizations-try-... and removed at the end.
set -euo pipefail
P=organizations-try
clean() { docker rm -f $P-pg $P-1 >/dev/null 2>&1 || true; docker network rm $P >/dev/null 2>&1 || true; }
clean; trap clean EXIT
fail() { echo "FAILED: $*"; docker logs $P-1 2>&1 | tail -20 || true; exit 1; }
docker image inspect organizations-pod --format 'image {{.Os}}/{{.Architecture}}, {{.Size}} bytes, user {{.Config.User}}'
docker network create --internal $P >/dev/null   # no way out to the internet
docker run -d --name $P-pg --network $P -e POSTGRES_HOST_AUTH_METHOD=trust -e POSTGRES_DB=organizations postgres:17-alpine >/dev/null
for _ in $(seq 120); do docker exec $P-pg pg_isready -h 127.0.0.1 -q && break; sleep 0.5; done
# Made up here, and good for nothing else. Nobody answers at these addresses.
addresses=(-e ORGANIZATIONS_ENVIRONMENT=try)
for name in ORGANIZATIONS ORGANIZATIONS_BACKEND ACCOUNTS ACCOUNTS_BACKEND TING_BACKEND CONTACTS_BACKEND APPS_BACKEND; do
  addresses+=(-e "SILICON_${name}_URL=http://$(echo "$name" | tr 'A-Z_' 'a-z-').localhost:9")
done
copy=(--read-only --memory 256m --network $P
  -e "ORGANIZATIONS_DATABASE_URL=postgres://postgres@$P-pg/organizations"
  -e ORGANIZATIONS_APP_SECRET=made-up-for-this-test
  -e ORGANIZATIONS_SESSION_KEY=made-up-for-this-test-0123456789abcdef)
without=("${copy[@]}")
copy+=("${addresses[@]}")
get() { docker exec $P-pg wget -qO- "http://$P-1:8080$1"; }

said=$(docker run --rm "${without[@]}" organizations-pod serve 2>&1) && fail "serve started without addresses"
grep -q SILICON_ACCOUNTS_BACKEND_URL <<<"$said" || fail "serve did not name the missing address: $said"
said=$(docker run --rm "${copy[@]}" -e SILICON_TING_BACKEND_URL=https://backend.ting.teamofsilicons.com organizations-pod serve 2>&1) && fail "serve started with a live address"
grep -q SILICON_TING_BACKEND_URL <<<"$said" || fail "serve did not name the live address: $said"
if docker run --rm "${copy[@]}" organizations-pod serve; then fail "serve started on an empty database"; fi
for _ in 1 2; do docker run --rm "${copy[@]}" organizations-pod migrate || fail "migrate"; done
docker run -d --name $P-1 "${copy[@]}" organizations-pod serve >/dev/null
for _ in $(seq 60); do get /readyz >/dev/null 2>&1 && break; sleep 0.25; done
ready=$(get /readyz) || fail "not ready"
alive=$(get /healthz) || fail "not alive"
echo "/readyz $ready, /healthz $alive"
sleep 5
docker stats --no-stream --format 'idle: {{.MemUsage}}, {{.CPUPerc}} CPU, {{.PIDs}} threads' $P-1
# Without its database it is alive but not ready, and comes back by itself.
docker pause $P-pg >/dev/null; sleep 1
docker run --rm --network $P postgres:17-alpine wget -qO- -T 8 "http://$P-1:8080/healthz" >/dev/null || fail "not alive without a database"
if docker run --rm --network $P postgres:17-alpine wget -qO- -T 8 "http://$P-1:8080/readyz" 2>/dev/null; then fail "ready without a database"; fi
docker unpause $P-pg >/dev/null
for _ in $(seq 60); do get /readyz >/dev/null 2>&1 && break; sleep 0.25; done
get /readyz >/dev/null || fail "not ready again"
start=$(date +%s); docker stop -t 30 $P-1 >/dev/null; took=$(($(date +%s) - start))
code=$(docker inspect $P-1 --format '{{.State.ExitCode}}')
echo "stopped after $took seconds with exit $code"
[ "$code" = 0 ] && [ "$took" -le 25 ] || fail "did not stop cleanly"
echo "The image works alone."
