#!/bin/bash
# The database over TLS, as on AWS: the server checks the certificate and the host name.
#
#   bash deploy/pods/test/tls.sh [IMAGE]
#
# Two authorities are made up here. PostgreSQL has a certificate from the first one. The authority
# file is where every pod has it: /certificates/rds.pem.
given="${1:-}"
. "$(dirname "$0")/pods.sh" "${given:-organizations-pod}"
world "$given"
echo "== Database over TLS"

made=$(mktemp -d)
authority() { # name
  printf '[req]\ndistinguished_name=dn\n[dn]\n[ca]\nbasicConstraints=critical,CA:TRUE\nkeyUsage=critical,keyCertSign\nsubjectKeyIdentifier=hash\n' > "$made/$1.cnf"
  openssl req -x509 -newkey rsa:2048 -nodes -days 2 -config "$made/$1.cnf" -extensions ca -subj "/CN=Made-up authority $1" \
    -keyout "$made/$1.key" -out "$made/$1.pem" 2> /dev/null
}
authority right
authority wrong
openssl req -newkey rsa:2048 -nodes -config "$made/right.cnf" -subj "/CN=$n-tls" -keyout "$made/server.key" -out "$made/server.csr" 2> /dev/null
printf 'basicConstraints=CA:FALSE\nsubjectAltName=DNS:%s\nextendedKeyUsage=serverAuth\n' "$n-tls" > "$made/server.cnf"
openssl x509 -req -in "$made/server.csr" -CA "$made/right.pem" -CAkey "$made/right.key" -CAcreateserial -days 2 \
  -extfile "$made/server.cnf" -out "$made/server.pem" 2> /dev/null

# Volumes, because nothing can be copied into a container with a read-only disk.
volume() { # name, file in it, source
  docker volume create "$n-$1" > /dev/null
  docker create --name "$n-fill" -v "$n-$1:/to" $python true > /dev/null
  docker cp -q "$made/$3" "$n-fill:/to/$2"
  docker rm "$n-fill" > /dev/null
}
volume right rds.pem right.pem
volume wrong rds.pem wrong.pem
volume server server.pem server.pem
volume server server.key server.key
rm -rf "$made"
docker run --rm -v $n-server:/tls $postgres sh -c 'chown -R postgres /tls && chmod 600 /tls/server.key && chmod 644 /tls/server.pem'
docker run -d --name $n-tls --network $n --network-alias $n-tls-other-name -v $n-server:/tls -e POSTGRES_HOST_AUTH_METHOD=trust $postgres \
  -c ssl=on -c ssl_cert_file=/tls/server.pem -c ssl_key_file=/tls/server.key > /dev/null
database_ready $n-tls
in_tls() { docker exec $n-tls psql -qAtU postgres -d organizations -c "$1"; }
passed=0
failed=0
check() { # title, command...
  local title=$1
  shift
  if "$@"; then
    passed=$((passed + 1))
    echo "  ok    $title"
  else
    failed=$((failed + 1))
    echo "  FAIL  $title"
    docker logs $n-try 2>&1 | tail -3 | cut -c1-400 || true
  fi
}

plain=("${settings[@]}")
# Starts the image with this authority, host name and command.
try() { # volume, host, command
  settings=("${plain[@]}" -v "$n-$1:/certificates:ro"
    -e "ORGANIZATIONS_DATABASE_URL=postgres://organizations@$2/organizations?sslmode=verify-full&sslrootcert=/certificates/rds.pem")
  docker rm -f $n-try > /dev/null 2>&1 || true
  server $n-try 1 "$3"
}
ends_with() { # wanted code, or "not 0", within a minute
  local code
  for _ in $(seq 60); do
    [ "$(docker inspect -f '{{.State.Running}}' $n-try)" = false ] && break || sleep 1
  done
  [ "$(docker inspect -f '{{.State.Running}}' $n-try)" = false ] || return 1
  code=$(docker inspect -f '{{.State.ExitCode}}' $n-try)
  if [ "$1" = 0 ]; then [ "$code" = 0 ]; else [ "$code" != 0 ]; fi
}
no_tables() { [ "$(in_tls "SELECT count(*) FROM pg_tables WHERE schemaname='public'")" = 0 ]; }
says_certificate() { docker logs $n-try 2>&1 | grep -iE 'certificate|tls|ssl' > /dev/null; }
ready() {
  for _ in $(seq 60); do
    docker exec $n-runner python -c "import urllib.request; urllib.request.urlopen('http://$n-pod-1:8080/readyz', timeout=3)" 2> /dev/null && return 0 || sleep 1
  done
  return 1
}
encrypted() { [ "$(in_tls "SELECT count(*)>1 AND bool_and(ssl) FROM pg_stat_ssl JOIN pg_stat_activity USING(pid) WHERE usename='organizations'")" = t ]; }

for case in "wrong $n-tls:another authority" "right $n-tls-other-name:another host name" "none $n-tls:no authority file"; do
  read -r file host <<< "${case%%:*}"
  try "$file" "$host" migrate
  check "migrate refuses ${case#*:}" ends_with "not 0"
  check "and says that it is about the certificate" says_certificate
done
check "none of them changed the database" no_tables
try right $n-tls migrate
check "migrate works with the right authority and host name" ends_with 0
for case in "wrong $n-tls:another authority" "right $n-tls-other-name:another host name"; do
  read -r file host <<< "${case%%:*}"
  try "$file" "$host" serve
  check "serve refuses ${case#*:}" ends_with "not 0"
done
try right $n-tls serve
check "serve gets ready with the right authority and host name" ready
check "all its database connections are encrypted" encrypted
echo "== Database over TLS: $((passed + failed)) checks, $passed passed, $failed failed"
[ $failed = 0 ]
