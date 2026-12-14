# KuiOS vgmfw21m Hardware Configuration

{ config, pkgs, lib, ... }:

{
  imports = [ <nixpkgs/nixos/modules/installer/scan/not-detected.nix> ];

  # Boot loader (UKI - Unified Kernel Image)
  boot.loader.systemd-boot.enable = false;
  boot.loader.efi.canTouchEfiVariables = true;
  boot.loader.generic-extractor-compatible = true;

  # UKI configuration - uses kernel 7.3.8 from flake (passed via specialArgs)
  boot.kernelPackages = kernelPackages;

  # Kernel command line (embedded in UKI)
  boot.kernelParams = [
    "kui.root=/dev/nvme0n1p2"
    "kui.boot_id=${config.system.build.bootId}"
    "init=/usr/lib/kui/kui-init"
    "quiet"
    "loglevel=3"
    "rd.udev.log_level=3"
    "nvme_core.default_ps_max_latency_us=0"
    "intel_idle.max_cstate=4"
    "processor.max_cstate=4"
  ];

  # Initramfs with kui-init
  boot.initrd.kernelModules = [ "nvme" "nvme_core" "xhci_pci" "usb_storage" ];
  boot.initrd.availableKernelModules = [ "i915" "xe" "intel_npu" "nvme" ];
  boot.initrd.systemd.enable = true;

  # Filesystems
  fileSystems."/" = {
    device = "/dev/nvme0n1p2";
    fsType = "f2fs";
    options = [ "compress:zstd" "noatime" "discard" ];
  };

  fileSystems."/boot/efi" = {
    device = "/dev/nvme0n1p1";
    fsType = "vfat";
    options = [ "umask=0077" "noatime" ];
  };

  # Swap on ZRAM
  swapDevices = [
    { device = "/dev/zram0"; }
  ];

  # ZRAM configuration
  systemd.zramDevices = {
    zram0 = {
      memoryPercent = 50;
      compressionAlgorithm = "zstd";
      size = null;
    };
  };

  # Network
  networking.hostName = "kuios";
  networking.networkmanager.enable = true;
  networking.networkmanager.wifi.backend = "iwd";
  services.iwd.enable = true;

  # Bluetooth
  hardware.bluetooth.enable = true;

  # Audio (SOF)
  hardware.pulseaudio.enable = true;
  hardware.pulseaudio.support32Bit = true;

  # Graphics
  services.xserver = {
    enable = true;
    layout = "us";
    xkbVariant = "";
    displayManager.greetd = {
      enable = true;
      defaultSession = { command = "kui-shell"; };
    };
    desktopManager.gnome = { enable = false; };
    windowManager.hyprland = {
      enable = true;
      settings = {
        monitor = ",preferred,auto,1";
        input = {
          kb_layout = "us";
          follow_mouse = 1;
        };
      };
    };
  };

  # Power management
  services.tlp.enable = true;
  services.tlp.settings = {
    CPU_SCALING_GOVERNOR_ON_AC = "performance";
    CPU_SCALING_GOVERNOR_ON_BAT = "powersave";
    CPU_ENERGY_PERF_POLICY_ON_AC = "performance";
    CPU_ENERGY_PERF_POLICY_ON_BAT = "power";
    PLATFORM_PROFILE_ON_AC = "performance";
    PLATFORM_PROFILE_ON_BAT = "low-power";
  };

  # Thermal
  services.thermald.enable = true;

  # Intel GPU
  hardware.opengl = {
    enable = true;
    driSupport = true;
    driSupport32Bit = true;
  };

  hardware.vulkan = {
    enable = true;
    vulkanLayers = [];
  };

  # Intel NPU
  hardware.intel.npu.enable = true;

  # Users
  users.users.kui = {
    isNormalUser = true;
    description = "KuiOS User";
    extraGroups = [ "wheel" "networkmanager" "video" "audio" "render" "kui" ];
    packages = with pkgs; [
      firefox
      vscode
      git
      cargo
      rust-analyzer
    ];
  };

  # KuiOS specific
  users.groups.kui = {};

  # System packages
  environment.systemPackages = with pkgs; [
    # Core
    kernelPackages.kernel
    systemd
    dbus
    polkit
    seatd

    # KuiOS
    kui-pkg
    kui-shell
    kui-init
    kui-build

    # AI
    llama-cpp
    onnxruntime
    python312Packages.torch
    python312Packages.transformers

    # Utils
    htop
    btop
    nvtop
    intel-gpu-tools
    nvme-cli
    fwupd
    efibootmgr
  ];

  # Firmware
  hardware.enableAllFirmware = true;
  hardware.enableRedistributableFirmware = true;

  # Time
  time.timeZone = "UTC";
  services.timesyncd.enable = true;

  # Locale
  i18n.defaultLocale = "en_US.UTF-8";
  i18n.supportedLocales = [ "en_US.UTF-8" ];

  # Documentation
  documentation.enable = false;

  # Nix
  nix.settings.experimental-features = [ "nix-command" "flakes" ];

  # Auto-updates
  system.autoUpgrade.enable = false;  # Use kui-pkg for updates
}