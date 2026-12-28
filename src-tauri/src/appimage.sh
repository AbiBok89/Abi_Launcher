#!/bin/sh
set -eu
src=$2
dst=$3
hash=$4
case "$hash" in ''|*[!0-9a-fA-F]*) exit 1 ;; esac
marker="$(dirname "$0")/failed-$hash"
i=0
while kill -0 "$1" 2>/dev/null; do
    i=$((i+1))
    [ "$i" -lt 100 ] || exit 1
    sleep 0.3
done
tmp=$(mktemp "$dst.XXXXXX")
trap 'rm -f -- "$tmp"' EXIT
cp -- "$src" "$tmp"
[ "$(sha256sum < "$tmp" | cut -d" " -f1)" = "$hash" ] || exit 1
chmod 755 "$tmp"
cp -p -- "$dst" "$tmp.previous"
mv -fT -- "$tmp.previous" "$dst.previous"
mv -fT -- "$tmp" "$dst"
nohup "$dst" >/dev/null 2>&1 &
child=$!
i=0
while kill -0 "$child" 2>/dev/null; do
    i=$((i+1))
    [ "$i" -le 20 ] || exit 0
    sleep 1
done
if ! wait "$child"; then
    touch "$marker"
    mv -fT -- "$dst.previous" "$dst"
    exit 1
fi
