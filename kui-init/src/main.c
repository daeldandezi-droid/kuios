// KuiOS Init - Initramfs init for vgmfw21m
// Minimal init that mounts rootfs and switches to real init

#define _GNU_SOURCE
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <unistd.h>
#include <fcntl.h>
#include <sys/mount.h>
#include <sys/stat.h>
#include <sys/wait.h>
#include <sys/reboot.h>
#include <linux/reboot.h>
#include <errno.h>
#include <dirent.h>
#include <stdarg.h>

#define PKGFS_MOUNT "/mnt/kui/pkg"
#define ROOT_MOUNT "/sysroot"
#define OVERLAY_UPPER "/var/lib/kui/pkg/overlay-upper"
#define OVERLAY_WORK "/var/lib/kui/pkg/overlay-work"

static void log_info(const char *fmt, ...) {
    va_list ap;
    va_start(ap, fmt);
    printf("[kui-init] INFO: ");
    vprintf(fmt, ap);
    printf("\n");
    va_end(ap);
}

static void log_err(const char *fmt, ...) {
    va_list ap;
    va_start(ap, fmt);
    fprintf(stderr, "[kui-init] ERROR: ");
    vfprintf(stderr, fmt, ap);
    fprintf(stderr, "\n");
    va_end(ap);
}

static void log_warn(const char *fmt, ...) {
    va_list ap;
    va_start(ap, fmt);
    fprintf(stderr, "[kui-init] WARN: ");
    vfprintf(stderr, fmt, ap);
    fprintf(stderr, "\n");
    va_end(ap);
}

static int run_cmd(const char *cmd, char *const argv[]) {
    pid_t pid = fork();
    if (pid < 0) {
        log_err("fork failed: %s", strerror(errno));
        return -1;
    }
    if (pid == 0) {
        execvp(cmd, argv);
        _exit(127);
    }
    int status;
    waitpid(pid, &status, 0);
    return WEXITSTATUS(status);
}

static int mount_rootfs(const char *root_device) {
    log_info("Mounting root filesystem: %s", root_device);

    // Try F2FS first (default for KuiOS)
    if (mount(root_device, ROOT_MOUNT, "f2fs", MS_NOATIME | MS_NODEV, "compress=zstd") == 0) {
        log_info("Mounted F2FS root");
        return 0;
    }

    // Try ext4
    if (mount(root_device, ROOT_MOUNT, "ext4", MS_NOATIME | MS_NODEV, "") == 0) {
        log_info("Mounted ext4 root");
        return 0;
    }

    // Try btrfs
    if (mount(root_device, ROOT_MOUNT, "btrfs", MS_NOATIME | MS_NODEV, "compress=zstd") == 0) {
        log_info("Mounted btrfs root");
        return 0;
    }

    log_err("Failed to mount root filesystem");
    return -1;
}

static int setup_pkgfs() {
    log_info("Setting up pkgfs...");

    // Load pkgfs module
    if (run_cmd("/bin/modprobe", (char*[]){"modprobe", "pkgfs", NULL}) != 0) {
        log_warn("Failed to load pkgfs module");
    }

    // Create mount points
    mkdir(PKGFS_MOUNT, 0755);
    mkdir(OVERLAY_UPPER, 0755);
    mkdir(OVERLAY_WORK, 0755);

    // Mount pkgfs
    if (mount("pkgfs", PKGFS_MOUNT, "pkgfs", 0, "") != 0) {
        log_warn("pkgfs mount failed: %s", strerror(errno));
        return -1;
    }

    log_info("pkgfs mounted at %s", PKGFS_MOUNT);
    return 0;
}

static int setup_overlay() {
    log_info("Setting up overlay filesystem...");

    char opts[1024];
    snprintf(opts, sizeof(opts),
        "lowerdir=%s,upperdir=%s,workdir=%s,redirect_dir=on,metacopy=on",
        ROOT_MOUNT "/usr", OVERLAY_UPPER, OVERLAY_WORK);

    if (mount("overlay", ROOT_MOUNT "/usr", "overlay", 0, opts) != 0) {
        log_warn("Overlay mount failed: %s", strerror(errno));
        return -1;
    }

    log_info("Overlay mounted on /usr");
    return 0;
}

static int activate_packages() {
    log_info("Activating installed packages...");

    // Open pkgfs control
    int fd = open("/mnt/kui/pkg/.pkgfsctl", O_RDWR);
    if (fd < 0) {
        log_warn("pkgfs control not available");
        return 0;
    }

    // List packages and activate them
    // This would use the PKGFS_IOC_LIST and PKGFS_IOC_ACTIVATE ioctls
    // For now, just log
    log_info("Package activation via pkgfs ioctl (TODO)");

    close(fd);
    return 0;
}

static int switch_root_fs() {
    log_info("Switching root to %s", ROOT_MOUNT);

    // Move mounts
    const char *mounts[] = { "/dev", "/proc", "/sys", "/run", NULL };
    for (int i = 0; mounts[i]; i++) {
        char src[256], dst[256];
        snprintf(src, sizeof(src), "%s%s", ROOT_MOUNT, mounts[i]);
        snprintf(dst, sizeof(dst), "%s", mounts[i]);

        if (mount(src, dst, NULL, MS_MOVE, NULL) != 0) {
            log_warn("Failed to move %s: %s", mounts[i], strerror(errno));
        }
    }

    // Chdir to new root
    if (chdir(ROOT_MOUNT) != 0) {
        log_err("chdir failed: %s", strerror(errno));
        return -1;
    }

    // Pivot root
    if (syscall(__NR_pivot_root, ".", ".") != 0) {
        log_err("pivot_root failed: %s", strerror(errno));
        return -1;
    }

    // Exec real init
    char *init_argv[] = { "/usr/lib/kui/kui-init", NULL };
    char *init_envp[] = { "HOME=/root", "PATH=/usr/bin:/bin", NULL };

    execve("/usr/lib/kui/kui-init", init_argv, init_envp);
    log_err("execve failed: %s", strerror(errno));
    return -1;
}

static const char* get_kernel_param(const char *name) {
    static char value[256];
    FILE *f = fopen("/proc/cmdline", "r");
    if (!f) return NULL;

    char line[4096];
    if (fgets(line, sizeof(line), f)) {
        fclose(f);
        char *token = strtok(line, " ");
        while (token) {
            if (strncmp(token, name, strlen(name)) == 0 && token[strlen(name)] == '=') {
                strncpy(value, token + strlen(name) + 1, sizeof(value) - 1);
                value[sizeof(value) - 1] = '\0';
                return value;
            }
            token = strtok(NULL, " ");
        }
    } else {
        fclose(f);
    }
    return NULL;
}

int main(int argc, char *argv[]) {
    log_info("KuiOS Init v0.1.0 starting...");

    // Mount essential filesystems
    mount("proc", "/proc", "proc", 0, "");
    mount("sysfs", "/sys", "sysfs", 0, "");
    mount("devtmpfs", "/dev", "devtmpfs", 0, "mode=0755");
    mount("tmpfs", "/run", "tmpfs", 0, "mode=0755,size=10%");

    // Create basic directories
    mkdir("/dev/pts", 0755);
    mount("devpts", "/dev/pts", "devpts", 0, "gid=5,mode=0620");

    // Get root device from kernel cmdline
    const char *root_dev = get_kernel_param("kui.root");
    if (!root_dev) {
        root_dev = "/dev/nvme0n1p2";  // Default for vgmfw21m
        log_warn("No kui.root parameter, using default: %s", root_dev);
    }

    // Wait for device
    for (int i = 0; i < 30; i++) {
        if (access(root_dev, F_OK) == 0) break;
        sleep(1);
    }

    if (access(root_dev, F_OK) != 0) {
        log_err("Root device %s not found", root_dev);
        return 1;
    }

    // Create mount point
    mkdir(ROOT_MOUNT, 0755);

    // Mount rootfs
    if (mount_rootfs(root_dev) != 0) {
        return 1;
    }

    // Setup pkgfs
    setup_pkgfs();

    // Setup overlay for /usr
    setup_overlay();

    // Activate packages
    activate_packages();

    // Switch root
    if (switch_root_fs() != 0) {
        return 1;
    }

    return 0;
}