#!/bin/sh
# Installs the latest Coflight release: coflight, coflight-claude and coflight-codex.
#
#   curl -fsSL https://raw.githubusercontent.com/junyeong-ai/coflight/main/install.sh | sh
#   curl -fsSL https://raw.githubusercontent.com/junyeong-ai/coflight/main/install.sh | sh -s -- --uninstall
#
# Run it again to upgrade. COFLIGHT_INSTALL_DIR names the folder, ~/.local/bin by default.
set -eu

repo=junyeong-ai/coflight
dir=${COFLIGHT_INSTALL_DIR:-$HOME/.local/bin}
binaries="coflight coflight-claude coflight-codex"

case "${1:-}" in
  "") ;;
  --uninstall)
    for binary in $binaries; do
      rm -f "$dir/$binary"
    done
    echo "coflight is removed from $dir"
    exit 0
    ;;
  *)
    echo "coflight: unknown argument $1; the only one is --uninstall" >&2
    exit 2
    ;;
esac

case "$(uname -s)-$(uname -m)" in
  Darwin-arm64) target=aarch64-apple-darwin ;;
  Darwin-x86_64) target=x86_64-apple-darwin ;;
  Linux-x86_64) target=x86_64-unknown-linux-musl ;;
  Linux-aarch64 | Linux-arm64) target=aarch64-unknown-linux-musl ;;
  *)
    echo "coflight: no release is built for $(uname -s) $(uname -m)" >&2
    exit 1
    ;;
esac

latest=$(curl -fsSLI -o /dev/null -w '%{url_effective}' "https://github.com/$repo/releases/latest")
tag=${latest##*/}
name="coflight-$tag-$target"
url="https://github.com/$repo/releases/download/$tag/$name.tar.gz"

work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT
curl -fsSL -o "$work/$name.tar.gz" "$url"
curl -fsSL -o "$work/$name.tar.gz.sha256" "$url.sha256"
if command -v sha256sum >/dev/null 2>&1; then
  (cd "$work" && sha256sum -c "$name.tar.gz.sha256" >/dev/null)
else
  (cd "$work" && shasum -a 256 -c "$name.tar.gz.sha256" >/dev/null)
fi
tar -xzf "$work/$name.tar.gz" -C "$work"

mkdir -p "$dir"
for binary in $binaries; do
  install -m 0755 "$work/$name/$binary" "$dir/$binary"
done

echo "coflight $tag is installed in $dir"
case ":$PATH:" in
  *":$dir:"*) ;;
  *) echo "coflight: $dir is not on PATH; add it to your shell's profile" >&2 ;;
esac
