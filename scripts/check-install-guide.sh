#!/bin/bash
# Runs every «mcp add» line of docs/install.md in the real program, as it is written there,
# and looks for the server in the list of that program.
#
#   scripts/check-install-guide.sh target/debug/horoshop-mcp
#
# It changes the settings of these programs, so run it on a computer that nobody uses:
# the workflow «Install guide» does this.
set -u
program="$(realpath "$1")"
bad=0
while read -r line; do
  cli="${line%% *}"
  echo "::group::$line"
  sh -c "${line//\/full\/path\/horoshop-mcp/$program}" < /dev/null
  show="mcp list"
  [ "$cli" = cline ] && show="config mcp"
  # shellcheck disable=SC2086 -- two words
  list="$(timeout 90 "$cli" $show < /dev/null 2>&1)"
  echo "$list"
  echo "::endgroup::"
  if grep -q horoshop <<< "$list"; then echo "✅ $cli"; else echo "❌ $cli" && bad=1; fi
done < <(grep -E '^[a-z]+ mcp add .*horoshop' "$(dirname "$0")/../docs/install.md")
exit $bad
