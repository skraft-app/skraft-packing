#!/usr/bin/env bash
# Harvests the cut lists of the model open in SketchUp for the cutting-plan bench
# (docs/model/packing.md#bench): each group of sheet goods or dimensional lumber, packed by
# OpenCutList with the model's own settings, written to target/packing-data/ocl as the input
# OpenCutList gives PackingSolver and the bins PackingSolver used.
#
#   scripts/packing-ocl.sh        # with SketchUp open on a model, OpenCutList installed and the
#                                 # Claude Bridge extension started (a developer's tool)
#
# The files hold sizes, counts, stocks and settings only — no model, material or part name; a
# file is named after a hash of the model's path. They stay out of the repository.
set -euo pipefail

root="$(cd "$(dirname "$0")/.." && pwd)"
here="$root/scripts/packing-ocl"
out="$root/target/packing-data/ocl"
bridge=http://127.0.0.1:7857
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
listing="$(eval_rb "$here/groups.rb")"
model="$(echo "$listing" | field model | tr -d '"')"
groups="$(echo "$listing" | field groups | python3 -I -c 'import json,sys; print(" ".join(json.load(sys.stdin) or []))')"
[ -n "$model" ] || { echo "listing failed: $listing" >&2; exit 1; }
n=0
for group in $groups; do
  n=$((n + 1))
  file="$out/$model-$n.json"
  sed "s/__GROUP__/$group/" "$here/start.rb" > "$work/start.rb"
  sed "s|__OUT__|$file|" "$here/poll.rb" > "$work/poll.rb"
  echo "$model-$n: $(eval_rb "$work/start.rb" | field)"
  while :; do
    sleep 2
    state="$(eval_rb "$work/poll.rb" | field)"
    case "$state" in
      *'"running": true'*) ;;
      *) echo "  $state"; break ;;
    esac
  done
done
echo "$out: $(ls "$out" | wc -l | tr -d ' ') cut lists"
