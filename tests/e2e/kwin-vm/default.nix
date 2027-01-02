# NixOS VM E2E test for KDE Plasma 6 Wayland.
# Usage (on a host with Nix + KVM):
#   nix-build tests/e2e/kwin-vm/default.nix --argstr binDir /path/to/pressflow-bin
{ pkgs ? import <nixpkgs> {}, binDir ? null }:

pkgs.testers.runNixOSTest {
  name = "pressflow-kwin-plasma6-e2e";

  nodes.machine = { ... }: {
    virtualisation = {
      memorySize = 4096;
      cores = 2;
      sharedDirectories = pkgs.lib.optionalAttrs (binDir != null) {
        pressflow-bin = {
          source = binDir;
          target = "/mnt/pressflow-bin";
        };
      };
    };

    services.displayManager.sddm.enable = true;
    services.displayManager.autoLogin = {
      enable = true;
      user = "alice";
    };
    services.desktopManager.plasma6.enable = true;

    users.users.alice = {
      isNormalUser = true;
      extraGroups = [ "wheel" "input" ];
      password = "alice";
    };

    programs.nix-ld = {
      enable = true;
      libraries = with pkgs; [
        libxkbcommon
        wayland
        fontconfig
        freetype
      ];
    };

    environment.systemPackages = with pkgs; [
      kdePackages.qttools
      kdePackages.libkscreen
      kitty
      jq
    ];
  };

  testScript = ''
    import time

    def run_alice(cmd, check=True):
        full = f"su - alice -c 'XDG_RUNTIME_DIR=/run/user/1000 WAYLAND_DISPLAY=wayland-0 XDG_CURRENT_DESKTOP=KDE {cmd}'"
        if check:
            return machine.succeed(full)
        return machine.execute(full)

    try:
        machine.wait_for_unit("multi-user.target")
        machine.wait_for_unit("graphical.target")

        machine.wait_until_succeeds(
            "su - alice -c 'XDG_RUNTIME_DIR=/run/user/1000 qdbus6 org.kde.KWin /Scripting'"
        )

        run_alice(
            "kwriteconfig6 --file kwinrc --group Compositing --key AnimationSpeed 0",
            check=False,
        )
        run_alice("qdbus6 org.kde.KWin /KWin reconfigure", check=False)
        run_alice("kscreen-doctor output.1.scale.1.25", check=False)

        run_alice("nohup kitty --title pressflow-e2e >/dev/null 2>&1 &")
        machine.wait_until_succeeds(
            "su - alice -c 'XDG_RUNTIME_DIR=/run/user/1000 qdbus6 org.kde.KWin /Scripting' | grep -q ."
        )
        time.sleep(2)

        has_bin_dir = ${if binDir != null then "True" else "False"}
        rc, _ = machine.execute("test -x /mnt/pressflow-bin/pressflow")
        if has_bin_dir:
            assert rc == 0, "binDir was supplied, but /mnt/pressflow-bin/pressflow is missing or not executable"
        if rc == 0:
            run_alice("mkdir -p ~/.config/pressflow")
            run_alice(
                "cat > ~/.config/pressflow/config.toml << 'EOF'\n"
                "[keys]\n"
                "l = [\"wm:resize_grow_width\", \"Grow W\", { repeatable = true }]\n"
                "EOF"
            )
            monitor_pid = run_alice(
                "nohup dbus-monitor --session "
                "\"interface='org.kde.kwin.Scripting',member='loadScript'\" "
                ">/tmp/kwin-scripts.log 2>&1 & echo $!"
            ).strip()
            time.sleep(1)

            daemon_pid = run_alice(
                "nohup /mnt/pressflow-bin/pressflow daemon "
                ">/tmp/pressflow-daemon.log 2>&1 & echo $!"
            ).strip()
            assert daemon_pid.isdigit(), f"Unexpected daemon PID: {daemon_pid}"
            machine.wait_until_succeeds(
                "su - alice -c 'XDG_RUNTIME_DIR=/run/user/1000 /mnt/pressflow-bin/pressflow status'"
            )

            for _ in range(50):
                run_alice("/mnt/pressflow-bin/pressflow run l")

            run_alice("/mnt/pressflow-bin/pressflow quit", check=False)
            machine.wait_until_succeeds(
                f"! kill -0 {daemon_pid} 2>/dev/null"
            )
            run_alice(f"kill {monitor_pid} 2>/dev/null || true", check=False)
            # Wait briefly for KWin to finish unloading temporary and watcher scripts.
            time.sleep(3)

            rc, leaked = run_alice(
                "find /run/user/1000/pressflow -name '*.js' 2>/dev/null || true",
                check=False,
            )
            assert leaked.strip() == "", f"Leaked temp KWin scripts: {leaked}"

            rc, plugin_out = run_alice(
                f"grep -oE 'pressflow-wm-{daemon_pid}-[0-9]+' /tmp/kwin-scripts.log | sort -u || true",
                check=False,
            )
            plugin_names = [name.strip() for name in plugin_out.splitlines() if name.strip()]
            assert plugin_names, f"No pressflow-wm-{daemon_pid}-* plugin names recorded in /tmp/kwin-scripts.log"
            for name in plugin_names:
                rc, loaded = run_alice(
                    f"qdbus6 org.kde.KWin /Scripting org.kde.kwin.Scripting.isScriptLoaded {name}",
                    check=False,
                )
                assert rc == 0 and loaded.strip() == "false", (
                    f"KWin script cleanup check failed for {name}: rc={rc}, output={loaded!r}"
                )
        else:
            print("No /mnt/pressflow-bin/pressflow mounted; ran Plasma 6 boot smoke check only.")
    except Exception:
        rc, logs = machine.execute("su - alice -c 'journalctl --user -n 200 --no-pager' || true")
        print("=== USER JOURNAL ===")
        print(logs)
        machine.screenshot("kwin_plasma6_e2e_failure")
        raise
  '';
}
