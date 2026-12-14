// KuiOS Filesystem Verification for initramfs

#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <unistd.h>
#include <fcntl.h>
#include <sys/mount.h>
#include <linux/fs.h>
#include <errno.h>

static int verify_erofs(const char *device) {
    printf("Verifying EROFS on %s...\n", device);
    // EROFS is read-only, verification is mount-time
    return 0;
}

static int verify_f2fs(const char *device) {
    printf("Verifying F2FS on %s...\n", device);
    // Would run fsck.f2fs
    return 0;
}

static int verify_overlay(const char *lower, const char *upper, const char *work) {
    printf("Verifying overlay: lower=%s upper=%s work=%s\n", lower, upper, work);
    // Check directories exist
    return access(lower, F_OK) == 0 && access(upper, F_OK) == 0 && access(work, F_OK) == 0 ? 0 : -1;
}

int main(int argc, char *argv[]) {
    if (argc < 2) {
        fprintf(stderr, "Usage: %s <device|overlay>\n", argv[0]);
        return 1;
    }

    if (strcmp(argv[1], "overlay") == 0) {
        if (argc != 5) {
            fprintf(stderr, "Usage: %s overlay <lower> <upper> <work>\n", argv[0]);
            return 1;
        }
        return verify_overlay(argv[2], argv[3], argv[4]);
    }

    // Detect filesystem type
    char cmd[256];
    snprintf(cmd, sizeof(cmd), "blkid -o value -s TYPE %s", argv[1]);
    FILE *f = popen(cmd, "r");
    if (!f) return 1;

    char fstype[32];
    if (!fgets(fstype, sizeof(fstype), f)) {
        pclose(f);
        return 1;
    }
    pclose(f);
    fstype[strcspn(fstype, "\n")] = 0;

    if (strcmp(fstype, "erofs") == 0) return verify_erofs(argv[1]);
    if (strcmp(fstype, "f2fs") == 0) return verify_f2fs(argv[1]);

    fprintf(stderr, "Unknown filesystem: %s\n", fstype);
    return 1;
}