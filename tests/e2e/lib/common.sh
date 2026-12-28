#!/usr/bin/env bash
# Shared helpers for headless WM E2E scripts.

E2E_PIDS=()
E2E_TMPDIR=""

e2e_init() {
    E2E_TMPDIR="$(mktemp -d)"
    export XDG_RUNTIME_DIR="$E2E_TMPDIR/runtime"
    mkdir -p "$XDG_RUNTIME_DIR"
    chmod 700 "$XDG_RUNTIME_DIR"
    trap e2e_cleanup EXIT INT TERM
}

e2e_track_pid() {
    E2E_PIDS+=("$1")
}

e2e_cleanup() {
    local pid
    for pid in "${E2E_PIDS[@]:-}"; do
        kill "$pid" 2>/dev/null || true
    done
    if [[ -n "$E2E_TMPDIR" && -d "$E2E_TMPDIR" ]]; then
        rm -rf "$E2E_TMPDIR"
    fi
}

e2e_pick_client() {
    if command -v foot >/dev/null; then
        echo "foot"
    elif command -v weston-simple-egl >/dev/null; then
        echo "weston-simple-egl"
    elif command -v weston-terminal >/dev/null; then
        echo "weston-terminal"
    else
        echo ""
    fi
}

assert_eq() {
    local expected="$1"
    local actual="$2"
    local msg="${3:-assertion failed}"
    if [[ "$expected" != "$actual" ]]; then
        echo "FAIL: $msg (expected='$expected', actual='$actual')"
        exit 1
    fi
}

assert_gt() {
    local actual="$1"
    local threshold="$2"
    local msg="${3:-expected value to be greater}"
    if [[ "$actual" -le "$threshold" ]]; then
        echo "FAIL: $msg (expected > '$threshold', actual='$actual')"
        exit 1
    fi
}

assert_lt() {
    local actual="$1"
    local threshold="$2"
    local msg="${3:-expected value to be less}"
    if [[ "$actual" -ge "$threshold" ]]; then
        echo "FAIL: $msg (expected < '$threshold', actual='$actual')"
        exit 1
    fi
}
