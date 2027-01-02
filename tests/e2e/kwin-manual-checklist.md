# KWin Plasma 6 Wayland — Manual Test Checklist (5 min)

## 1. Config test

```toml
[keys]
h = ["wm:focus_left", "Focus Left"]
f = ["wm:toggle_floating", "Un-tile"]
l = ["wm:resize_grow_width", "Grow W", { repeatable = true }]
2 = ["wm:switch_to_desktop:2", "Desktop 2"]
b = ["wm:switch_last_desktop", "Last Desktop"]
s = ["wm:move_to_desktop_silent:2", "Move Silent 2"]
g = ["wm:switch_to_desktop:{input:Desktop}", "Go Desktop"]
```

## 2. 5 scenarios

- [ ] **Focus stealing (Repeat mode):** Open an app window (Kitty/Zen), open HUD, press `l` repeatedly 10 times. App window grows smoothly; HUD does not steal `workspace.activeWindow`.
- [ ] **KWin JS & Fractional scaling:** Test on `maximized` / `tiled` window and 125%/150% scale: press `f` (un-tile/unmaximize) and `l` (±80px) — no unexpected jumps.
- [ ] **Ping-pong & Silent:** Press `2` → `b` → `b` (toggles 1 ↔ 2), return to desktop 1, then press `s` (window moves to desktop 2 while screen stays on desktop 1).
- [ ] **Input placeholder:** Press `g` → type `2` (switches to desktop 2); type `abc` or `0` (clear error, daemon stays alive).
- [ ] **Cleanup after repeat spam:**
  Before starting the daemon, record loaded script names:
  ```bash
  dbus-monitor "interface='org.kde.kwin.Scripting',member='loadScript'"
  ```
  After stopping the daemon, check the runtime dir and verify every recorded `pressflow-wm-*` plugin is unloaded:
  ```bash
  ls -la "$XDG_RUNTIME_DIR/pressflow/"
  qdbus6 org.kde.KWin /Scripting org.kde.kwin.Scripting.isScriptLoaded <name>
  ```
  No leftover `kwin-*.js` action scripts remain (`pressflow.sock` and `pressflow.lock` are expected while the daemon is running; only the persistent `pressflow-wm-*` watcher is allowed while running, and `isScriptLoaded` must return `false` for every recorded `pressflow-wm-*` plugin after daemon shutdown).
