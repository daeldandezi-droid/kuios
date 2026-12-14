# KuiOS Package Definitions

{ pkgs, ... }:

let
  # Rust toolchain for cross-compilation
  rustToolchain = pkgs.rust-bin.stable.latest.default.override {
    targets = [ "x86_64-unknown-linux-musl" ];
  };

  # Cross-compilation target
  targetPlatform = pkgs.pkgsCross.musl64;

  # KuiOS build utilities
  kuios-build = pkgs.stdenv.mkDerivation {
    name = "kuios-build-utils";
    nativeBuildInputs = with pkgs; [ bash coreutils findutils gnused ];
    buildInputs = with pkgs; [ rustToolchain cargo ];
    installPhase = ''
      mkdir -p $out/bin
      cat > $out/bin/kui-build <<'EOF'
#!/usr/bin/env bash
# KuiOS Build Wrapper
set -euo pipefail

TARGET="x86_64-unknown-linux-musl"
export CARGO_TARGET_${TARGET//-/_}_LINKER=${pkgs.clang}/bin/clang
export CARGO_TARGET_${TARGET//-/_}_AR=${pkgs.llvm}/bin/llvm-ar
export RUSTFLAGS="-C target-feature=+crt-static -Clink-arg=-fuse-ld=lld"

exec cargo "$@" --target $TARGET
EOF
      chmod +x $out/bin/kui-build
    '';
  };

in rec {
  # ────────────────────────────────────────────────────────────
  # KuiOS Kernel with patches
  # ────────────────────────────────────────────────────────────
  kuios-kernel = pkgs.linuxPackages_latest.kernel.override {
    structuredExtraConfig = with pkgs.lib.kernel; {
      KUI_PKGFS = yes;
      KUI_AI_SCHED = yes;
      KUI_MODEL_MEM = yes;
    };
    kernelPatches = [
      {
        name = "pkgfs";
        patch = ./patches/pkgfs.patch;
      }
      {
        name = "ai-sched";
        patch = ./patches/ai-sched.patch;
      }
      {
        name = "model-mem";
        patch = ./patches/model-mem.patch;
      }
    ];
  };

  # ────────────────────────────────────────────────────────────
  # kui-pkg: Package Manager
  # ────────────────────────────────────────────────────────────
  kui-pkg = pkgs.rustPlatform.buildRustPackage rec {
    pname = "kui-pkg";
    version = "0.1.0";
    src = ../../kui-pkg;
    cargoSha256 = "";  # Will be filled by cargo2nix
    nativeBuildInputs = [ pkg-config ];
    buildInputs = [ pkgs.sqlite pkgs.zstd pkgs.openssl pkgs.libsodium ];
    RUSTFLAGS = "-C target-feature=+crt-static";
    CARGO_TARGET_DIR = "target";
    preBuild = ''
      export SQLITE_LIB_DIR=${pkgs.sqlite}/lib
      export SQLITE_INCLUDE_DIR=${pkgs.sqlite}/include
      export OPENSSL_DIR=${pkgs.openssl}/dev
      export SODIUM_LIB_DIR=${pkgs.libsodium}/lib
      export SODIUM_INCLUDE_DIR=${pkgs.libsodium}/include
    '';
    installPhase = ''
      mkdir -p $out/bin
      cp target/x86_64-unknown-linux-musl/release/kui-pkg $out/bin/
    '';
    meta = with pkgs.lib; {
      description = "KuiOS Package Manager";
      license = licenses.gpl3Plus;
      platforms = platforms.linux;
    };
  };

  # ────────────────────────────────────────────────────────────
  # kuid: AI Inference Daemon
  # ────────────────────────────────────────────────────────────
  kuid = pkgs.rustPlatform.buildRustPackage rec {
    pname = "kuid";
    version = "0.1.0";
    src = ../../kuid;
    cargoSha256 = "";
    nativeBuildInputs = [ pkg-config ];
    buildInputs = [
      pkgs.llama-cpp
      pkgs.onnxruntime
      pkgs.protobuf
    ];
    RUSTFLAGS = "-C target-feature=+crt-static";
    features = [ "llama-cpp" "onnxruntime" ];
    installPhase = ''
      mkdir -p $out/bin
      cp target/x86_64-unknown-linux-musl/release/kuid $out/bin/
    '';
    meta = with pkgs.lib; {
      description = "KuiOS AI Inference Daemon";
      license = licenses.gpl3Plus;
      platforms = platforms.linux;
    };
  };

  # ────────────────────────────────────────────────────────────
  # kui-shell: AI-enhanced Shell
  # ────────────────────────────────────────────────────────────
  kui-shell = pkgs.stdenv.mkDerivation rec {
    pname = "kui-shell";
    version = "0.1.0";
    src = ../../kui-shell;
    nativeBuildInputs = [ pkgs.cmake pkgs.pkg-config rustToolchain ];
    buildInputs = [ pkgs.readline pkgs.ncurses ];
    buildPhase = ''
      cargo build --release --target x86_64-unknown-linux-musl
    '';
    installPhase = ''
      mkdir -p $out/bin $out/share/kui/shell
      cp target/x86_64-unknown-linux-musl/release/kui-shell $out/bin/
      cp -r completions/* $out/share/kui/shell/
    '';
    meta = with pkgs.lib; {
      description = "KuiOS AI-Enhanced Shell";
      license = licenses.gpl3Plus;
    };
  };

  # ────────────────────────────────────────────────────────────
  # kui-init: Initramfs init
  # ────────────────────────────────────────────────────────────
  kui-init = pkgs.stdenv.mkDerivation rec {
    pname = "kui-init";
    version = "0.1.0";
    src = ../../kui-init;
    nativeBuildInputs = [ pkgs.cmake pkgs.pkg-config ];
    buildInputs = [ pkgs.kmod pkgs.libmount pkgs.util-linux ];
    buildPhase = ''
      cmake -B build -DCMAKE_BUILD_TYPE=Release -DCMAKE_INSTALL_PREFIX=/usr
      cmake --build build -j$(nproc)
    '';
    installPhase = ''
      mkdir -p $out/bin $out/lib/kui
      cp build/kui-init $out/bin/
      cp build/kui-hwdetect $out/lib/kui/
      cp build/kui-fsck $out/lib/kui/
    '';
    meta = with pkgs.lib; {
      description = "KuiOS Initramfs Init";
      license = licenses.gpl3Plus;
    };
  };

  # ────────────────────────────────────────────────────────────
  # kui-build: Build tool
  # ────────────────────────────────────────────────────────────
  kui-build = pkgs.writeShellScriptBin "kui-build" ''
    #!/usr/bin/env bash
    # KuiOS Build Tool
    set -euo pipefail

    TARGET="x86_64-unknown-linux-musl"
    export CARGO_TARGET_${TARGET//-/_}_LINKER=${pkgs.clang}/bin/clang
    export CARGO_TARGET_${TARGET//-/_}_AR=${pkgs.llvm}/bin/llvm-ar
    export RUSTFLAGS="-C target-feature=+crt-static -Clink-arg=-fuse-ld=lld"

    exec cargo "$@" --target $TARGET
  '';

  # ────────────────────────────────────────────────────────────
  # AI Model Packages
  # ────────────────────────────────────────────────────────────
  kui-ai-model-llama-3-2-3b-q4 = pkgs.stdenv.mkDerivation rec {
    pname = "kui-ai-model-llama-3.2-3b-q4";
    version = "3.2.1";
    src = pkgs.fetchurl {
      url = "https://huggingface.co/TheBloke/Llama-3.2-3B-GGUF/resolve/main/llama-3.2-3b.Q4_K_M.gguf";
      sha256 = "sha256-xxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxx";
    };
    nativeBuildInputs = [ pkgs.coreutils ];
    installPhase = ''
      mkdir -p $out/share/kui/models/llama-3.2-3b-q4
      cp $src $out/share/kui/models/llama-3.2-3b-q4/model.gguf
      cat > $out/share/kui/models/llama-3.2-3b-q4/config.json <<EOF
{
  "name": "llama-3.2-3b-q4",
  "format": "gguf",
  "quantization": "Q4_K_M",
  "context_length": 8192,
  "target_device": "npu",
  "memory_requirement_mb": 2048,
  "parameter_count": "3B",
  "model_family": "llama",
  "tokenizer": "llama3"
}
EOF
    '';
    meta = with pkgs.lib; {
      description = "Llama 3.2 3B Q4_K_M for KuiOS NPU";
      license = licenses.gpl3Plus;
    };
  };

  # ────────────────────────────────────────────────────────────
  # Base System Image
  # ────────────────────────────────────────────────────────────
  kuios-minimal = pkgs.stdenv.mkDerivation rec {
    pname = "kuios-minimal";
    version = "0.1.0";
    src = pkgs.nixpkgs;
    nativeBuildInputs = [ pkgs.mksquashfs pkgs.erofs-utils pkgs.zstd ];
    installPhase = ''
      mkdir -p $out
      # This would create the base EROFS image
      # For now, just a placeholder
      echo "KuiOS minimal base" > $out/README
    '';
    meta = with pkgs.lib; {
      description = "KuiOS Minimal Base System";
      license = licenses.gpl3Plus;
    };
  };

  # ────────────────────────────────────────────────────────────
  # ISO Image
  # ────────────────────────────────────────────────────────────
  kuios-iso = pkgs.stdenv.mkDerivation rec {
    pname = "kuios-iso";
    version = "0.1.0";
    src = ./.;
    nativeBuildInputs = [ pkgs.xorriso pkgs.mtools pkgs.efibootmgr pkgs.squashfs-tools ];
    buildInputs = [ kuios-kernel kui-init kui-pkg kuid ];
    buildPhase = ''
      # Build UKI
      mkdir -p uki
      cp ${kuios-kernel}/Image uki/kernel
      cp ${kui-init}/bin/kui-init uki/init
      # Create initramfs
      cd uki
      find . -print0 | cpio --null -ov --format=newc | zstd -19 > ../initramfs.cpio.zst
      # Create UKI
      objcopy \
        --add-section .osrel=/usr/lib/os-release --change-section-vma .osrel=0x20000 \
        --add-section .cmdline=/tmp/cmdline --change-section-vma .cmdline=0x30000 \
        --add-section .linux=uki/kernel --change-section-vma .linux=0x40000 \
        --add-section .initrd=../initramfs.cpio.zst --change-section-vma .initrd=0x3000000 \
        ${pkgs.gnu-efi}/share/gnu-efi/x86_64/efi/bootx64.efi ../kuios.efi
    '';
    installPhase = ''
      mkdir -p $out/iso/boot
      cp kuios.efi $out/iso/boot/kuios.efi
      # Create ISO
      xorriso -as mkisofs \
        -o $out/kuios-${version}-x86_64.iso \
        -b boot/kuios.efi \
        -no-emul-boot \
        -efi-boot-part \
        --efi-boot-image \
        --protective-msdos-label \
        $out/iso
    '';
    meta = with pkgs.lib; {
      description = "KuiOS Installation ISO";
      license = licenses.gpl3Plus;
    };
  };
}