#!/usr/bin/env bash
# KuiOS 1.0.0 ISO Build Script for vgmfw21m laptop
# Run this ON the vgmfw21m laptop to build the bootable ISO

set -euo pipefail

# Colors
RED='\033[0;31m'
GREEN='\033[0;32m'
YELLOW='\033[1;33m'
BLUE='\033[0;34m'
CYAN='\033[0;36m'
NC='\033[0m' # No Color

KUIOS_VERSION="1.0.0"
KUIOS_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
BUILD_DIR="${KUIOS_DIR}/build-output"
ISO_NAME="kuios-${KUIOS_VERSION}-x86_64.iso"

log_info() { echo -e "${BLUE}[INFO]${NC} $*"; }
log_success() { echo -e "${GREEN}[SUCCESS]${NC} $*"; }
log_warn() { echo -e "${YELLOW}[WARN]${NC} $*"; }
log_error() { echo -e "${RED}[ERROR]${NC} $*"; }
log_step() { echo -e "\n${CYAN}==== $* ====${NC}\n"; }

# Check if running on vgmfw21m
check_hardware() {
    log_step "Checking Hardware"
    if [[ -f /sys/class/dmi/id/product_name ]]; then
        PRODUCT=$(cat /sys/class/dmi/id/product_name)
        log_info "Product: $PRODUCT"
        if [[ "$PRODUCT" != *"vgmfw21m"* && "$PRODUCT" != *"VGMFW21M"* ]]; then
            log_warn "Not running on vgmfw21m laptop (detected: $PRODUCT)"
            read -p "Continue anyway? (y/N) " -n 1 -r
            echo
            if [[ ! $REPLY =~ ^[Yy]$ ]]; then
                exit 1
            fi
        else
            log_success "Running on vgmfw21m laptop"
        fi
    fi

    # Check CPU
    log_info "CPU: $(lscpu | grep 'Model name' | cut -d: -f2 | xargs)"
    log_info "Cores: $(nproc)"

    # Check RAM
    RAM_GB=$(free -g | awk '/^Mem:/{print $2}')
    log_info "RAM: ${RAM_GB}GB"
    if [[ $RAM_GB -lt 16 ]]; then
        log_warn "Less than 16GB RAM, build may be slow"
    fi

    # Check disk space
    AVAIL_GB=$(df -BG "$KUIOS_DIR" | awk 'NR==2 {print $4}' | sed 's/G//')
    log_info "Available disk: ${AVAIL_GB}GB"
    if [[ $AVAIL_GB -lt 50 ]]; then
        log_error "Need at least 50GB free disk space"
        exit 1
    fi
}

# Install Nix if not present
install_nix() {
    log_step "Checking Nix Installation"
    if command -v nix &> /dev/null; then
        log_success "Nix already installed: $(nix --version)"
        return
    fi

    log_info "Installing Nix (determinate systems installer)..."
    curl --proto '=https' --tlsv1.2 -sSf -L https://install.determinate.systems/nix | sh -s -- install linux \
        --init none \
        --no-confirm \
        --extra-conf "experimental-features = nix-command flakes" \
        --extra-conf "max-jobs = auto" \
        --extra-conf "cores = 0"

    # Source nix
    if [[ -f /nix/var/nix/profiles/default/etc/profile.d/nix-daemon.sh ]]; then
        source /nix/var/nix/profiles/default/etc/profile.d/nix-daemon.sh
    fi

    log_success "Nix installed: $(nix --version)"
}

# Configure Nix for building
configure_nix() {
    log_step "Configuring Nix"

    # Add kuios binary cache (if available)
    if [[ -n "${KUIOS_CACHE_KEY:-}" ]]; then
        sudo mkdir -p /etc/nix
        sudo tee /etc/nix/nix.conf > /dev/null <<EOF
experimental-features = nix-command flakes
max-jobs = auto
cores = 0
substituters = https://cache.nixos.org https://cache.kuios.org
trusted-public-keys = cache.nixos.org-1:6NCHdD59X431o0gWypbMrAURkbJ16ZPMQFGspcDShjY= cache.kuios.org-1:${KUIOS_CACHE_KEY}
EOF
        log_info "Added kuios binary cache"
    fi

    # Enable flakes
    nix --extra-experimental-features 'nix-command flakes' --version
}

# Build kernel with KuiOS patches
build_kernel() {
    log_step "Building KuiOS Kernel"
    cd "$KUIOS_DIR"

    log_info "Building kernel with pkgfs, ai_sched, model_mem patches..."
    nix build --extra-experimental-features 'nix-command flakes' \
        .#kernel \
        --out-link "$BUILD_DIR/kernel" \
        --show-trace

    log_success "Kernel built: $(readlink -f "$BUILD_DIR/kernel")"
}

# Build kui-pkg
build_kui_pkg() {
    log_step "Building kui-pkg"
    cd "$KUIOS_DIR"

    nix build --extra-experimental-features 'nix-command flakes' \
        .#kui-pkg \
        --out-link "$BUILD_DIR/kui-pkg" \
        --show-trace

    log_success "kui-pkg built: $(readlink -f "$BUILD_DIR/kui-pkg")"
}

# Build kuid
build_kuid() {
    log_step "Building kuid (AI Daemon)"
    cd "$KUIOS_DIR"

    nix build --extra-experimental-features 'nix-command flakes' \
        .#kuid \
        --out-link "$BUILD_DIR/kuid" \
        --show-trace

    log_success "kuid built: $(readlink -f "$BUILD_DIR/kuid")"
}

# Build kui-init (initramfs)
build_kui_init() {
    log_step "Building kui-init (initramfs)"
    cd "$KUIOS_DIR"

    nix build --extra-experimental-features 'nix-command flakes' \
        .#kui-init \
        --out-link "$BUILD_DIR/kui-init" \
        --show-trace

    log_success "kui-init built: $(readlink -f "$BUILD_DIR/kui-init")"
}

# Build ISO
build_iso() {
    log_step "Building KuiOS ${KUIOS_VERSION} ISO"
    cd "$KUIOS_DIR"

    # Clean previous build
    rm -rf "$BUILD_DIR/iso"
    mkdir -p "$BUILD_DIR/iso"

    log_info "Building NixOS ISO with GNOME desktop, KuiOS theme..."
    nix build --extra-experimental-features 'nix-command flakes' \
        .#nixosConfigurations.kuios-desktop.config.system.build.isoImage \
        --out-link "$BUILD_DIR/iso/result" \
        --show-trace \
        --impure

    # Copy ISO to known location
    ISO_PATH=$(readlink -f "$BUILD_DIR/iso/result/iso/"*.iso | head -1)
    if [[ -f "$ISO_PATH" ]]; then
        cp "$ISO_PATH" "$BUILD_DIR/$ISO_NAME"
        log_success "ISO created: $BUILD_DIR/$ISO_NAME"
        log_info "Size: $(du -h "$BUILD_DIR/$ISO_NAME" | cut -f1)"
        log_info "SHA256: $(sha256sum "$BUILD_DIR/$ISO_NAME" | cut -d' ' -f1)"
    else
        log_error "ISO not found in build output"
        exit 1
    fi
}

# Verify ISO
verify_iso() {
    log_step "Verifying ISO"
    ISO_PATH="$BUILD_DIR/$ISO_NAME"

    # Check it's a valid ISO
    if file "$ISO_PATH" | grep -q "ISO 9660"; then
        log_success "Valid ISO 9660 image"
    else
        log_error "Not a valid ISO image"
        exit 1
    fi

    # Check for EFI boot
    if xorriso -indev "$ISO_PATH" -find /EFI/BOOT -name "*.efi" 2>/dev/null | grep -q .; then
        log_success "EFI boot files present"
    else
        log_warn "EFI boot files not detected"
    fi

    # Check for kernel
    if xorriso -indev "$ISO_PATH" -find /boot -name "vmlinuz*" 2>/dev/null | grep -q .; then
        log_success "Kernel present in ISO"
    else
        log_warn "Kernel not detected in ISO"
    fi

    # Check for initramfs
    if xorriso -indev "$ISO_PATH" -find /boot -name "initramfs*" 2>/dev/null | grep -q .; then
        log_success "Initramfs present in ISO"
    else
        log_warn "Initramfs not detected in ISO"
    fi
}

# Test in QEMU (optional)
test_qemu() {
    log_step "QEMU Test (Optional)"
    read -p "Test ISO in QEMU? (y/N) " -n 1 -r
    echo
    if [[ $REPLY =~ ^[Yy]$ ]]; then
        log_info "Starting QEMU test (Ctrl+A X to exit)..."
        qemu-system-x86_64 \
            -enable-kvm \
            -cpu host \
            -m 4G \
            -smp 4 \
            -drive file="$BUILD_DIR/$ISO_NAME",format=raw,if=virtio \
            -device virtio-net-pci,netdev=net0 \
            -netdev user,id=net0,hostfwd=tcp::2222-:22 \
            -display gtk,gl=on \
            -bios /usr/share/ovmf/OVMF.fd \
            -serial mon:stdio
    fi
}

# Flash to USB (optional)
flash_usb() {
    log_step "Flash to USB (Optional)"
    log_warn "This will DESTROY all data on the target device!"
    lsblk -d -o NAME,SIZE,MODEL,TRAN | grep -E "(usb|nvme)"
    echo
    read -p "Enter device to flash (e.g., /dev/sdX): " DEVICE
    if [[ ! -b "$DEVICE" ]]; then
        log_error "Device $DEVICE not found"
        return
    fi

    read -p "FLASH $DEVICE with KuiOS ${KUIOS_VERSION}? Type 'YES' to confirm: " CONFIRM
    if [[ "$CONFIRM" != "YES" ]]; then
        log_info "Aborted"
        return
    fi

    log_info "Flashing ISO to $DEVICE..."
    sudo dd if="$BUILD_DIR/$ISO_NAME" of="$DEVICE" bs=4M status=progress conv=fsync
    sudo sync
    log_success "Flashing complete! You can now boot from USB."
}

# Main build pipeline
main() {
    echo -e "${CYAN}"
    cat << 'EOF'
    ╔═══════════════════════════════════════════════════════════╗
    ║                                                              ║
    ║    ██╗  ██╗ ██████╗ ██████╗ ██████╗  █████╗ ██████╗         ║
    ║    ██║  ██║██╔═══██╗██╔══██╗██╔══██╗██╔══██╗██╔══██╗        ║
    ║    ███████║██║   ██║██████╔╝██║  ██║███████║██║  ██║        ║
    ║    ██╔══██║██║   ██║██╔══██╗██║  ██║██╔══██║██║  ██║        ║
    ║    ██║  ██║╚██████╔╝██║  ██║██████╔╝██║  ██║██████╔╝        ║
    ║    ╚═╝  ╚═╝ ╚═════╝ ╚═╝  ╚═╝╚═════╝ ╚═╝  ╚═╝╚═════╝         ║
    ║                                                              ║
    ║    KuiOS 1.0.0 ISO Builder for vgmfw21m                     ║
    ║                                                              ║
    ╚═══════════════════════════════════════════════════════════╝
EOF
    echo -e "${NC}"

    mkdir -p "$BUILD_DIR"

    check_hardware
    install_nix
    configure_nix

    # Build all components
    build_kernel
    build_kui_pkg
    build_kuid
    build_kui_init
    build_iso
    verify_iso

    log_step "Build Complete!"
    log_success "KuiOS ${KUIOS_VERSION} ISO ready at: $BUILD_DIR/$ISO_NAME"
    log_info "Next steps:"
    log_info "  1. Test in QEMU: $0 --test"
    log_info "  2. Flash to USB: $0 --flash"
    log_info "  3. Boot on vgmfw21m laptop"

    # Offer optional steps
    test_qemu
    flash_usb
}

# Parse arguments
case "${1:-}" in
    --kernel) check_hardware; install_nix; configure_nix; build_kernel ;;
    --kui-pkg) check_hardware; install_nix; configure_nix; build_kui_pkg ;;
    --kuid) check_hardware; install_nix; configure_nix; build_kuid ;;
    --kui-init) check_hardware; install_nix; configure_nix; build_kui_init ;;
    --iso) check_hardware; install_nix; configure_nix; build_iso; verify_iso ;;
    --test) test_qemu ;;
    --flash) flash_usb ;;
    --verify) verify_iso ;;
    *) main ;;
esac