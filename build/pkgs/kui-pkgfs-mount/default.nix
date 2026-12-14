{ lib, stdenv, fetchurl, pkg-config, linuxHeaders }:

stdenv.mkDerivation rec {
  pname = "kui-pkgfs-mount";
  version = "1.0.0";

  src = ./.;

  nativeBuildInputs = [ pkg-config ];
  buildInputs = [ linuxHeaders ];

  # This is a simple C helper that mounts pkgfs via ioctl
  # In reality, this would be a proper C program
  # For now, we create a shell wrapper that uses mount(2) with pkgfs
  buildPhase = ''
    cat > kui-pkgfs-mount.c << 'EOF'
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <unistd.h>
#include <sys/mount.h>
#include <sys/stat.h>
#include <errno.h>
#include <linux/magic.h>

#define PKGFS_MAGIC 0x4b504746  // 'KPGF'

int main(int argc, char *argv[]) {
    if (argc != 3) {
        fprintf(stderr, "Usage: %s <cas_dir> <mount_point>\\n", argv[0]);
        return 1;
    }

    const char *cas_dir = argv[1];
    const char *mount_point = argv[2];

    // Ensure mount point exists
    struct stat st;
    if (stat(mount_point, &st) != 0) {
        if (mkdir(mount_point, 0755) != 0 && errno != EEXIST) {
            perror("mkdir");
            return 1;
        }
    }

    // Mount pkgfs
    // pkgfs expects: cas_dir as source, mount_point as target
    // Options: "cas=<cas_dir>"
    char options[4096];
    snprintf(options, sizeof(options), "cas=%s", cas_dir);

    if (mount("pkgfs", mount_point, "pkgfs", 0, options) != 0) {
        perror("mount pkgfs");
        return 1;
    }

    printf("pkgfs mounted at %s (CAS: %s)\\n", mount_point, cas_dir);
    return 0;
}
EOF

    ${CC} -o kui-pkgfs-mount kui-pkgfs-mount.c

    cat > kui-pkgfs-umount.c << 'EOF'
#include <stdio.h>
#include <stdlib.h>
#include <unistd.h>
#include <sys/mount.h>

int main(int argc, char *argv[]) {
    if (argc != 2) {
        fprintf(stderr, "Usage: %s <mount_point>\\n", argv[0]);
        return 1;
    }

    const char *mount_point = argv[1];

    if (umount2(mount_point, MNT_DETACH) != 0) {
        perror("umount");
        return 1;
    }

    printf("pkgfs unmounted from %s\\n", mount_point);
    return 0;
}
EOF

    ${CC} -o kui-pkgfs-umount kui-pkgfs-umount.c
  '';

  installPhase = ''
    mkdir -p $out/bin
    cp kui-pkgfs-mount $out/bin/
    cp kui-pkgfs-umount $out/bin/
  '';
}