#!/usr/bin/env bash
# Starts a packaged AppImage without a screen or graphics card, under X11 and
# under Wayland, checks that its window stays, and photographs both.
#   smoke_linux.sh <AppImage> <folder for the pictures>
# Needs xvfb openbox xdotool wmctrl imagemagick weston mesa-vulkan-drivers.
set -euo pipefail
image="$(realpath "$1")"
shots="$2"
mkdir -p "$shots"
work="$(mktemp -d)"
trap 'kill $(jobs -p) 2>/dev/null || true' EXIT
export VESPER_DATA_DIR="$work/data" XDG_RUNTIME_DIR="$work/run"
mkdir -m 700 "$XDG_RUNTIME_DIR"
unset WAYLAND_DISPLAY

"$image" --version

export DISPLAY=:99
Xvfb :99 -screen 0 1280x860x24 >/dev/null 2>&1 &
sleep 2
openbox &
sleep 1

photograph() { # <name> <pid>
  sleep 15
  kill -0 "$2" || { echo "$1: Vesper did not stay open"; exit 1; }
  import -window root "$shots/$1.png"
  local colours
  colours="$(identify -format %k "$shots/$1.png")"
  echo "$1: $colours colours"
  [ "$colours" -gt 500 ] || { echo "$1: the window looks blank"; exit 1; }
}

"$image" &
app=$!
# A busy machine may need a while to show the window.
window=""
for _ in $(seq 30); do
  window="$(xdotool search --onlyvisible --name '^Vesper$' 2>/dev/null | head -1 || true)"
  [ -z "$window" ] || break
  sleep 1
done
[ -n "$window" ] || { echo "x11: no window appeared"; exit 1; }
sleep 2
xdotool getwindowgeometry "$window"
xprop -id "$window" WM_CLASS _NET_WM_NAME _NET_WM_PID
photograph x11 "$app"
wmctrl -i -c "$window" # asks, as the close button does
sleep 3
if kill -0 "$app" 2>/dev/null; then echo "still running after its window closed"; exit 1; fi

# Weston draws no title bars, just like GNOME, so Vesper has to.
weston --backend=x11-backend.so --width=1240 --height=820 --socket=vesper-test >"$shots/weston.log" 2>&1 &
sleep 4
env -u DISPLAY WAYLAND_DISPLAY=vesper-test "$image" &
app=$!
photograph wayland "$app"
kill "$app" || true
