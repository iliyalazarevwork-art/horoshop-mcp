#!/bin/sh
# Makes the extension for Claude Desktop, one file for macOS and Windows:
#
#   packaging/claude-desktop/pack.sh <folder with the archives of a release>
#
# It takes horoshop-mcp-macos.tar.gz and horoshop-mcp-windows.zip from the folder and
# puts horoshop-mcp.mcpb next to them. It needs jq, unzip and Node.js.
set -eu

here="$(cd "$(dirname "$0")" && pwd)"
root="$here/../.."
files="$(cd "$1" && pwd)"
tmp="$(mktemp -d)"
trap 'rm -rf "${tmp:?}"' EXIT

tar xzf "$files/horoshop-mcp-macos.tar.gz" -C "$tmp"
unzip -q "$files/horoshop-mcp-windows.zip" 'horoshop-mcp/*.exe' -d "$tmp"

mkdir -p "$tmp/extension/server"
mv "$tmp/horoshop-mcp/horoshop-mcp" "$tmp/horoshop-mcp/horoshop-mcp.exe" "$tmp/extension/server/"
cp "$here/icon.png" "$root/LICENSE" "$root/THIRD_PARTY_NOTICES.md" "$tmp/extension/"
version="$(sed -n 's/^version = "\(.*\)"$/\1/p' "$root/Cargo.toml" | head -1)"
jq --arg version "$version" '.version = $version' "$here/manifest.json" > "$tmp/extension/manifest.json"

npx -y @anthropic-ai/mcpb@2.1.2 pack "$tmp/extension" "$files/horoshop-mcp.mcpb"
