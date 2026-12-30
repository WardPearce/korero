#!/usr/bin/env bash
# Prints PACKAGE_VERSION=<version> for $GITHUB_ENV. Release tags (v1.2.3) give their own version;
# other runs give the Cargo version with a dev suffix, such as 0.1.0-dev.42.
set -euo pipefail

if [ "${REF_TYPE:-}" = tag ]; then
  version="${REF_NAME#v}"
  if [[ "$REF_NAME" != v* || ! "$version" =~ ^(0|[1-9][0-9]*)\.(0|[1-9][0-9]*)\.(0|[1-9][0-9]*)(-[0-9A-Za-z.-]+)?$ ]]; then
    echo "::error::Release tag must be v followed by a semantic version (for example v1.2.3 or v1.2.3-beta.1)" >&2
    exit 1
  fi
else
  root="$(cd "$(dirname "$0")/.." && pwd)"
  version="$(sed -n 's/^version = "\(.*\)"$/\1/p' "$root/Cargo.toml" | head -n 1)-dev.${RUN_NUMBER:-0}"
fi
echo "PACKAGE_VERSION=$version"
