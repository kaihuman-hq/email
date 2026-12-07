#!/bin/sh
# Fly volumes are created root-owned. Start as root only long enough to hand /data to the app
# user (once: skipped when the owner already matches), then drop privileges for good.
set -eu
APP_UID=10001
if [ "$(id -u)" = 0 ]; then
  if [ "$(stat -c %u /data)" != "$APP_UID" ]; then
    chown -R "$APP_UID:$APP_UID" /data
  fi
  exec setpriv --reuid="$APP_UID" --regid="$APP_UID" --clear-groups -- "$@"
fi
exec "$@"
