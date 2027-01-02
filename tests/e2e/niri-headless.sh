#!/usr/bin/env bash
set -euo pipefail

SCRIPT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
# shellcheck source=lib/common.sh
source "$SCRIPT_DIR/lib/common.sh"

if ! command -v niri >/dev/null || ! command -v jq >/dev/null; then
    echo "SKIP: niri or jq not installed"
    exit 0
fi

CLIENT="$(e2e_pick_client)"
if [[ -z "$CLIENT" ]]; then
    echo "SKIP: no Wayland client (foot/weston-simple-egl/weston-terminal) installed"
    exit 0
fi

if [[ -n "${WAYLAND_DISPLAY:-}" && "$WAYLAND_DISPLAY" != /* ]]; then
    WAYLAND_DISPLAY="${XDG_RUNTIME_DIR:?}/$WAYLAND_DISPLAY"
fi
e2e_init

if [[ -z "${WAYLAND_DISPLAY:-}" ]]; then
    if command -v weston >/dev/null; then
        weston --backend=headless --socket=niri-parent >"$E2E_TMPDIR/weston.log" 2>&1 &
        e2e_track_pid "$!"
        for _ in $(seq 1 50); do
            if [[ -S "$XDG_RUNTIME_DIR/niri-parent" ]]; then
                export WAYLAND_DISPLAY=niri-parent
                break
            fi
            sleep 0.1
        done
        if [[ "${WAYLAND_DISPLAY:-}" != "niri-parent" ]]; then
            echo "FAIL: weston niri-parent socket did not appear"
            cat "$E2E_TMPDIR/weston.log"
            exit 1
        fi
    elif command -v sway >/dev/null; then
        WLR_BACKENDS=headless WLR_LIBINPUT_NO_DEVICES=1 sway -c /dev/null >"$E2E_TMPDIR/parent-sway.log" 2>&1 &
        e2e_track_pid "$!"
        e2e_wait_wayland_display
    else
        echo "SKIP: no WAYLAND_DISPLAY and no nested parent compositor (weston/sway) installed"
        exit 0
    fi
fi

PARENT_DISPLAY="${WAYLAND_DISPLAY:-}"

NIRI_CFG="$E2E_TMPDIR/config.kdl"
cat >"$NIRI_CFG" <<'EOF'
animations {
    off
}
EOF

niri --config "$NIRI_CFG" >"$E2E_TMPDIR/niri.log" 2>&1 &
e2e_track_pid "$!"

for _ in $(seq 1 50); do
    NIRI_SOCKET="$(ls "$XDG_RUNTIME_DIR"/niri.*.sock 2>/dev/null | head -n1 || true)"
    if [[ -n "$NIRI_SOCKET" ]]; then
        export NIRI_SOCKET
        break
    fi
    sleep 0.1
done

if [[ -z "${NIRI_SOCKET:-}" ]]; then
    echo "FAIL: NIRI_SOCKET did not appear"
    cat "$E2E_TMPDIR/niri.log"
    exit 1
fi

NIRI_DISPLAY=""
for _ in $(seq 1 50); do
    for sock in "$XDG_RUNTIME_DIR"/wayland-*; do
        [[ -S "$sock" ]] || continue
        name="$(basename "$sock")"
        if [[ "$name" != "$PARENT_DISPLAY" ]]; then
            NIRI_DISPLAY="$name"
            break 2
        fi
    done
    sleep 0.1
done

if [[ -z "$NIRI_DISPLAY" ]]; then
    echo "FAIL: niri WAYLAND_DISPLAY socket did not appear"
    cat "$E2E_TMPDIR/niri.log"
    exit 1
fi
export WAYLAND_DISPLAY="$NIRI_DISPLAY"

"$CLIENT" >/dev/null 2>&1 &
e2e_track_pid "$!"

ORIG_ID=""
for _ in $(seq 1 50); do
    ORIG_ID="$(niri msg -j focused-window 2>/dev/null | jq -r '.id // empty' || true)"
    if [[ -n "$ORIG_ID" ]]; then
        break
    fi
    sleep 0.1
done

if [[ -z "$ORIG_ID" ]]; then
    echo "FAIL: no focused window in niri"
    exit 1
fi

ORIG_W="$(niri msg -j focused-window | jq -r '.layout.window_size[0]')"
echo "Initial niri focused window id=$ORIG_ID width=$ORIG_W"

for _ in $(seq 1 3); do
    niri msg action set-column-width +10% >/dev/null
    CUR_ID="$(niri msg -j focused-window | jq -r '.id')"
    assert_eq "$ORIG_ID" "$CUR_ID" "focus stolen during niri resize grow repeat"
done

GROWN_W="$(niri msg -j focused-window | jq -r '.layout.window_size[0]')"
assert_gt "$GROWN_W" "$ORIG_W" "niri window width did not grow"

niri msg action set-column-width -- -10% >/dev/null
SHRUNK_W="$(niri msg -j focused-window | jq -r '.layout.window_size[0]')"
CUR_ID="$(niri msg -j focused-window | jq -r '.id')"
assert_eq "$ORIG_ID" "$CUR_ID" "focus stolen during niri resize shrink"
assert_lt "$SHRUNK_W" "$GROWN_W" "niri window width did not shrink"

echo "PASS: niri headless resize + repeat focus preservation verified"
