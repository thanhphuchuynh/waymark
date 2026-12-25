#!/bin/sh
# Builds Waymark.app, runs it on a throwaway notes folder, screenshots it, has an agent add a
# note through the bundled waymark-mcp, quits, and checks the note was saved.
# Screenshots need Screen Recording permission for the terminal; without it they're skipped.
set -eu
ROOT=$(cd "$(dirname "$0")/../.." && pwd)
OUT="$ROOT/apple/build/smoke"
DATA=$(mktemp -d)
APP="$ROOT/apple/build/dd/Build/Products/Debug/Waymark.app"
MCP="$APP/Contents/Helpers/waymark-mcp"
cd "$ROOT"
rm -rf "$OUT"; mkdir -p "$OUT"

xcodegen --spec apple/project.yml --quiet
xcodebuild -project apple/Waymark.xcodeproj -scheme Waymark -derivedDataPath apple/build/dd build -quiet

# Through `open`, so the app comes to the front (with Stage Manager on, a background app's
# window is only a thumbnail). It takes focus for a few seconds.
open -n "$APP" --args --data-dir "$DATA"
i=0; until PID=$(pgrep -f "Waymark --data-dir $DATA") || [ $i -ge 40 ]; do sleep 0.25; i=$((i+1)); done
[ -n "${PID:-}" ] || { echo "smoke: the app didn't start"; exit 1; }
trap 'kill $PID 2>/dev/null || true; rm -rf "$DATA"' EXIT

shot() {
  sleep "$2"
  if id=$(swift "$ROOT/apple/scripts/window-id.swift" $PID 2>/dev/null) && screencapture -x -o -l "$id" "$OUT/$1.png" 2>/dev/null; then
    echo "smoke: $OUT/$1.png"
  else
    echo "smoke: no screenshot for $1 (Screen Recording permission?)"
  fi
}

# Wait for the app's agent endpoint: then the vault is open.
i=0; until [ -f "$DATA/app-endpoint.json" ] || [ $i -ge 60 ]; do sleep 0.5; i=$((i+1)); done
[ -f "$DATA/app-endpoint.json" ] || { echo "smoke: app never opened the vault"; exit 1; }
shot first-launch 2

rpc() {
  printf '%s\n%s\n' \
    '{"jsonrpc":"2.0","id":1,"method":"initialize","params":{"protocolVersion":"2025-06-18","capabilities":{},"clientInfo":{"name":"Smoke Agent","version":"1"}}}' \
    "{\"jsonrpc\":\"2.0\",\"id\":2,\"method\":\"tools/call\",\"params\":{\"name\":\"$1\",\"arguments\":$2}}" \
    | "$MCP" --data-dir "$DATA"
}

rpc create_note '{"title":"Hello from an agent","body":"Written by the smoke test.\n"}' > "$OUT/create.json"
grep -q "Created note" "$OUT/create.json" || { echo "smoke: create_note failed"; cat "$OUT/create.json"; exit 1; }
shot after-agent 2

# The app opens the note it shows first; an agent then rewrites it with styled Markdown.
NOTE=$(sed -n 's/.*Created note \([A-Za-z0-9-]*\).*/\1/p' "$OUT/create.json" | head -1)
BODY='Written by the smoke test.\n\n# Styled heading\nSome **bold**, _italic_ and `code`, and a [[Hello from an agent]] link.\n\n- [ ] A task\n- [x] A finished task\n\n```sh\necho fenced\n```\n'
rpc update_note "{\"id\":\"$NOTE\",\"body\":\"$BODY\"}" > "$OUT/update.json"
grep -q 'Updated note' "$OUT/update.json" || { echo "smoke: update_note failed"; cat "$OUT/update.json"; exit 1; }
shot editor 2

osascript -e 'tell application id "app.waymark.mac" to quit' >/dev/null 2>&1 || kill $PID
i=0; while kill -0 $PID 2>/dev/null && [ $i -lt 40 ]; do sleep 0.25; i=$((i+1)); done
kill -0 $PID 2>/dev/null && { echo "smoke: app didn't quit"; exit 1; }

rpc search_notes '{"query":"agent"}' > "$OUT/search.json"
grep -q "Hello from an agent" "$OUT/search.json" || { echo "smoke: the agent's note wasn't saved"; cat "$OUT/search.json"; exit 1; }
echo "smoke: ok"
