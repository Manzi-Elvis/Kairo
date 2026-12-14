#!/bin/sh
# Install the latest Kairo release on Linux or macOS:
#
#   curl -fsSL https://raw.githubusercontent.com/Manzi-Elvis/Kairo/main/install.sh | sh
#
# Optional environment variables:
#   KAIRO_VERSION      install a specific release tag, for example v0.33.0-alpha
#   KAIRO_INSTALL_DIR  where to install (default: $HOME/.kairo)
set -eu

REPO="Manzi-Elvis/Kairo"
INSTALL_DIR="${KAIRO_INSTALL_DIR:-$HOME/.kairo}"

case "$(uname -s)-$(uname -m)" in
  Linux-x86_64) target="x86_64-unknown-linux-gnu" ;;
  Darwin-arm64) target="aarch64-apple-darwin" ;;
  Darwin-x86_64) target="x86_64-apple-darwin" ;;
  *)
    echo "error: there is no prebuilt Kairo for $(uname -s) $(uname -m)." >&2
    echo "       Build it from source instead: cargo install --git https://github.com/$REPO kairo" >&2
    exit 1
    ;;
esac

if [ -n "${KAIRO_VERSION:-}" ]; then
  api="https://api.github.com/repos/$REPO/releases/tags/$KAIRO_VERSION"
else
  # The "latest" endpoint skips pre-releases, so list releases and take the newest.
  api="https://api.github.com/repos/$REPO/releases?per_page=1"
fi

fetch_api() {
  if [ -n "${GITHUB_TOKEN:-}" ]; then
    curl -fsSL -H "Authorization: Bearer $GITHUB_TOKEN" "$1"
  else
    curl -fsSL "$1"
  fi
}

echo "Looking up the Kairo release..."
url="$(fetch_api "$api" | grep -o "https://[^\"]*${target}\.tar\.gz" | head -n 1 || true)"
if [ -z "$url" ]; then
  echo "error: could not find a download for $target" >&2
  exit 1
fi

tmp="$(mktemp -d)"
trap 'rm -rf "$tmp"' EXIT

echo "Downloading $url"
curl -fsSL "$url" -o "$tmp/kairo.tar.gz"
tar -xzf "$tmp/kairo.tar.gz" -C "$tmp"

mkdir -p "$INSTALL_DIR/bin"
cp "$tmp"/kairo-*/kairo "$INSTALL_DIR/bin/kairo"
chmod +x "$INSTALL_DIR/bin/kairo"

echo "Installed: $("$INSTALL_DIR/bin/kairo" --version)"
case ":$PATH:" in
  *":$INSTALL_DIR/bin:"*) ;;
  *)
    echo
    echo "Add Kairo to your PATH by putting this line in your shell profile:"
    echo "  export PATH=\"$INSTALL_DIR/bin:\$PATH\""
    ;;
esac