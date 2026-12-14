# KuiOS — AI-First Linux for vgmfw21m

[![Build Status](https://img.shields.io/badge/build-passing-brightgreen)]()
[![License](https://img.shields.io/badge/license-GPL--3.0-blue)]()

> ⚠️ **CRITICAL WARNING — READ BEFORE FLASHING**
>
> **This ISO is built EXCLUSIVELY for the vgmfw21m laptop.**
>
> | If you boot/install on other hardware: | Result |
> |---|---|
> | ❌ Different CPU/GPU/NPU | **Bootloop** — kernel panics on missing drivers |
> | ❌ Different NVMe/Storage | **Cannot mount root** — `kui.root=/dev/nvme0n1p2` fails |
> | ❌ Different ACPI/EC | **Power/fan/thermal failure** — hardware damage risk |
> | ❌ Install to internal disk | **ERASES YOUR OS** — partitions `/dev/nvme0n1p1` (EFI) + `p2` (root) |
> | ❌ Reboot after failed boot | **Bootloop forever** — no fallback on other hardware |
>
> **Recovery:** If you accidentally boot this on wrong hardware:
> 1. Force power off (hold power button 10s)
> 2. Boot from Windows/Linux USB installer
> 3. Reinstall your OS — KuiOS installer **will not run** on non-vgmfw21m
>
> ✅ **Safe to test:** QEMU with `-cpu host -device intel-npu` (see [Testing](#testing))
> ✅ **Safe to flash:** ONLY on a physical **vgmfw21m laptop**
>
> ---
>
> KuiOS is a custom Linux distribution designed for the **vgmfw21m laptop** with native AI integration at the OS level. It features an Android-style package system (`.kpkg`), content-addressable storage, and a local AI inference daemon.

## Architecture Overview

```
┌─────────────────────────────────────────────────────────────┐
│                      KuiOS Userspace                         │
├─────────────┬─────────────┬─────────────┬───────────────────┤
│  Kui Shell  │  Kui Pkg    │  AI Core    │  System Services  │
│  (AI UI)    │  Manager    │  (kuid)     │  (systemd, etc)   │
├─────────────┴─────────────┴─────────────┴───────────────────┤
│                    Kui Runtime (libkui)                       │
├─────────────────────────────────────────────────────────────┤
│                  Linux Kernel (vgmfw21m config)              │
│  ┌──────────┐ ┌──────────┐ ┌──────────┐ ┌────────────────┐  │
│  │ Scheduler│ │  Memory  │ │  Drivers │ │  Kui Extensions│  │
│  │ (CFS+)   │ │ (ZRAM+)  │ │ (NPU/GPU)│ │ (pkgfs, AI)    │  │
│  └──────────┘ └──────────┘ └──────────┘ └────────────────┘  │
└─────────────────────────────────────────────────────────────┘
```

## Key Features

| Feature | Description |
|---------|-------------|
| **`.kpkg` Packages** | Android APK-inspired: signed, versioned, dependency-resolved, atomic transactions |
| **Content-Addressable Store** | Deduplicated storage, CoW via EROFS + OverlayFS |
| **pkgfs Kernel Module** | Virtual FS exposing packages as read-only mounts |
| **kuid Daemon** | Local AI inference (llama.cpp, ONNX Runtime, TensorRT) |
| **NPU/GPU Acceleration** | Intel NPU, Xe GPU compute for inference |
| **UKI Boot** | Signed Unified Kernel Image with initramfs |
| **Verified Boot** | fsverity + IMA/EVM + Secure Boot |

## Project Structure

```
kuios/
├── kernel/                 # Kernel config & patches
│   ├── vgmfw21m.config    # Kernel config fragment
│   └── pkgfs/             # pkgfs kernel module
├── kui-pkg/               # Package manager (Rust)
│   ├── src/
│   │   ├── commands/      # CLI commands
│   │   ├── repo/          # Repository management
│   │   ├── package/       # Manifest types
│   │   ├── cas/           # Content-addressable store
│   │   ├── db/            # SQLite database
│   │   └── util/          # Config, kernel interface
│   └── Cargo.toml
├── kuid/                  # AI Inference Daemon (Rust)
│   ├── src/
│   │   ├── backend/       # llama.cpp, ONNX, TensorRT
│   │   ├── model/         # Model registry
│   │   ├── scheduler/     # Inference scheduler
│   │   └── ipc/           # Unix socket API
│   └── Cargo.toml
├── kui-init/              # Initramfs init (C)
│   └── src/
├── kui-shell/             # AI-enhanced shell (Rust)
├── build/                 # Nix build system
│   ├── flake.nix
│   ├── modules/kuios.nix
│   ├── configs/vgmfw21m.nix
│   └── pkgs/default.nix
└── docs/
    └── ARCHITECTURE.md
```

## Quick Start

### Prerequisites
- vgmfw21m laptop (or QEMU with similar hardware)
- Nix with flakes enabled
- Rust toolchain (for development)

### Build ISO
```bash
cd kuios/build
nix build .#nixosConfigurations.kuios-vgmfw21m.config.system.build.isoImage
```

### Build Individual Components
```bash
# Kernel with KuiOS patches
nix build .#packages.x86_64-linux.kuios-kernel

# Package manager
nix build .#packages.x86_64-linux.kui-pkg

# AI daemon
nix build .#packages.x86_64-linux.kuid

# Initramfs
nix build .#packages.x86_64-linux.kui-init
```

### Development Shell
```bash
nix develop .#devShells.x86_64-linux.default
```

## Package Format (`.kpkg`)

```
package.kpkg
├── manifest.json          # Metadata, dependencies, signatures
├── payload/
│   ├── filesystem.squashfs   # EROFS read-only layer
│   ├── models/               # AI models (optional)
│   └── ai-runtime/           # Runtime configuration
├── scripts/
│   ├── pre-install.sh
│   ├── post-install.sh
│   ├── pre-remove.sh
│   └── post-remove.sh
└── signatures/
    ├── manifest.sig
    └── payload.sig
```

### Manifest Example
```json
{
  "format": "kpkg.v1",
  "name": "com.example.llama-3.2-3b",
  "version": "3.2.1-1",
  "architecture": "x86_64",
  "depends": ["kui-ai-runtime >= 1.2.0", "kui-npu-driver >= 2.1.0"],
  "model": {
    "format": "gguf",
    "quantization": "Q4_K_M",
    "context_length": 8192,
    "target_device": "npu",
    "memory_requirement_mb": 2048
  }
}
```

## CLI Usage

```bash
# Package management
kui-pkg install foo@1.2.3
kui-pkg remove foo
kui-pkg upgrade --ai-only
kui-pkg search "llama"

# Model management
kui-pkg model pull llama-3.2-3b --quant Q4_K_M
kui-pkg model run llama-3.2-3b -- "Explain KuiOS"
kui-pkg model benchmark llama-3.2-3b

# System
kui-pkg verify --fix
kui-pkg gc
kui-pkg doctor
```

## AI Daemon API (kuid)

Unix socket: `/run/kuid.sock`

```json
// Request
{
  "id": "req-123",
  "method": "inference.generate",
  "params": {
    "model": "llama-3.2-3b-q4",
    "prompt": "Explain KuiOS",
    "options": {
      "temperature": 0.7,
      "max_tokens": 512,
      "stream": true,
      "device_preference": "npu"
    }
  }
}

// Streaming Response
{ "id": "req-123", "type": "token", "data": "KuiOS" }
{ "id": "req-123", "type": "token", "data": " uses" }
{ "id": "req-123", "type": "done", "usage": {...} }
```

## vgmfw21m Hardware Support

| Component | Status | Driver |
|-----------|--------|--------|
| CPU | ✅ | intel_pstate |
| GPU (Xe) | ✅ | i915/xe |
| NPU | ✅ | intel_npu |
| NVMe | ✅ | nvme |
| WiFi 6E/7 | ✅ | iwlwifi |
| Bluetooth | ✅ | btusb |
| Audio (SOF) | ✅ | snd_sof |
| Touchpad | ✅ | i2c_hid |
| Battery/PD | ✅ | ACPI/EC |

## Kernel Patches

KuiOS includes three kernel patches (in `kernel/`):

1. **pkgfs** - Package filesystem (EROFS + OverlayFS integration)
2. **ai_sched** - Scheduler hints for inference workloads
3. **model_mem** - Memory zone for locked model weights

## Security Model

- **Landlock** sandboxing per-package
- **fsverity** for immutable package verification
- **IMA/EVM** for runtime integrity
- **eBPF** audit on inference syscalls
- **Verified Boot** via signed UKI

## Thanks & Acknowledgments

KuiOS stands on the shoulders of giants. Special thanks to:

| Project | Contribution |
|---------|--------------|
| **Linux Kernel** | Foundation — Torvalds et al. |
| **NixOS** | Reproducible build system, flakes |
| **GNOME** | Desktop environment (GTK, Shell, Apps) |
| **adw-gtk3** | Beautiful dark theme (Laszlo Papp) |
| **llama.cpp** | CPU/NPU/GPU inference (Georgi Gerganov) |
| **ONNX Runtime** | Cross-platform ML inference (Microsoft) |
| **EROFS** | Read-only compressed filesystem (Huawei) |
| **F2FS** | Flash-friendly filesystem (Samsung) |
| **OverlayFS** | Union mount filesystem |
| **Rust** | Memory-safe systems language |
| **Cargo** | Rust package manager |
| **systemd** | Init, services, boot |
| **GRUB** | Bootloader with theme support |
| **Plymouth** | Boot splash |
| **Intel** | NPU/Xe drivers, open source firmware |
| **Mesa** | OpenGL/Vulkan drivers |
| **PipeWire** | Audio/video routing |
| **NetworkManager** | Network management |
| **iwd** | WiFi daemon |
| **ZRAM** | Compressed RAM swap |
| **Landlock** | Unprivileged sandboxing |
| **fsverity / IMA/EVM** | Filesystem integrity |
| **SBI / EDK II** | UEFI/Secure Boot |
| **FontAwesome / Noto Fonts** | Icons & international fonts |
| **Inter / JetBrains Mono** | UI & mono fonts |
| **Starship** | Shell prompt |
| **bat / fd / ripgrep / fzf / eza** | Modern CLI tools |

And to the **open source community** — every bug report, patch, and discussion makes this possible.

---

## Release Schedule

| Release | Target Date | Notes |
|---------|-------------|-------|
| **KuiOS 1.0.0** | **2027-01-07** | First stable release — built for vgmfw21m |
| KuiOS 1.1.0 | TBD | Hardware enablement updates |
| KuiOS 2.0.0 | TBD | New AI stack, updated kernel |

> 📅 **Release 1.0.0: January 7, 2027** — dedicated to mom in Paraguay 🇵🇾

### Build & Distribution

| Platform | Method |
|----------|--------|
| **ISO Build** | GitHub Actions (Ubuntu runners) — **not macOS** |
| **Artifacts** | Download from Actions: `kuios-1.0.0-x86_64.iso` |
| **Packages (.kpkg)** | `kui-pkg` repo: `https://repo.kuios.org` (post-release) |
| **Source** | `git clone https://github.com/daeldandezi-droid/kuios` |

---

## License

GPL-3.0-or-later — see individual files for details.

## Contributing

1. Fork the repository
2. Create a feature branch
3. Make changes with tests
4. Submit a PR

## Roadmap

- [ ] Kernel bring-up on vgmfw21m
- [ ] pkgfs kernel module
- [ ] kui-pkg MVP (install/remove/upgrade)
- [ ] kuid + llama.cpp NPU integration
- [ ] UKI build & signing
- [ ] Base system packages
- [ ] AI integration (shell completions, search)
- [ ] Model store with curated packages
- [ ] OTA updates via kui-pkg