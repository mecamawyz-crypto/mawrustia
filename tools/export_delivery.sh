#!/usr/bin/env bash
# Rebuild the offline delivery folder: everything needed to resume this project from a machine that
# has nothing but a browser.
#
# The repository is the source of truth, but the push to GitHub can be refused (the token this
# sandbox holds is a GitHub App user token without Contents:write), and a sandbox is not permanent.
# This produces one folder that is enough on its own: the full git history as a bundle, the sources
# as a tarball, the status file, and checksums. Re-running it is always safe - it replaces the
# folder's contents and nothing else.
#
#   bash tools/export_delivery.sh [OUT_DIR]
#
# Then serve it (any static server will do):
#
#   python3 -m http.server 12000 --directory "$OUT_DIR"
set -euo pipefail

OUT="${1:-/workspace/mawrustia-entrega}"
cd "$(git rev-parse --show-toplevel)"

BRANCH="$(git rev-parse --abbrev-ref HEAD)"
SHA="$(git rev-parse --short HEAD)"
STAMP="$(date -u +%Y-%m-%dT%H:%M:%SZ)"

if [ -n "$(git status --porcelain)" ]; then
  echo "warning: working tree is dirty; the bundle and tarball carry the last commit only" >&2
fi

mkdir -p "$OUT"
rm -f "$OUT"/mawrustia-src*.tar.gz "$OUT"/mawrustia.bundle "$OUT"/SHA256SUMS "$OUT"/COMMIT

# Every branch, and HEAD as a symbolic ref, so a plain `git clone` checks out the working branch
# instead of leaving an empty master.
git bundle create "$OUT/mawrustia.bundle" --all >/dev/null
git bundle verify "$OUT/mawrustia.bundle" >/dev/null

# Sources at HEAD, no .git, no build output.
git archive --format=tar.gz --prefix="mawrustia-$SHA/" -o "$OUT/mawrustia-src.tar.gz" HEAD

cp ESTADO.md "$OUT/ESTADO.md"
cp tools/delivery/index.html "$OUT/index.html"
cp tools/delivery/COMO-EMPEZAR.txt "$OUT/COMO-EMPEZAR.txt"

{
  echo "branch $BRANCH"
  echo "commit $SHA"
  echo "date   $STAMP"
  git --no-pager log -1 --format='subject %s'
} > "$OUT/COMMIT"

(
  cd "$OUT"
  sha256sum mawrustia.bundle mawrustia-src.tar.gz ESTADO.md > SHA256SUMS
)

chmod 644 "$OUT"/* 2>/dev/null || true
echo "wrote $OUT:"
ls -la "$OUT" | sed 1d
