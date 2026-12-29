#!/usr/bin/env bash
#
# Checks that the crate version is consistent across the three documents that
# state it: Cargo.toml, CHANGELOG.md and SECURITY.md.
#
# A release moves all three together, so a version that reaches one document
# and not the others is drift. This is the mechanical check for that.
#
# Usage: scripts/check-version.sh
set -euo pipefail

root="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
cd "$root"

fail() {
  printf 'version check: %s\n' "$*" >&2
  exit 1
}

# The version comes from the [package] table of Cargo.toml. The table is
# tracked while the file is read, so a dependency that also carries a version
# key cannot be mistaken for the crate's own.
version="$(
  awk '
    /^[[:space:]]*\[[^]]*\][[:space:]]*$/ { section = $0; next }
    section == "[package]" && /^[[:space:]]*version[[:space:]]*=/ {
      if (match($0, /"[^"]*"/)) {
        print substr($0, RSTART + 1, RLENGTH - 2)
        exit
      }
    }
  ' Cargo.toml
)"

[ -n "$version" ] || fail "no version found in the [package] table of Cargo.toml"

# The changelog must have a heading for this exact version.
if ! awk -v want="## [$version]" '
  index($0, want) == 1 { found = 1 }
  END { exit found ? 0 : 1 }
' CHANGELOG.md; then
  fail "CHANGELOG.md has no '## [$version]' heading for version $version"
fi

# The security policy must say this release line is supported.
major_minor="${version%.*}"
if ! awk -F'|' -v want="$major_minor" '
  {
    entry = $2
    supported = $3
    gsub(/^[[:space:]]+|[[:space:]]+$/, "", entry)
    gsub(/^[[:space:]]+|[[:space:]]+$/, "", supported)
    # A cell may carry a note after the version, as in "0.2.x (current)".
    sub(/[ (].*$/, "", entry)
    if (entry == want ".x" || entry == want) {
      found = 1
      if (tolower(supported) == "yes") ok = 1
    }
  }
  END { exit (found && ok) ? 0 : 1 }
' SECURITY.md; then
  fail "SECURITY.md does not list $major_minor.x as supported (version $version)"
fi

printf 'version check: %s is consistent across Cargo.toml, CHANGELOG.md and SECURITY.md\n' "$version"
