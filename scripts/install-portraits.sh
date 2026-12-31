#!/bin/sh
# Optional, user-initiated installation from omoio-portraits v0.6.0.
# Omoio itself never runs Cargo or searches PATH for the reader.
set -eu
umask 077
case "$(uname -s)" in
  Linux) data="${XDG_DATA_HOME:-$HOME/.local/share}" ;;
  Darwin) data="$HOME/Library/Application Support" ;;
  *) echo "This installer supports Linux and macOS." >&2; exit 1 ;;
esac
case "$data" in
  /*) ;;
  *) echo "The data directory must be an absolute path." >&2; exit 1 ;;
esac
dest="$data/Omoio/tools/portraits-v0.6.0"
mkdir -p "$dest"
stage=$(mktemp -d "$dest/build.XXXXXXXX")
trap 'rm -rf "$stage"' EXIT
cargo install --locked --no-track --root "$stage" \
  --git https://github.com/Bertrram/omoio-portraits.git \
  --rev 360c0e3fd0222ef2d5d196d216e6d6222196800d omoio-portraits
file="$stage/bin/omoio-portraits"
if command -v sha256sum >/dev/null 2>&1; then
  sum=$(sha256sum < "$file")
else
  sum=$(shasum -a 256 < "$file")
fi
printf '%s\n' "${sum%% *}" > "$stage/sha256"
mv -f "$file" "$dest/omoio-portraits"
mv -f "$stage/sha256" "$dest/sha256"
echo "Installed the optional Omoio picture reader in $dest"
