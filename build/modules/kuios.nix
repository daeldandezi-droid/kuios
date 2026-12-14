# KuiOS NixOS Module

{ config, lib, pkgs, ... }:

with lib;

let
  cfg = config.services.kuios;
in {
  options.services.kuios = {
    enable = mkEnableOption "KuiOS core services";

    pkgfs = {
      enable = mkEnableOption "KuiOS Package Filesystem";
      casPath = mkOption {
        type = types.path;
        default = "/var/lib/kui/pkg/cas";
        description = "Content-addressable store path";
      };
      mergeRoot = mkOption {
        type = types.path;
        default = "/usr";
        description = "Merge root for package overlay";
      };
    };

    kuid = {
      enable = mkEnableOption "KuiOS AI Inference Daemon";
      socket = mkOption {
        type = types.path;
        default = "/run/kuid.sock";
        description = "Unix socket path for IPC";
      };
      modelDir = mkOption {
        type = types.path;
        default = "/var/lib/kui/models";
        description = "Model storage directory";
      };
      maxModels = mkOption {
        type = types.int;
        default = 4;
        description = "Maximum concurrent loaded models";
      };
      defaultBackend = mkOption {
        type = types.enum [ "llama.cpp" "onnxruntime" "tensorrt" ];
        default = "llama.cpp";
        description = "Default inference backend";
      };
    };

    shell = {
      enable = mkEnableOption "KuiOS Shell";
      aiCompletions = mkEnableOption "AI-powered shell completions";
    };

    repositories = mkOption {
      type = types.listOf (types.submodule {
        options = {
          name = mkOption { type = types.str; };
          url = mkOption { type = types.str; };
          enabled = mkOption { type = types.bool; default = true; };
          priority = mkOption { type = types.int; default = 10; };
          verifySignatures = mkOption { type = types.bool; default = true; };
        };
      });
      default = [
        { name = "kuios-core"; url = "https://repo.kuios.org/core"; priority = 10; }
        { name = "kuios-ai"; url = "https://repo.kuios.org/ai"; priority = 20; }
      ];
      description = "Package repositories";
    };
  };

  config = mkIf cfg.enable {
    # Kernel modules
    boot.kernelModules = [ "pkgfs" "overlay" "erofs" ];

    # Required packages
    environment.systemPackages = with pkgs; [
      kui-pkg
      kui-shell
      kui-init
      kui-build
    ] ++ lib.optional cfg.kuid.enable kuid;

    # pkgfs service
    systemd.services.kui-pkgfs = {
      description = "KuiOS Package Filesystem";
      wantedBy = [ "multi-user.target" ];
      after = [ "local-fs.target" ];
      before = [ "kui-kuid.service" ];
      serviceConfig = {
        Type = "oneshot";
        RemainAfterExit = true;
        ExecStartPre = [
          "${pkgs.coreutils}/bin/mkdir -p ${cfg.pkgfs.casPath}"
          "${pkgs.coreutils}/bin/mkdir -p ${cfg.pkgfs.mergeRoot}"
          "${pkgs.kmod}/bin/modprobe pkgfs"
        ];
        ExecStart = "${pkgs.kuios.kui-pkgfs-mount}/bin/kui-pkgfs-mount ${cfg.pkgfs.casPath} ${cfg.pkgfs.mergeRoot}";
        ExecStop = "${pkgs.kuios.kui-pkgfs-mount}/bin/kui-pkgfs-umount ${cfg.pkgfs.mergeRoot}";
      };
    };

    # kuid service
    systemd.services.kui-kuid = mkIf cfg.kuid.enable {
      description = "KuiOS AI Inference Daemon";
      wantedBy = [ "multi-user.target" ];
      after = [ "kui-pkgfs.service" "network-online.target" ];
      serviceConfig = {
        Type = "notify";
        User = "kuid";
        Group = "kuid";
        ExecStart = "${pkgs.kuid}/bin/kuid \
          --socket ${cfg.kuid.socket} \
          --model-dir ${cfg.kuid.modelDir} \
          --max-models ${toString cfg.kuid.maxModels} \
          --default-backend ${cfg.kuid.defaultBackend}";
        Restart = "on-failure";
        RestartSec = 5;
        LimitMEMLOCK = "infinity";
        LimitNOFILE = 65536;
        CapabilityBoundingSet = "CAP_IPC_LOCK CAP_SYS_RESOURCE";
        AmbientCapabilities = "CAP_IPC_LOCK CAP_SYS_RESOURCE";
      };
    };

    # User/group for kuid
    users.users.kuid = mkIf cfg.kuid.enable {
      isSystemUser = true;
      group = "kuid";
      home = "/var/lib/kuid";
      description = "KuiOS AI Daemon";
    };

    users.groups.kuid = mkIf cfg.kuid.enable {};

    # Directories
    systemd.tmpfiles.rules = [
      "d ${cfg.pkgfs.casPath} 0755 root root -"
      "d ${cfg.pkgfs.casPath}/blobs 0755 root root -"
      "d ${cfg.kuid.modelDir} 0755 kuid kuid -"
      "d /var/lib/kui/pkg/db 0755 root root -"
      "d /var/lib/kui/pkg/overlay-upper 0755 root root -"
      "d /var/lib/kui/pkg/overlay-work 0755 root root -"
      "d /run/kui 0755 root root -"
    ];

    # Package repositories configuration
    environment.etc."kui/pkg-repos.toml".text = ''
      ${builtins.concatStringsSep "\n" (builtins.map (repo: ''
        [repo."${repo.name}"]
        url = "${repo.url}"
        enabled = ${lib.boolToString repo.enabled}
        priority = ${toString repo.priority}
        verify_signatures = ${lib.boolToString repo.verifySignatures}
      '') cfg.repositories)}
    '';

    # AI daemon config
    environment.etc."kui/ai-daemon.toml".text = mkIf cfg.kuid.enable ''
      socket = "${cfg.kuid.socket}"
      model_dir = "${cfg.kuid.modelDir}"
      max_models = ${toString cfg.kuid.maxModels}
      default_backend = "${cfg.kuid.defaultBackend}"
      npu_device = "/dev/intel-npu"
    '';

    # Hardware config for vgmfw21m
    hardware.enableAllFirmware = true;
    hardware.intel.npu.enable = true;
    services.thermald.enable = true;

    # Boot configuration for UKI
    boot.loader.efi.canTouchEfiVariables = true;
    boot.loader.efi.efiSysMountPoint = "/boot/efi";

    # Networking
    networking.networkmanager.enable = true;
    networking.firewall.enable = true;
    networking.firewall.allowedTCPPorts = [ 80 443 51820 ];
    networking.firewall.allowedUDPPorts = [ 51820 ];

    # Logging
    services.journald.extraConfig = ''
      SystemMaxUse=500M
      RuntimeMaxUse=200M
      Compress=yes
    '';

    # Security
    security.landlock.enable = true;
    security.apparmor.enable = true;
  };
}