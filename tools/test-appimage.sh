#!/bin/sh
set -eu
dir=$(mktemp -d)
trap 'rm -rf -- "$dir"' EXIT
cp "$(dirname "$0")/../src-tauri/src/appimage.sh" "$dir/apply.sh"
cd "$dir"
printf 'original' > 'game file'
printf '#!/bin/sh\nexit 1\n' > next
digest=$(sha256sum < next | cut -d' ' -f1)
if sh ./apply.sh 2147483647 "$PWD/next" "$PWD/game file" "$digest"; then exit 1; fi
test -e "failed-$digest"
test "$(cat 'game file')" = original
printf '#!/bin/sh\nexit 0\n' > next
digest=$(sha256sum < next | cut -d' ' -f1)
sh ./apply.sh 2147483647 "$PWD/next" "$PWD/game file" "$digest"
cmp next 'game file'
test "$(cat 'game file.previous')" = original
echo 'AppImage replacement and rollback OK'
