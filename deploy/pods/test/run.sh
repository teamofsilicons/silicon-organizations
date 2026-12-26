#!/bin/bash
# Tests every call of the API over HTTP, against two copies of the server. It needs Docker, nothing else:
#
#   bash deploy/pods/test/run.sh [IMAGE] [PART...]
#
# Without IMAGE, or with "-", it builds organizations-pod. PART limits it to parts of api.py, for
# example: run.sh - logos votes. The exit code is not zero if one check failed.
given="${1:-}"
[ "$given" != - ] || given=""
[ $# = 0 ] || shift
. "$(dirname "$0")/pods.sh" "${given:-organizations-pod}"
world "$given"
migrate
copy 1
copy 2
test_program api.py "$@"
