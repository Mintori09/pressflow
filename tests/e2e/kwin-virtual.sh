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

DRIVER="$E2E_TMPDIR/driver.sh"
cat >"$DRIVER" <<EOF
#!/usr/bin/env bash
set -euo pipefail

"$CLIENT" >/dev/null 2>&1 &
CLIENT_PID=\$!
trap 'kill "\$CLIENT_PID" 2>/dev/null || true' EXIT

sleep 1.5

if [[ -d "\$XDG_RUNTIME_DIR/pressflow" ]]; then
    LEFTOVER=\$(ls -A "\$XDG_RUNTIME_DIR/pressflow" | wc -l)
    if [[ "\$LEFTOVER" -ne 0 ]]; then
        echo "FAIL: leftover KWin scripts in \$XDG_RUNTIME_DIR/pressflow"
        exit 1
    fi
fi

# Verify /Scripting D-Bus interface responds cleanly
qdbus6 org.kde.KWin /Scripting >/dev/null

echo "PASS: kwin_wayland --virtual session and scripting interface verified"
EOF
chmod +x "$DRIVER"

dbus-run-session -- kwin_wayland --virtual --no-lockscreen --exit-with-session "$DRIVER"
