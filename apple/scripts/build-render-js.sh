#!/bin/sh
# Builds what the Mac and iPhone apps draw diagrams and math with, and its licences.
# The output is committed: run this after changing app/src/apple, app/src/lib/render{Math,Mermaid}.ts
# or the Mermaid or KaTeX version.
set -eu
cd "$(dirname "$0")/../../app"
out=../apple/WaymarkKit/Sources/WaymarkKit/Render
built=node_modules/.render

pnpm install --frozen-lockfile
pnpm exec vite build -c vite.render.config.ts

size=$(wc -c < "$built/render.js")
if [ "$size" -gt 4000000 ]; then
  echo "render.js is $size bytes, over 4,000,000" >&2
  exit 1
fi
if grep -oE 'url\([^)]*' "$built/render.css" | grep -qvE "^url\([\"']?data:"; then
  echo "render.css loads something that is not data:" >&2
  exit 1
fi

mkdir -p "$out" public
cp "$built/render.js" "$built/render.css" "$out/"
# The core package sits next to Mermaid, not at the top of node_modules.
# The KaTeX fonts are under another licence than KaTeX, which its package doesn't carry.
for file in mermaid/LICENSE mermaid/THIRD_PARTY_NOTICES mermaid/../@mermaid-js/core/THIRD_PARTY_NOTICES \
  katex/LICENSE; do
  printf '===== %s =====\n\n' "${file#mermaid/../}"
  cat "node_modules/$file"
  printf '\n'
done > "$out/licenses.txt"
{
  printf '===== KaTeX fonts =====\n\n'
  cat ../apple/scripts/katex-fonts-license.txt
} >> "$out/licenses.txt"
cp "$out/licenses.txt" public/licenses.txt
