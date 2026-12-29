#!/bin/bash
# Going back: the version from before the pods starts again on a database that the new version has
# worked on, and later the new one takes over once more. One copy runs at a time. It needs Docker and,
# without an image of the old version, git and the internet, because it builds one:
#
#   bash deploy/pods/test/going-back.sh [IMAGE] [OLD_IMAGE]
#
# Not part of test.sh. It matters until the first pods have proved themselves.
given="${1:-}"
old="${2:-}"
. "$(dirname "$0")/pods.sh" "${given:-organizations-pod}"
root="$here/../../.."
before=b32880f933eabe825bb0aca8f56d86784a8087b4
if [ -z "$old" ]; then
  old=organizations-before
  source=$(mktemp -d)
  git -C "$source" init -q
  git -C "$source" fetch -q --depth 1 https://github.com/teamofsilicons/silicon-organizations.git $before
  git -C "$source" checkout -q FETCH_HEAD
  cp "$root/Dockerfile" "$root/.dockerignore" "$source/"
  docker build -q -t $old "$source" > /dev/null
  rm -rf "$source"
fi
world "$given"
part() { test_program going_back.py "$@"; }

new=$image
new_settings=("${settings[@]}")
# The old version has other names for its settings, and changes the database when it starts.
old_settings=("${settings[@]}"
  -e "ORGANIZATIONS_PUBLIC_URL=$pages"
  -e ORGANIZATIONS_ACCOUNTS_URL=http://127.0.0.1:9000
  -e ORGANIZATIONS_TING_URL=http://127.0.0.1:9001
  -e ORGANIZATIONS_CONTACTS_URL=http://127.0.0.1:9002
  -e ORGANIZATIONS_APPS_URL=http://127.0.0.1:9003
)
use_old() { image=$old settings=("${old_settings[@]}"); }
use_new() { image=$new settings=("${new_settings[@]}"); }
stop() {
  docker stop -t 30 $n-copy-1 > /dev/null
  docker rm $n-copy-1 > /dev/null
}

use_old
copy 1
part old
stop
use_new
migrate
copy 1
part new
stop
# The step from ../README.md: the old version does not know changes 7 and 8 and would refuse to start.
sql "DELETE FROM _sqlx_migrations WHERE version > 6" > /dev/null
use_old
copy 1
part back
stop
use_new
migrate
copy 1
part again
part summary
