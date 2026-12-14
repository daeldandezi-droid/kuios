# KuiOS Nix Flake - Reproducible build system

{
  description = "KuiOS - AI-first Linux distribution for vgmfw21m";

  inputs = {
    nixpkgs.url = "github:NixOS/nixpkgs/nixos-unstable";
    nixpkgs-stable.url = "github:NixOS/nixpkgs/nixos-23.11";
    rust-overlay.url = "github:oxalica/rust-overlay";
    nur.url = "github:nix-community/NUR";
    kuios-pkgs.url = "github:kuios/kuios-pkgs";
    # Linux kernel 7.3.8 from kernel.org via nixpkgs
    linux-7_3_8.url = "github:NixOS/nixpkgs/nixos-unstable";
    linux-7_3_8.flake = false;
  };

  outputs = { self, nixpkgs, nixpkgs-stable, rust-overlay, nur, kuios-pkgs, linux-7_3_8, ... }:
    let
      # Supported systems
      systems = [ "x86_64-linux" "aarch64-linux" ];

      # Overlay for Rust toolchain
      rustToolchain = (import rust-overlay).latest.default;

      # For each system
      forAllSystems = f: nixpkgs.lib.genAttrs systems (system: f system);

      # Base pkgs with rust overlay
      pkgsFor = system: (import nixpkgs {
        inherit system;
        overlays = [ rustToolchain ];
        config = {
          allowUnfree = true;
          packageOverrides = pkgs: {
            # KuiOS custom packages
            kuios = import ./pkgs { inherit pkgs; };
            # Linux 7.3.8 kernel with KuiOS patches
            linux_7_3_8 = pkgs.linuxPackages_latest.kernel.override {
              version = "7.3.8";
              src = pkgs.fetchurl {
                url = "https://cdn.kernel.org/pub/linux/kernel/v7.x/linux-7.3.8.tar.xz";
                sha256 = "sha256-92e118f37ec9971bb20f91144cc5907fac4af7899f60109681ce2462e0e22eec";
              };
              structuredExtraConfig = with pkgs.lib.kernel; {
                KUI_PKGFS = yes;
                KUI_AI_SCHED = yes;
                KUI_MODEL_MEM = yes;
                INTEL_NPU_DRV = yes;
                DRM_XE = yes;
                DRM_I915 = yes;
                DRM_I915_GVT = yes;
                TRANSPARENT_HUGEPAGE = yes;
                TRANSPARENT_HUGEPAGE_ALWAYS = yes;
                ZRAM = yes;
                ZRAM_WRITEBACK = yes;
                EROFS_FS = yes;
                EROFS_FS_ZIP = yes;
                F2FS_FS = yes;
                F2FS_FS_COMPRESSION = yes;
                OVERLAY_FS = yes;
                SECURITY_LANDLOCK = yes;
                BPF = yes;
                BPF_SYSCALL = yes;
                BPF_JIT = yes;
                INTEGRITY = yes;
                IMA = yes;
                EVM = yes;
              };
            };
          };
        };
      });

      # Kernel 7.3.8 package set
      kernelPackagesFor = system: pkgsFor system.linuxPackagesFor (pkgsFor system.linux_7_3_8);

      # vgmfw21m hardware configuration
      vgmfw21mHardware = { pkgs, ... }: {
        # Kernel with KuiOS patches - Linux 7.3.8
        boot.kernelPackages = kernelPackagesFor pkgs.system;
        boot.kernelPackages.kernel = kernelPackagesFor pkgs.system.kernel;

        # Hardware enablement
        hardware.enableAllFirmware = true;
        hardware.intel.npu.enable = true;
        hardware.opengl.enable = true;
        hardware.vulkan.enable = true;
        hardware.nvidia.modesetting.enable = true;

        # Power management
        powerManagement.cpuFreqGovernor = "powersave";
        services.tlp.enable = true;

        # KuiOS services
        services.kuios = {
          enable = true;
          pkgfs = {
            enable = true;
            casPath = "/var/lib/kui/pkg/cas";
            mergeRoot = "/usr";
          };
          kuid = {
            enable = true;
            socket = "/run/kuid.sock";
            modelDir = "/var/lib/kui/models";
            maxModels = 4;
          };
        };
      };

    in {
      # NixOS modules
      nixosModules = {
        kuios = import ./modules/kuios.nix;
        kuios-hardware.vgmfw21m = vgmfw21mHardware;
      };

      # Packages
      packages = forAllSystems (system: {
        default = pkgsFor system.kuios.kuios-minimal;
        kui-pkg = pkgsFor system.kuios.kui-pkg;
        kuid = pkgsFor system.kuios.kuid;
        kui-shell = pkgsFor system.kuios.kui-shell;
        kui-init = pkgsFor system.kuios.kui-init;
        kui-build = pkgsFor system.kuios.kui-build;
      });

      # ISO/Image builders
      nixosConfigurations = {
        # Minimal server/headless configuration for vgmfw21m
        kuios-vgmfw21m = forAllSystems (system: pkgsFor system.lib.nixosSystem {
          system = system;
          specialArgs = { kernelPackages = kernelPackagesFor system; };
          modules = [
            ({ config, pkgs, kernelPackages, ... }: {
              imports = [ ./configs/vgmfw21m.nix ];
              nixpkgs.overlays = [ (import ./pkgs/overlay.nix) ];
            })
          ];
        });

        # Full desktop ISO with GNOME, Apple theme, KuiOS 1.0.0 branding
        kuios-desktop = forAllSystems (system: pkgsFor system.lib.nixosSystem {
          system = system;
          specialArgs = { kernelPackages = kernelPackagesFor system; };
          modules = [
            ({ config, pkgs, kernelPackages, ... }: {
              imports = [
                ./configs/vgmfw21m.nix
                ./configs/kuios-desktop.nix
              ];
              nixpkgs.overlays = [ (import ./pkgs/overlay.nix) ];
            })
          ];
        });
      };

      # Development shells
      devShells = forAllSystems (system: {
        default = pkgsFor system.mkShell {
          buildInputs = with pkgsFor system; [
            clang llvm lld rustup cargo
            (kernelPackagesFor system).kernel.dev
            pkg-config
            sqlite zstd openssl
          ];
          SHELL_HOOK = ''
            export KUIOS_DEV=1
            export RUST_TARGET=x86_64-kuios-linux-musl
          '';
        };
      });

      # CI checks
      checks = forAllSystems (system: {
        build-kernel = pkgsFor system.lib.ci.runCommand "build-kernel" {} ''
          mkdir -p $out
          cd ${pkgsFor system.kuios.kuios-kernel}/src
          make -j$(nproc) O=$out
        '';
        build-kui-pkg = pkgsFor system.lib.ci.runCommand "build-kui-pkg" {} ''
          cd ${pkgsFor system.kuios.kui-pkg}
          cargo build --release --target x86_64-kuios-linux-musl
        '';
        test-unit = pkgsFor system.lib.ci.runCommand "test-unit" {} ''
          cd ${pkgsFor system.kuios.kui-pkg}
          cargo test --target x86_64-kuios-linux-musl
        '';
      });

      # Formatter
      formatter = forAllSystems (system: pkgsFor system.alejandra);
    };
}