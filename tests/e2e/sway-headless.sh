#!/usr/bin/env bash
set -euo pipefail

SCRIPT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
# shellcheck source=lib/common.sh
source "$SCRIPT_DIR/lib/common.sh"

if ! command -v sway >/dev/null || ! command -v jq >/dev/null || ! command -v swaymsg >/dev/null; then
    echo "SKIP: sway, swaymsg, or jq not installed"
    exit 0
fi

CLIENT="$(e2e_pick_client)"
if [[ -z "$CLIENT" ]]; then
    echo "SKIP: no Wayland client (foot/weston-simple-egl/weston-terminal) installed"
    exit 0
fi

e2e_init

export WLR_BACKENDS=headless
export WLR_LIBINPUT_NO_DEVICES=1
sway -c /dev/null >"$E2E_TMPDIR/sway.log" 2>&1 &
e2e_track_pid "$!"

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
    cat "$E2E_TMPDIR/sway.log"
    exit 1
fi

e2e_wait_wayland_display

"$CLIENT" >/dev/null 2>&1 &
e2e_track_pid "$!"

FOCUSED_ID=""
for _ in $(seq 1 50); do
    FOCUSED_ID="$(swaymsg -t get_tree | jq -r '.. | select(.focused? == true and .type == "con") | .id' | head -n1 || true)"
    if [[ -n "$FOCUSED_ID" ]]; then
        break
    fi
    sleep 0.1
done

if [[ -z "$FOCUSED_ID" ]]; then
    echo "FAIL: no focused window found"
    exit 1
fi

# Float the single window so resize actually changes width without a neighbor.
swaymsg floating toggle >/dev/null
ORIG_W="$(swaymsg -t get_tree | jq -r ".. | select(.id? == $FOCUSED_ID) | .rect.width")"
echo "Initial focused floating window id=$FOCUSED_ID width=$ORIG_W"

for _ in $(seq 1 10); do
    swaymsg resize grow width 40px >/dev/null
    CUR_FOCUSED="$(swaymsg -t get_tree | jq -r '.. | select(.focused? == true) | .id' | head -n1)"
    assert_eq "$FOCUSED_ID" "$CUR_FOCUSED" "focus stolen during sway resize repeat"
done

NEW_W="$(swaymsg -t get_tree | jq -r ".. | select(.id? == $FOCUSED_ID) | .rect.width")"
echo "After 10x resize grow: id=$FOCUSED_ID width=$NEW_W"
assert_gt "$NEW_W" "$ORIG_W" "sway window width did not increase"

swaymsg move container to workspace number 2 >/dev/null
swaymsg workspace number 2 >/dev/null

echo "PASS: headless sway resize + repeat focus preservation verified"
