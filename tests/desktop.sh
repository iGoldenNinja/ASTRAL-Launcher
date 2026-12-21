#!/usr/bin/env bash
# Run only under an isolated Xvfb in a disposable Linux test account.
set -euo pipefail
: "${DISPLAY:?Xvfb required}"
test "$DISPLAY" != ":0"
test ! -e /mnt/c/Windows
program=${1:?portable or installed ASTRAL.sh}
report=${2:?absolute path for results}
mkdir -p "$report"
export XDG_CONFIG_HOME="$report/config" XDG_DATA_HOME="$report/data" XDG_CACHE_HOME="$report/cache" XDG_STATE_HOME="$report/state"
export LC_ALL=C.UTF-8
for num in 1 2;do
  "$program" > "$report/window-$num.log" 2>&1 &
  job=$!
  wid=$(timeout 25s xdotool search --sync --onlyvisible --pid "$job" --name 'ASTRAL .*Linux' |head -1)
  test -n "$wid"
  xdotool windowfocus --sync "$wid"
  tries=0
  while ! grep -q '"hint_seen": true' "$XDG_CONFIG_HOME/astral-linux/settings.json" 2>/dev/null; do
    tries=$((tries+1)); if test "$tries" -gt 120; then cat "$report/window-$num.log"; exit 2; fi
    sleep .1
  done
  sleep .3
  xdotool key Escape
  for tab in 2 3 4 5 1;do xdotool key --clearmodifiers ctrl+"$tab";sleep .15;done
  width=$(xdotool getwindowgeometry --shell "$wid"|sed -n -e 's/^WIDTH=//p')
  xdotool mousemove --window "$wid" "$((width-207))" 38 click 1
  sleep .25
  xdotool mousemove --window "$wid" "$((width-45))" 38 click 1
  wait "$job"
  if grep -E 'Traceback|Gtk-(WARNING|CRITICAL)|GLib-(ERROR|CRITICAL)' "$report/window-$num.log";then exit 3;fi
  echo "Session $num · normal exit, width $width"
  python3 - "$num" "$XDG_CONFIG_HOME/astral-linux/settings.json" <<'PY'
from pathlib import Path
import json,sys
data=json.loads(Path(sys.argv[2]).read_bytes())
assert data["hint_seen"] and not data["trainer"] and not data["auto_checks"]
assert data["theme"]==("day" if sys.argv[1]=="1" else "night"), data["theme"]
print("Theme",data["theme"],"with no training or automatic version check enabled.")
PY
done
