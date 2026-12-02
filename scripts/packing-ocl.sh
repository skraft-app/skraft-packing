#!/usr/bin/env bash
# Harvests the cut lists of the model open in SketchUp for the cutting-plan bench
# (docs/model/packing.md#bench): each group of sheet goods or dimensional lumber, packed by
# OpenCutList with the model's own settings, written to target/packing-data/ocl as the input
# OpenCutList gives PackingSolver and the bins PackingSolver used.
#
#   scripts/packing-ocl.sh                  # the model open in SketchUp
#   scripts/packing-ocl.sh a.skp b.skp …    # each opened in turn, then closed unsaved
#   scripts/packing-ocl.sh --rectangle …    # its sheet goods only, packed as « Rectangle »
#                                           # (parts laid freely, decision 0003), written to
#                                           # target/packing-data/ocl-rectangle
#
# SketchUp must run with OpenCutList installed and the Claude Bridge extension started (a
# developer's tool).
#
# The files hold sizes, counts, stocks and settings only — no model, material or part name; a
# file is named after a hash of the model's path. They stay out of the repository.
set -euo pipefail

root="$(cd "$(dirname "$0")/.." && pwd)"
here="$root/scripts/packing-ocl"
out="$root/target/packing-data/ocl"
# The problem type forced on every group, else the model's own settings.
problem=''
if [ "${1:-}" = --rectangle ]; then
  shift
  problem=rectangle
  out="$root/target/packing-data/ocl-rectangle"
fi
bridge=http://127.0.0.1:7857
sketchup="$(ps -axo comm= | grep -m1 'SketchUp.app/Contents/MacOS/SketchUp$' | sed 's|/Contents/MacOS/SketchUp$||' || true)"
work="$(mktemp -d)"
trap 'rm -rf "$work"' EXIT

eval_rb() { curl -sS -m 120 -X POST -H 'X-Claude-Bridge: 1' --data-binary @"$1" "$bridge/eval"; }
# The result of a bridge reply (or its key $1), as JSON; its error if it failed.
field() {
  python3 -I -c '
import json, sys
reply = json.load(sys.stdin)
key = sys.argv[1]
if not reply.get("ok"):
    print("error: " + str(reply.get("error")))
else:
    result = reply.get("result")
    print(json.dumps(result if key == "" else result.get(key)))
' "${1:-}"
}

curl -sS -m 5 -H 'X-Claude-Bridge: 1' "$bridge/ping" > /dev/null || { echo "no Claude Bridge at $bridge: start it in SketchUp" >&2; exit 1; }
mkdir -p "$out"

# Harvests the active model's groups.
harvest() {
  sed "s/__SHEETS_ONLY__/$([ -n "$problem" ] && echo true || echo false)/" "$here/groups.rb" > "$work/groups.rb"
  listing="$(eval_rb "$work/groups.rb")"
  model="$(echo "$listing" | field model | tr -d '"')"
  groups="$(echo "$listing" | field groups | python3 -I -c 'import json,sys; print(" ".join(json.load(sys.stdin) or []))')"
  [ -n "$model" ] && [ "$model" != "null" ] || { echo "  listing failed: $listing" >&2; return 1; }
  n=0
  for group in $groups; do
    n=$((n + 1))
    file="$out/$model-$n.json"
    sed "s/__GROUP__/$group/; s/__PROBLEM__/$problem/" "$here/start.rb" > "$work/start.rb"
    sed "s|__OUT__|$file|" "$here/poll.rb" > "$work/poll.rb"
    echo "$model-$n: $(eval_rb "$work/start.rb" | field || echo 'bridge error')"
    while :; do
      sleep 2
      state="$(eval_rb "$work/poll.rb" | field || echo 'bridge error')"
      case "$state" in
        *'"running": true'*) ;;
        *) echo "  $state"; break ;;
      esac
    done
  done
}

if [ $# -eq 0 ]; then
  harvest
fi
for skp in "$@"; do
  echo "== $skp"
  sed "s|__PATH__|$skp|" "$here/close.rb" > "$work/close.rb"
  # Opened as the Finder opens it: Sketchup.open_file within the bridge crashed SketchUp when no
  # model was open.
  open -a "$sketchup" "$skp"
  state='opening'
  for _ in $(seq 1 60); do
    case "$state" in *'"active": true'*) break ;; esac
    sleep 2
    # The paths compared composed: macOS may give their accents decomposed.
    if curl -sS -m 5 -H 'X-Claude-Bridge: 1' "$bridge/ping" 2> /dev/null | python3 -I -c '
import json, sys, unicodedata
nfc = lambda p: unicodedata.normalize("NFC", p or "")
sys.exit(0 if nfc(json.load(sys.stdin).get("model_path")) == nfc(sys.argv[1]) else 1)' "$skp" 2> /dev/null; then
      state='"active": true'
    fi
  done
  case "$state" in
    *'"active": true'*) harvest || echo "  harvest failed" ;;
    *) echo "  not opened: $state" ;;
  esac
  eval_rb "$work/close.rb" > /dev/null || true
  sleep 3
done
echo "$out: $(ls "$out" | wc -l | tr -d ' ') cut lists"
