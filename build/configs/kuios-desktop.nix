# KuiOS 1.0.0 Desktop Configuration - GNOME with Apple-inspired theme
# Builds a complete bootable ISO with KuiOS branding

{ config, pkgs, lib, ... }:

let
  # KuiOS version
  kuiosVersion = "1.0.0";

  # Theme packages
  adwGtkTheme = pkgs.adw-gtk3;
  biancoTheme = pkgs.gnome-themes-extra;

  # Custom KuiOS wallpaper and assets
  kuiosAssets = pkgs.stdenv.mkDerivation {
    name = "kuios-assets-${kuiosVersion}";
    src = ./assets;
    installPhase = ''
      mkdir -p $out/share/backgrounds/kuios
      mkdir -p $out/share/icons/hicolor/scalable/apps
      mkdir -p $out/share/pixmaps
      mkdir -p $out/share/kuios

      # Copy wallpaper
      cp background.svg $out/share/backgrounds/kuios/default.svg
      cp background.png $out/share/backgrounds/kuios/default.png 2>/dev/null || true

      # Copy icons
      cp kuios-logo.svg $out/share/icons/hicolor/scalable/apps/kuios.svg
      cp kuios-logo.png $out/share/pixmaps/kuios.png 2>/dev/null || true

      # Create version file
      echo "${kuiosVersion}" > $out/share/kuios/version
    '';
  };

  # KuiOS GNOME Shell theme extension
  kuiosGnomeTheme = pkgs.gnome-extensions.buildGnomeExtension {
    name = "kuios-theme@kuios.org";
    src = ./gnome-theme;
    gnomeShellVersions = [ "51" "50" "49" "48" "47" "46" "45" ];
    meta = with lib; {
      description = "KuiOS Apple-inspired GNOME theme";
      license = licenses.gpl3Plus;
    };
  };

in {

  # ────────────────────────────────────────────────────────────
  # SYSTEM IDENTITY
  # ────────────────────────────────────────────────────────────
  system.version = kuiosVersion;

  # OS Release
  environment.etc.os-release = {
    text = ''
      NAME="KuiOS"
      VERSION="${kuiosVersion}"
      ID=kuios
      VERSION_ID="${kuiosVersion}"
      PRETTY_NAME="KuiOS ${kuiosVersion}"
      HOME_URL="https://kuios.org"
      SUPPORT_URL="https://github.com/kuios/kuios/issues"
      BUG_REPORT_URL="https://github.com/kuios/kuios/issues"
      VARIANT="vgmfw21m"
      VARIANT_ID=vgmfw21m
    '';
  };

  # ────────────────────────────────────────────────────────────
  # BOOT & KERNEL (UKI) - Linux 7.3.8 from flake
  # ────────────────────────────────────────────────────────────
  boot.loader.generic-extractor-compatible = true;
  boot.loader.efi.canTouchEfiVariables = true;

  boot.kernelPackages = kernelPackages;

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
    "mitigations=off"
    "splash"
  ];

  # UKI generation
  boot.loader.uki = {
    enable = true;
    outputDir = "/boot/efi/EFI/kuios";
    name = "kuios";
    kernelImage = "${boot.kernelPackages.kernel}/Image";
    initrd = "/boot/initramfs.cpio.zst";
    cmdline = boot.kernelParams;
    splashImage = "${kuiosAssets}/share/backgrounds/kuios/splash.png";
  };

  # ────────────────────────────────────────────────────────────
  # FILESYSTEMS
  # ────────────────────────────────────────────────────────────
  fileSystems."/" = {
    device = "/dev/nvme0n1p2";
    fsType = "f2fs";
    options = [ "compress:zstd" "noatime" "discard" "background_gc=on" ];
  };

  fileSystems."/boot/efi" = {
    device = "/dev/nvme0n1p1";
    fsType = "vfat";
    options = [ "umask=0077" "noatime" "fmask=0077" "dmask=0077" ];
  };

  # ZRAM swap
  swapDevices = [
    { device = "/dev/zram0"; }
  ];

  systemd.zramDevices.zram0 = {
    memoryPercent = 50;
    compressionAlgorithm = "zstd";
  };

  # ────────────────────────────────────────────────────────────
  # HARDWARE (vgmfw21m laptop)
  # ────────────────────────────────────────────────────────────
  hardware.enableAllFirmware = true;
  hardware.enableRedistributableFirmware = true;

  # Intel GPU/NPU
  hardware.opengl = {
    enable = true;
    driSupport = true;
    driSupport32Bit = true;
  };
  hardware.vulkan.enable = true;
  hardware.intel.npu.enable = true;

  # Audio (SOF)
  hardware.pulseaudio = {
    enable = true;
    support32Bit = true;
  };
  services.pipewire = {
    enable = true;
    alsa.enable = true;
    alsa.support32Bit = true;
    pulse.enable = true;
    jack.enable = true;
  };

  # Bluetooth
  hardware.bluetooth.enable = true;

  # Sensors
  services.lm_sensors.enable = true;

  # Power management
  services.tlp.enable = true;
  services.tlp.settings = {
    CPU_SCALING_GOVERNOR_ON_AC = "performance";
    CPU_SCALING_GOVERNOR_ON_BAT = "powersave";
    CPU_ENERGY_PERF_POLICY_ON_AC = "performance";
    CPU_ENERGY_PERF_POLICY_ON_BAT = "power";
    PLATFORM_PROFILE_ON_AC = "performance";
    PLATFORM_PROFILE_ON_BAT = "low-power";
    START_CHARGE_THRESH_BAT0 = 75;
    STOP_CHARGE_THRESH_BAT0 = 80;
  };

  services.thermald.enable = true;
  services.fwupd.enable = true;

  # ────────────────────────────────────────────────────────────
  # NETWORKING
  # ────────────────────────────────────────────────────────────
  networking.hostName = "kuios";
  networking.networkmanager.enable = true;
  networking.networkmanager.wifi.backend = "iwd";
  services.iwd.enable = true;

  networking.firewall = {
    enable = true;
    allowedTCPPorts = [ 22 80 443 51820 ];
    allowedUDPPorts = [ 51820 ];
  };

  # ────────────────────────────────────────────────────────────
  # DESKTOP ENVIRONMENT - GNOME with KuiOS theme
  # ────────────────────────────────────────────────────────────
  services.xserver = {
    enable = true;
    displayManager.gdm = {
      enable = true;
      wayland = true;
      theme = {
        name = "kuios";
        background = "${kuiosAssets}/share/backgrounds/kuios/default.svg";
        logo = "${kuiosAssets}/share/icons/hicolor/scalable/apps/kuios.svg";
      };
    };
    desktopManager.gnome = {
      enable = true;
      theme = "adw-gtk3-dark";
      iconTheme = "Adwaita";
      cursorTheme = "Adwaita";
      gsettings = {
        "org.gnome.desktop.interface" = {
          gtk-theme = "adw-gtk3-dark";
          color-scheme = "prefer-dark";
          font-name = "Inter 10";
          monospace-font-name = "JetBrains Mono 10";
          document-font-name = "Inter 10";
          cursor-theme = "Adwaita";
          cursor-size = 24;
          enable-animations = true;
          enable-hot-corners = true;
        };
        "org.gnome.desktop.background" = {
          picture-uri = "file://${kuiosAssets}/share/backgrounds/kuios/default.svg";
          picture-uri-dark = "file://${kuiosAssets}/share/backgrounds/kuios/default.svg";
          primary-color = "#000000";
          secondary-color = "#1a1a2e";
          color-shading-type = "vertical";
        };
        "org.gnome.desktop.screensaver" = {
          picture-uri = "file://${kuiosAssets}/share/backgrounds/kuios/default.svg";
          lock-enabled = true;
          idle-activation-enabled = true;
        };
        "org.gnome.shell" = {
          favorite-apps = [
            "org.gnome.Nautilus.desktop"
            "org.gnome.Terminal.desktop"
            "org.gnome.TextEditor.desktop"
            "org.mozilla.firefox.desktop"
            "com.visualstudio.code.desktop"
            "kui-shell.desktop"
            "kui-pkg.desktop"
          ];
          app-picker-layout = [ "kuios", "frequent", "all" ];
        };
        "org.gnome.mutter" = {
          dynamic-workspaces = true;
          workspaces-only-on-primary = false;
        };
        "org.gnome.desktop.wm.preferences" = {
          button-layout = "close,minimize,maximize:";
          focus-mode = "click";
          auto-raise = false;
        };
        "org.gnome.settings-daemon.plugins.power" = {
          power-button-action = "interactive";
          sleep-inactive-ac-type = "nothing";
          sleep-inactive-battery-type = "suspend";
        };
      };
    };
    windowManager.gnome = { enable = true; };
    libinput = {
      enable = true;
      accelProfile = "flat";
      tap-to-click = true;
      natural-scroll = true;
    };
  };

  # Fonts
  fonts.fonts = with pkgs; [
    inter-font
    jetbrains-mono
    noto-fonts
    noto-fonts-emoji
    noto-fonts-cjk
    google-fonts.source-sans-pro
    google-fonts.source-code-pro
  ];
  fonts.fontconfig.enable = true;
  fonts.fontconfig.defaultFonts = {
    sansSerif = [ "Inter" ];
    monospace = [ "JetBrains Mono" ];
    serif = [ "Noto Serif" ];
  };

  # ────────────────────────────────────────────────────────────
  # KUIOS SERVICES
  # ────────────────────────────────────────────────────────────
  systemd.services.kui-pkgfs = {
    description = "KuiOS Package Filesystem";
    wantedBy = [ "multi-user.target" ];
    after = [ "local-fs.target" ];
    before = [ "kui-kuid.service" "graphical.target" ];
    serviceConfig = {
      Type = "oneshot";
      RemainAfterExit = true;
      ExecStartPre = [
        "${pkgs.coreutils}/bin/mkdir -p /var/lib/kui/pkg/cas/blobs"
        "${pkgs.coreutils}/bin/mkdir -p /var/lib/kui/pkg/overlay-upper"
        "${pkgs.coreutils}/bin/mkdir -p /var/lib/kui/pkg/overlay-work"
        "${pkgs.kmod}/bin/modprobe pkgfs"
        "${pkgs.kmod}/bin/modprobe erofs"
        "${pkgs.kmod}/bin/modprobe overlay"
      ];
      ExecStart = "${pkgs.kui-pkgfs-mount}/bin/kui-pkgfs-mount /var/lib/kui/pkg/cas /usr";
      ExecStop = "${pkgs.kui-pkgfs-mount}/bin/kui-pkgfs-umount /usr";
    };
  };

  systemd.services.kui-kuid = {
    description = "KuiOS AI Inference Daemon";
    wantedBy = [ "multi-user.target" ];
    after = [ "kui-pkgfs.service" "network-online.target" ];
    serviceConfig = {
      Type = "notify";
      User = "kuid";
      Group = "kuid";
      ExecStart = "${pkgs.kuid}/bin/kuid --socket /run/kuid.sock --model-dir /var/lib/kui/models --max-models 4 --default-backend llama.cpp";
      Restart = "on-failure";
      RestartSec = 5;
      LimitMEMLOCK = "infinity";
      LimitNOFILE = 65536;
      CapabilityBoundingSet = "CAP_IPC_LOCK CAP_SYS_RESOURCE";
      AmbientCapabilities = "CAP_IPC_LOCK CAP_SYS_RESOURCE";
      Environment = "RUST_LOG=info KUIOS_VERSION=${kuiosVersion}";
    };
  };

  systemd.services.kui-shell-daemon = {
    description = "KuiOS AI Shell Assistant";
    wantedBy = [ "graphical.target" ];
    after = [ "kui-kuid.service" ];
    serviceConfig = {
      Type = "simple";
      User = "%u";
      ExecStart = "${pkgs.kui-shell}/bin/kui-shell --daemon";
      Restart = "on-failure";
      Environment = "KUID_SOCKET=/run/kuid.sock";
    };
  };

  # ────────────────────────────────────────────────────────────
  # USERS & GROUPS
  # ────────────────────────────────────────────────────────────
  users.users.kui = {
    isNormalUser = true;
    description = "KuiOS User";
    extraGroups = [ "wheel" "networkmanager" "video" "audio" "render" "kui" "kvm" "libvirt" ];
    packages = with pkgs; [
      firefox
      vscode
      git
      cargo
      rust-analyzer
      htop
      btop
      nvtop
      intel-gpu-tools
      nvme-cli
      kdeconnect
    ];
    shell = pkgs.zsh;
  };

  users.users.kuid = {
    isSystemUser = true;
    group = "kuid";
    home = "/var/lib/kuid";
    description = "KuiOS AI Daemon";
  };

  users.groups.kui = {};
  users.groups.kuid = {};
  users.groups.render = {};

  # ────────────────────────────────────────────────────────────
  # PACKAGES
  # ────────────────────────────────────────────────────────────
  environment.systemPackages = with pkgs; [
    # Core system
    kernelPackages.kernel
    systemd
    dbus
    polkit
    seatd
    elogind

    # KuiOS core
    kui-pkg
    kui-shell
    kui-init
    kui-build
    kuid

    # AI stack
    llama-cpp
    onnxruntime
    python312Packages.torch
    python312Packages.transformers
    python312Packages.accelerate
    python312Packages.peft
    python312Packages.bitsandbytes

    # GNOME apps
    gnome.gnome-terminal
    gnome.nautilus
    gnome.text-editor
    gnome.control-center
    gnome.settings-daemon
    gnome.calculator
    gnome.clocks
    gnome.console
    gnome.disks
    gnome.font-viewer
    gnome.logs
    gnome.screenshot
    gnome.software
    gnome.system-monitor
    gnome.tweaks
    gnome.calendar
    gnome.contacts
    gnome.weather
    gnome.maps
    gnome.music
    gnome.videos
    loupe
    snapshot

    # Utilities
    firefox
    vscode
    git
    curl
    wget
    unzip
    p7zip
    htop
    btop
    nvtop
    intel-gpu-tools
    nvme-cli
    fwupd
    efibootmgr
    sbsigntool
    zstd
    jq
    yq
    fzf
    ripgrep
    fd
    bat
    eza
    starship
    zsh
    fish
    tmux
    neovim
    helix
    micro

    # Development
    cargo
    rust-analyzer
    nodejs
    python312
    python312Packages.pip
    python312Packages.virtualenv
    docker
    podman
    buildah
    skopeo

    # KuiOS assets & theme
    kuiosAssets
    adwGtkTheme
    kuiosGnomeTheme
  ];

  # ────────────────────────────────────────────────────────────
  # KUIOS BRANDING & CUSTOMIZATION
  # ────────────────────────────────────────────────────────────
  environment.etc."kui/version" = {
    text = kuiosVersion;
  };

  environment.etc."kui/pkg-repos.toml" = {
    text = ''
      [kuios-core]
      url = "https://repo.kuios.org/core"
      enabled = true
      priority = 10
      verify_signatures = true

      [kuios-ai]
      url = "https://repo.kuios.org/ai"
      enabled = true
      priority = 20
      verify_signatures = true

      [kuios-community]
      url = "https://repo.kuios.org/community"
      enabled = true
      priority = 30
      verify_signatures = true
    '';
  };

  environment.etc."kui/ai-daemon.toml" = {
    text = ''
      socket = "/run/kuid.sock"
      model_dir = "/var/lib/kui/models"
      max_models = 4
      default_backend = "llama.cpp"
      npu_device = "/dev/intel-npu"
      log_level = "info"

      [compute_profiles.npu-preferred]
      priority = ["npu", "gpu", "cpu"]
      llama_cpp_npu_layers = 32

      [compute_profiles.gpu-only]
      priority = ["gpu"]

      [compute_profiles.cpu-fallback]
      priority = ["cpu"]
    '';
  };

  environment.etc."issue" = {
    text = ''
      KuiOS ${kuiosVersion} \\n \\l
    '';
  };

  environment.etc."issue.net" = {
    text = "KuiOS ${kuiosVersion}";
  };

  # MOTD
  environment.etc."motd" = {
    text = ''

      ╔═══════════════════════════════════════════════════════════╗
      ║                                                              ║
      ║    ██╗  ██╗ ██████╗ ██████╗ ██████╗  █████╗ ██████╗         ║
      ║    ██║  ██║██╔═══██╗██╔══██╗██╔══██╗██╔══██╗██╔══██╗        ║
      ║    ███████║██║   ██║██████╔╝██║  ██║███████║██║  ██║        ║
      ║    ██╔══██║██║   ██║██╔══██╗██║  ██║██╔══██║██║  ██║        ║
      ║    ██║  ██║╚██████╔╝██║  ██║██████╔╝██║  ██║██████╔╝        ║
      ║    ╚═╝  ╚═╝ ╚═════╝ ╚═╝  ╚═╝╚═════╝ ╚═╝  ╚═╝╚═════╝         ║
      ║                                                              ║
      ║    Version: ${kuiosVersion}                                    ║
      ║    Hardware: vgmfw21m                                        ║
      ║    Kernel: Linux ${kernelPackages.kernel.version}   ║
      ║                                                              ║
      ║    AI-First Linux Distribution                               ║
      ║    https://kuios.org                                         ║
      ║                                                              ║
      ╚═══════════════════════════════════════════════════════════╝

      Commands:
        kui-pkg install <pkg>     # Install package
        kui-pkg model pull <model> # Download AI model
        kui-pkg model run <model>  # Run inference
        kui-pkg doctor             # System health check

    '';
  };

  # ────────────────────────────────────────────────────────────
  # SYSTEMD BOOT SPLASH (plymouth)
  # ────────────────────────────────────────────────────────────
  services.plymouth = {
    enable = true;
    theme = "kuios";
    extraConfig = ''
      [Daemon]
      ShowDelay=0
      Theme=kuios
    '';
  };

  # Plymouth theme
  systemd.packages = [ (pkgs.plymouth.withTheme {
    name = "kuios";
    src = ./plymouth-theme;
    backgroundColor = "#000000";
    image = {
      file = "${kuiosAssets}/share/backgrounds/kuios/logo.png";
      x = 0.5;
      y = 0.4;
      scale = 0.3;
    };
    progressBar = {
      x = 0.5;
      y = 0.7;
      width = 0.4;
      height = 4;
    };
  }) ];

  # ────────────────────────────────────────────────────────────
  # LOCALE & TIME
  # ────────────────────────────────────────────────────────────
  i18n.defaultLocale = "en_US.UTF-8";
  i18n.supportedLocales = [ "en_US.UTF-8" "zh_CN.UTF-8" "ja_JP.UTF-8" "ko_KR.UTF-8" ];
  time.timeZone = "UTC";
  services.timesyncd.enable = true;

  # ────────────────────────────────────────────────────────────
  # SECURITY
  # ────────────────────────────────────────────────────────────
  security.landlock.enable = true;
  security.apparmor.enable = true;
  security.apparmor.profiles = [
    "/etc/apparmor.d/kui-pkg"
    "/etc/apparmor.d/kui-kuid"
  ];

  # ────────────────────────────────────────────────────────────
  # AUTO-UPDATES (via kui-pkg, not system)
  # ────────────────────────────────────────────────────────────
  system.autoUpgrade.enable = false;

  # ────────────────────────────────────────────────────────────
  # NIX SETTINGS
  # ────────────────────────────────────────────────────────────
  nix.settings = {
    experimental-features = [ "nix-command" "flakes" ];
    substituters = [ "https://cache.nixos.org" "https://cache.kuios.org" ];
    trusted-public-keys = [
      "cache.nixos.org-1:6NCHdD59X431o0gWypbMrAURkbJ16ZPMQFGspcDShjY="
      "cache.kuios.org-1:kuios-cache-key"
    ];
  };

  # ────────────────────────────────────────────────────────────
  # DOCUMENTATION
  # ────────────────────────────────────────────────────────────
  documentation.enable = false;

  # ────────────────────────────────────────────────────────────
  # SYSTEM STATE
  # ────────────────────────────────────────────────────────────
  system.stateVersion = "24.05";
}