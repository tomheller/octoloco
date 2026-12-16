#!/usr/bin/env bash
# Cut a release: bump the version, write the changelog section, commit, tag and
# push. Publishing happens in CI (.github/workflows/release.yml), which builds
# the installers into a DRAFT release for you to read and publish.
#
#   scripts/release.sh 0.2.0           a stable release
#   scripts/release.sh 0.2.0-beta.1    a pre-release
#   scripts/release.sh 0.2.0 --dry-run show what would change, touch nothing
set -euo pipefail
cd "$(dirname "$0")/.."

v="${1:-}"; dry="${2:-}"
[ -n "$v" ] || { echo "usage: scripts/release.sh X.Y.Z[-beta.N] [--dry-run]" >&2; exit 2; }
v="${v#v}"
tag="v$v"

[ "$(git rev-parse --abbrev-ref HEAD)" = main ] || { echo "not on main" >&2; exit 1; }
[ -z "$(git status --porcelain)" ] || { echo "working tree is not clean" >&2; exit 1; }
git fetch -q origin main
[ "$(git rev-parse HEAD)" = "$(git rev-parse origin/main)" ] || { echo "main is not in sync with origin/main" >&2; exit 1; }
git rev-parse -q --verify "refs/tags/$tag" >/dev/null && { echo "tag $tag already exists" >&2; exit 1; }

if [ "$dry" = "--dry-run" ]; then
  echo "would release $tag; changelog section:"; echo
  node scripts/release-notes.mjs "$v"
  exit 0
fi

node scripts/set-version.mjs "$v"
node scripts/release-notes.mjs "$v" --prepend >/dev/null
node scripts/set-version.mjs --check "$tag"
git add package.json CHANGELOG.md src-tauri/tauri.conf.json src-tauri/Cargo.toml src-tauri/Cargo.lock
git commit -q -m "chore(release): $tag"
git tag -a "$tag" -m "Octoloco $v"
git push origin main "$tag"
echo "pushed $tag; watch the Release workflow, then publish the draft release."
