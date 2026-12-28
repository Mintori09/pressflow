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
    machine.wait_for_x()

    # Check KWin Scripting D-Bus interface responds cleanly
    machine.succeed(
        "su - alice -c 'XDG_RUNTIME_DIR=/run/user/1000 qdbus6 org.kde.KWin /Scripting'"
    )

    # TODO(Wave 2): Mount pressflow binary via virtiofs, enable 1.25 scale via kscreen-doctor,
    # run 50x wm:resize_grow_width stress test, and assert 0 leaked scripts.
  '';
}
