#!/usr/bin/env bash
set -euo pipefail

SCRIPT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
# shellcheck source=lib/common.sh
source "$SCRIPT_DIR/lib/common.sh"

if ! command -v Hyprland >/dev/null || ! command -v hyprctl >/dev/null || ! command -v jq >/dev/null; then
    echo "SKIP: Hyprland, hyprctl, or jq not installed"
    exit 0
fi

CLIENT="$(e2e_pick_client)"
if [[ -z "$CLIENT" ]]; then
    echo "SKIP: no Wayland client (foot/weston-simple-egl/weston-terminal) installed"
    exit 0
fi

e2e_init

HYPR_CFG="$E2E_TMPDIR/hyprland.conf"
cat >"$HYPR_CFG" <<'EOF'
misc {
    disable_hyprland_logo = true
}
animations {
    enabled = false
}
general {
    layout = dwindle
}
EOF

export AQ_BACKEND=headless
export WLR_BACKENDS=headless
export WLR_LIBINPUT_NO_DEVICES=1
Hyprland -c "$HYPR_CFG" >"$E2E_TMPDIR/hyprland.log" 2>&1 &
e2e_track_pid "$!"

for _ in $(seq 1 50); do
    if hyprctl instances -j 2>/dev/null | jq -e 'length > 0' >/dev/null 2>&1; then
        break
    fi
    sleep 0.1
done

HYPRLAND_INSTANCE_SIGNATURE="$(hyprctl instances -j | jq -r '.[0].instance // empty')"
if [[ -z "$HYPRLAND_INSTANCE_SIGNATURE" ]]; then
    echo "FAIL: HYPRLAND_INSTANCE_SIGNATURE did not appear"
    cat "$E2E_TMPDIR/hyprland.log"
    exit 1
fi
export HYPRLAND_INSTANCE_SIGNATURE

e2e_wait_wayland_display

"$CLIENT" >/dev/null 2>&1 &
e2e_track_pid "$!"

ORIG_ADDR=""
for _ in $(seq 1 50); do
    ORIG_ADDR="$(hyprctl activewindow -j 2>/dev/null | jq -r '.address // empty' || true)"
    if [[ -n "$ORIG_ADDR" && "$ORIG_ADDR" != "0x0" ]]; then
        break
    fi
    sleep 0.1
done

if [[ -z "$ORIG_ADDR" || "$ORIG_ADDR" == "0x0" ]]; then
    echo "FAIL: no active window in Hyprland"
    exit 1
fi

# Float the single window so resizeactive actually changes width without a neighbor.
hyprctl dispatch togglefloating active >/dev/null
ORIG_W="$(hyprctl activewindow -j | jq -r '.size[0]')"
echo "Initial Hyprland active floating window addr=$ORIG_ADDR width=$ORIG_W"

for _ in $(seq 1 3); do
    hyprctl dispatch -- resizeactive 40 0 >/dev/null
    CUR_ADDR="$(hyprctl activewindow -j | jq -r '.address')"
    assert_eq "$ORIG_ADDR" "$CUR_ADDR" "focus stolen during Hyprland resize repeat"
done

NEW_W="$(hyprctl activewindow -j | jq -r '.size[0]')"
assert_gt "$NEW_W" "$ORIG_W" "Hyprland window width did not increase"

echo "PASS: Hyprland headless resize + repeat focus preservation verified"
