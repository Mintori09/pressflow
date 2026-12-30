#!/usr/bin/env bash
set -euo pipefail

SCRIPT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
# shellcheck source=lib/common.sh
source "$SCRIPT_DIR/lib/common.sh"

if ! command -v kwin_wayland >/dev/null || ! command -v dbus-run-session >/dev/null || ! command -v qdbus6 >/dev/null; then
    echo "SKIP: kwin_wayland, dbus-run-session, or qdbus6 not installed"
    exit 0
fi

CLIENT="$(e2e_pick_client)"
if [[ -z "$CLIENT" ]]; then
    echo "SKIP: no Wayland client (foot/weston-simple-egl/weston-terminal) installed"
    exit 0
fi

e2e_init
export XDG_CONFIG_HOME="$E2E_TMPDIR/config"
mkdir -p "$XDG_CONFIG_HOME"

DRIVER="$E2E_TMPDIR/driver.sh"
cat >"$DRIVER" <<EOF
#!/usr/bin/env bash
set -euo pipefail

"$CLIENT" >/dev/null 2>&1 &
CLIENT_PID=\$!
trap 'kill "\$CLIENT_PID" 2>/dev/null || true' EXIT

sleep 1.5

# Verify /Scripting D-Bus interface responds cleanly
qdbus6 org.kde.KWin /Scripting >/dev/null

# Run live KWinAdapter E2E test if binary or cargo is available
if [[ -n "\${KWIN_LIVE_TEST_BIN:-}" && -x "\${KWIN_LIVE_TEST_BIN}" ]]; then
    "\${KWIN_LIVE_TEST_BIN}" --ignored --nocapture
elif command -v cargo >/dev/null; then
    cargo test -p executor --test wm_kwin_live -- --ignored --nocapture
else
    echo "SKIP: neither executable KWIN_LIVE_TEST_BIN nor cargo is available"
    exit 0
fi

if [[ -d "\$XDG_RUNTIME_DIR/pressflow" ]]; then
    LEFTOVER=\$(ls -A "\$XDG_RUNTIME_DIR/pressflow" | wc -l)
    if [[ "\$LEFTOVER" -ne 0 ]]; then
        echo "FAIL: leftover KWin scripts in \$XDG_RUNTIME_DIR/pressflow"
        exit 1
    fi
fi

echo "PASS: kwin_wayland --virtual session and KWinAdapter live E2E verified"
EOF
chmod +x "$DRIVER"

dbus-run-session -- kwin_wayland --virtual --width 1920 --height 1080 --no-lockscreen --exit-with-session "$DRIVER"
