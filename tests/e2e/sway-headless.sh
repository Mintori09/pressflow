#!/usr/bin/env bash
set -euo pipefail

# E2E headless Sway test for focus preservation during resize + repeat.
# Requires: sway, jq, swaymsg, and a Wayland client (foot or weston-simple-egl).

if ! command -v sway >/dev/null || ! command -v jq >/dev/null || ! command -v swaymsg >/dev/null; then
    echo "SKIP: sway, swaymsg, or jq not installed"
    exit 0
fi

CLIENT=""
if command -v foot >/dev/null; then
    CLIENT="foot"
elif command -v weston-simple-egl >/dev/null; then
    CLIENT="weston-simple-egl"
else
    echo "SKIP: neither foot nor weston-simple-egl installed"
    exit 0
fi

TMPDIR="$(mktemp -d)"
cleanup() {
    if [[ -n "${CLIENT_PID:-}" ]]; then kill "$CLIENT_PID" 2>/dev/null || true; fi
    if [[ -n "${SWAY_PID:-}" ]]; then kill "$SWAY_PID" 2>/dev/null || true; fi
    rm -rf "$TMPDIR"
}
trap cleanup EXIT

export XDG_RUNTIME_DIR="$TMPDIR/runtime"
mkdir -p "$XDG_RUNTIME_DIR"
chmod 700 "$XDG_RUNTIME_DIR"

export WLR_BACKENDS=headless
export WLR_LIBINPUT_NO_DEVICES=1
sway -c /dev/null >"$TMPDIR/sway.log" 2>&1 &
SWAY_PID=$!

for _ in $(seq 1 50); do
    SWAYSOCK="$(ls "$XDG_RUNTIME_DIR"/sway-ipc.*.sock 2>/dev/null | head -n1 || true)"
    if [[ -n "$SWAYSOCK" ]]; then
        export SWAYSOCK
        break
    fi
    sleep 0.1
done

if [[ -z "${SWAYSOCK:-}" ]]; then
    echo "FAIL: sway IPC socket did not appear"
    cat "$TMPDIR/sway.log"
    exit 1
fi

# Launch dummy app window
$CLIENT >/dev/null 2>&1 &
CLIENT_PID=$!

for _ in $(seq 1 50); do
    FOCUSED_ID="$(swaymsg -t get_tree | jq -r '.. | select(.focused? == true) | .id' | head -n1 || true)"
    if [[ -n "$FOCUSED_ID" ]]; then
        break
    fi
    sleep 0.1
done

if [[ -z "${FOCUSED_ID:-}" ]]; then
    echo "FAIL: no focused window found"
    exit 1
fi

ORIG_W="$(swaymsg -t get_tree | jq -r ".. | select(.id? == $FOCUSED_ID) | .rect.width")"
echo "Initial focused window id=$FOCUSED_ID width=$ORIG_W"

# Simulate resize + repeat (10 iterations)
for _ in $(seq 1 10); do
    swaymsg resize grow width 40px >/dev/null
    CUR_FOCUSED="$(swaymsg -t get_tree | jq -r '.. | select(.focused? == true) | .id' | head -n1)"
    if [[ "$CUR_FOCUSED" != "$FOCUSED_ID" ]]; then
        echo "FAIL: focus stolen during resize repeat (expected $FOCUSED_ID, got $CUR_FOCUSED)"
        exit 1
    fi
done

NEW_W="$(swaymsg -t get_tree | jq -r ".. | select(.id? == $FOCUSED_ID) | .rect.width")"
echo "After 10x resize grow: id=$FOCUSED_ID width=$NEW_W"
if [[ "$NEW_W" -le "$ORIG_W" ]]; then
    echo "FAIL: window width did not increase ($ORIG_W -> $NEW_W)"
    exit 1
fi

# Test toggle floating + silent move + switch desktop
swaymsg floating toggle >/dev/null
swaymsg move container to workspace number 2 >/dev/null
swaymsg workspace number 2 >/dev/null

echo "PASS: headless sway resize + repeat focus preservation verified"
