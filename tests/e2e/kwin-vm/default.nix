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
        full = f"su - alice -c 'XDG_RUNTIME_DIR=/run/user/1000 WAYLAND_DISPLAY=wayland-0 {cmd}'"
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

        rc, _ = machine.execute("test -x /mnt/pressflow-bin/pressflow")
        if rc == 0:
            for _ in range(50):
                run_alice("/mnt/pressflow-bin/pressflow run wm:resize_grow_width")

            # Wait briefly for KWin to finish unloading temporary scripts.
            time.sleep(3)

            rc, leaked = run_alice(
                "find /run/user/1000/pressflow -name '*.js' 2>/dev/null || true",
                check=False,
            )
            assert leaked.strip() == "", f"Leaked temp KWin scripts: {leaked}"

            rc, loaded = run_alice(
                "qdbus6 org.kde.KWin /Scripting | grep 'pressflow-wm-' || true",
                check=False,
            )
            assert loaded.strip() == "", f"Leftover KWin scripts: {loaded}"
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
