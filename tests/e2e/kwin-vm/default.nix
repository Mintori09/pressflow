# NixOS VM E2E test scaffold for KDE Plasma 6 Wayland.
# Usage (on a host with Nix + KVM):
#   nix-build tests/e2e/kwin-vm/default.nix
{ pkgs ? import <nixpkgs> {} }:

pkgs.testers.runNixOSTest {
  name = "pressflow-kwin-plasma6-e2e";

  nodes.machine = { ... }: {
    virtualisation = {
      memorySize = 4096;
      cores = 2;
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
      kitty
      jq
    ];
  };

  testScript = ''
    machine.wait_for_unit("multi-user.target")
    machine.wait_for_unit("graphical.target")

    # Plasma 6 runs on Wayland (not X11); wait for KWin Scripting D-Bus interface
    machine.wait_until_succeeds(
        "su - alice -c 'XDG_RUNTIME_DIR=/run/user/1000 qdbus6 org.kde.KWin /Scripting'"
    )

    # TODO(Wave 2): Mount prebuilt wm_kwin_live test binary via virtualisation.sharedDirectories,
    # enable 1.25 scale via kscreen-doctor, and run wm_kwin_live --ignored --nocapture.
  '';
}
