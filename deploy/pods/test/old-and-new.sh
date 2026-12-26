#!/bin/bash
# Today's version and the new one side by side on one database, as they are while the new one is
# rolled out. It needs Docker and, without an image of the old version, git and the internet:
#
#   bash deploy/pods/test/old-and-new.sh [IMAGE] [OLD_IMAGE]
#
# This matters once: when a server from before the pods is replaced by the first pods.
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
check_all() { test_program old_and_new.py "$@"; }

# The old version has other names for its settings, and changes the database when it starts.
image_new=$image
settings_new=("${settings[@]}")
settings+=(
  -e "ORGANIZATIONS_PUBLIC_URL=$pages"
  -e ORGANIZATIONS_ACCOUNTS_URL=http://127.0.0.1:9000
  -e ORGANIZATIONS_TING_URL=http://127.0.0.1:9001
  -e ORGANIZATIONS_CONTACTS_URL=http://127.0.0.1:9002
  -e ORGANIZATIONS_APPS_URL=http://127.0.0.1:9003
)
image=$old
copy 1
check_all old
image=$image_new
settings=("${settings_new[@]}")
migrate
copy 2
check_all both
docker kill -s KILL $n-copy-1 > /dev/null
docker rm $n-copy-1 > /dev/null
copy 1
check_all new
