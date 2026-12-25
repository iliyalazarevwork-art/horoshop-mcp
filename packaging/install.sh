#!/bin/sh
# Installs or updates horoshop-mcp on macOS and Linux:
#
#   curl -fsSL https://github.com/iliyalazarevwork-art/horoshop-mcp/releases/latest/download/install.sh | sh
#
# It takes the program for this computer from the latest release and puts it into
# ~/.local/bin. HOROSHOP_MCP_DIR sets another folder. It changes nothing else.
set -eu

repo=https://github.com/iliyalazarevwork-art/horoshop-mcp
from="${HOROSHOP_MCP_FROM:-$repo/releases/latest/download}"
dir="${HOROSHOP_MCP_DIR:-$HOME/.local/bin}"

case "$(uname -s) $(uname -m)" in
  Darwin*) system=macos ;;
  "Linux x86_64") system=linux-x64 ;;
  "Linux aarch64" | "Linux arm64") system=linux-arm64 ;;
  *)
    echo "There is no ready program for $(uname -s) $(uname -m). Build it from the source: $repo#install" >&2
    exit 1
    ;;
esac

name="horoshop-mcp-$system"
tmp="$(mktemp -d)"
trap 'rm -rf "${tmp:?}"' EXIT
curl -fsSL "$from/$name.tar.gz" -o "$tmp/$name.tar.gz"
tar xzf "$tmp/$name.tar.gz" -C "$tmp"

# A rename puts the new file in place in one step. A server that works now keeps the old one.
mkdir -p "$dir"
cp "$tmp/horoshop-mcp/horoshop-mcp" "$dir/.horoshop-mcp.new"
chmod 755 "$dir/.horoshop-mcp.new"
mv -f "$dir/.horoshop-mcp.new" "$dir/horoshop-mcp"

case ":$PATH:" in
  *":$dir:"*) run=horoshop-mcp ;;
  *) run="$dir/horoshop-mcp" ;;
esac
echo "Installed: $("$dir/horoshop-mcp" --version) in $dir"
echo
echo "Next:"
echo "  $run login      add your store"
echo "  $run connect    what to write in Claude, Cursor and other programs"
