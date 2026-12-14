// KuiOS Hardware Detection for vgmfw21m

#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <unistd.h>
#include <fcntl.h>
#include <dirent.h>
#include <sys/utsname.h>
#include <json-c/json.h>

#define VGMFW21M_DMI_PATH "/sys/class/dmi/id"

static void print_json(json_object *obj) {
    printf("%s\n", json_object_to_json_string_ext(obj, JSON_C_TO_STRING_PRETTY));
}

static json_object* detect_cpu() {
    json_object *cpu = json_object_new_object();
    FILE *f = fopen("/proc/cpuinfo", "r");
    if (!f) return cpu;

    char line[1024];
    int cpu_num = -1;
    while (fgets(line, sizeof(line), f)) {
        if (strncmp(line, "processor\t:", 11) == 0) {
            cpu_num++;
        } else if (strncmp(line, "model name\t:", 12) == 0 && cpu_num == 0) {
            char *val = strchr(line, ':') + 2;
            val[strcspn(val, "\n")] = 0;
            json_object_object_add(cpu, "model", json_object_new_string(val));
        } else if (strncmp(line, "cpu MHz\t:", 9) == 0 && cpu_num == 0) {
            char *val = strchr(line, ':') + 2;
            json_object_object_add(cpu, "max_mhz", json_object_new_double(atof(val)));
        } else if (strncmp(line, "cache size\t:", 12) == 0 && cpu_num == 0) {
            char *val = strchr(line, ':') + 2;
            val[strcspn(val, "\n")] = 0;
            json_object_object_add(cpu, "cache", json_object_new_string(val));
        }
    }
    fclose(f);

    json_object_object_add(cpu, "cores", json_object_new_int(cpu_num + 1));

    // Check for NPU
    json_object_object_add(cpu, "has_npu", json_object_new_boolean(
        access("/dev/intel-npu", F_OK) == 0 ||
        access("/dev/accel/accel0", F_OK) == 0
    ));

    return cpu;
}

static json_object* detect_gpu() {
    json_object *gpu = json_object_new_object();
    json_object *devices = json_object_new_array();

    DIR *d = opendir("/sys/class/drm");
    if (d) {
        struct dirent *ent;
        while ((ent = readdir(d))) {
            if (strncmp(ent->d_name, "card", 4) == 0) {
                char path[256];
                snprintf(path, sizeof(path), "/sys/class/drm/%s/device/vendor", ent->d_name);
                FILE *f = fopen(path, "r");
                if (f) {
                    char vendor[16];
                    fgets(vendor, sizeof(vendor), f);
                    fclose(f);

                    json_object *dev = json_object_new_object();
                    json_object_object_add(dev, "name", json_object_new_string(ent->d_name));
                    json_object_object_add(dev, "vendor_id", json_object_new_string(vendor));
                    json_object_array_add(devices, dev);
                }
            }
        }
        closedir(d);
    }

    json_object_object_add(gpu, "devices", devices);
    return gpu;
}

static json_object* detect_npu() {
    json_object *npu = json_object_new_object();
    json_object *devices = json_object_new_array();

    // Intel NPU
    if (access("/dev/intel-npu", F_OK) == 0) {
        json_object *dev = json_object_new_object();
        json_object_object_add(dev, "type", json_object_new_string("intel-npu"));
        json_object_object_add(dev, "path", json_object_new_string("/dev/intel-npu"));
        json_object_array_add(devices, dev);
    }

    // Accel (IDXD)
    DIR *d = opendir("/sys/class/accel");
    if (d) {
        struct dirent *ent;
        while ((ent = readdir(d))) {
            if (strncmp(ent->d_name, "accel", 5) == 0) {
                char path[256];
                snprintf(path, sizeof(path), "/sys/class/accel/%s/device/vendor", ent->d_name);
                FILE *f = fopen(path, "r");
                if (f) {
                    char vendor[16];
                    fgets(vendor, sizeof(vendor), f);
                    fclose(f);

                    json_object *dev = json_object_new_object();
                    json_object_object_add(dev, "type", json_object_new_string("idxd"));
                    json_object_object_add(dev, "name", json_object_new_string(ent->d_name));
                    json_object_object_add(dev, "vendor_id", json_object_new_string(vendor));
                    json_object_array_add(devices, dev);
                }
            }
        }
        closedir(d);
    }

    json_object_object_add(npu, "devices", devices);
    json_object_object_add(npu, "available", json_object_new_boolean(json_object_array_length(devices) > 0));
    return npu;
}

static json_object* detect_memory() {
    json_object *mem = json_object_new_object();
    FILE *f = fopen("/proc/meminfo", "r");
    if (!f) return mem;

    char line[1024];
    while (fgets(line, sizeof(line), f)) {
        if (strncmp(line, "MemTotal:", 9) == 0) {
            long kb = atol(line + 9);
            json_object_object_add(mem, "total_mb", json_object_new_int(kb / 1024));
        } else if (strncmp(line, "MemAvailable:", 13) == 0) {
            long kb = atol(line + 13);
            json_object_object_add(mem, "available_mb", json_object_new_int(kb / 1024));
        } else if (strncmp(line, "HugePages_Total:", 16) == 0) {
            long hp = atol(line + 16);
            json_object_object_add(mem, "hugepages_total", json_object_new_int(hp));
        } else if (strncmp(line, "Hugepagesize:", 13) == 0) {
            long hpsz = atol(line + 13);
            json_object_object_add(mem, "hugepage_size_kb", json_object_new_int(hpsz));
        }
    }
    fclose(f);

    // ZRAM
    json_object_object_add(mem, "zram_enabled", json_object_new_boolean(
        access("/sys/block/zram0", F_OK) == 0
    ));

    return mem;
}

static json_object* detect_storage() {
    json_object *storage = json_object_new_object();
    json_object *devices = json_object_new_array();

    DIR *d = opendir("/sys/block");
    if (d) {
        struct dirent *ent;
        while ((ent = readdir(d))) {
            if (strncmp(ent->d_name, "nvme", 4) == 0 || strncmp(ent->d_name, "sd", 2) == 0) {
                char path[256];
                json_object *dev = json_object_new_object();
                json_object_object_add(dev, "name", json_object_new_string(ent->d_name));

                snprintf(path, sizeof(path), "/sys/block/%s/size", ent->d_name);
                FILE *f = fopen(path, "r");
                if (f) {
                    unsigned long long sectors;
                    fscanf(f, "%llu", &sectors);
                    fclose(f);
                    json_object_object_add(dev, "size_gb", json_object_new_double(sectors * 512.0 / 1024 / 1024 / 1024));
                }

                snprintf(path, sizeof(path), "/sys/block/%s/device/model", ent->d_name);
                f = fopen(path, "r");
                if (f) {
                    char model[128];
                    fgets(model, sizeof(model), f);
                    model[strcspn(model, "\n")] = 0;
                    fclose(f);
                    json_object_object_add(dev, "model", json_object_new_string(model));
                }

                json_object_array_add(devices, dev);
            }
        }
        closedir(d);
    }

    json_object_object_add(storage, "devices", devices);
    return storage;
}

static json_object* detect_dmi() {
    json_object *dmi = json_object_new_object();
    const char *files[] = {
        "product_name", "product_version", "board_name", "board_version",
        "bios_vendor", "bios_version", "bios_date", "chassis_type"
    };

    for (int i = 0; i < 8; i++) {
        char path[256];
        snprintf(path, sizeof(path), "%s/%s", VGMFW21M_DMI_PATH, files[i]);
        FILE *f = fopen(path, "r");
        if (f) {
            char val[256];
            fgets(val, sizeof(val), f);
            val[strcspn(val, "\n")] = 0;
            fclose(f);
            json_object_object_add(dmi, files[i], json_object_new_string(val));
        }
    }
    return dmi;
}

int main() {
    json_object *root = json_object_new_object();

    json_object_object_add(root, "cpu", detect_cpu());
    json_object_object_add(root, "gpu", detect_gpu());
    json_object_object_add(root, "npu", detect_npu());
    json_object_object_add(root, "memory", detect_memory());
    json_object_object_add(root, "storage", detect_storage());
    json_object_object_add(root, "dmi", detect_dmi());

    // Kernel info
    struct utsname uts;
    uname(&uts);
    json_object *kernel = json_object_new_object();
    json_object_object_add(kernel, "release", json_object_new_string(uts.release));
    json_object_object_add(kernel, "version", json_object_new_string(uts.version));
    json_object_object_add(kernel, "machine", json_object_new_string(uts.machine));
    json_object_object_add(root, "kernel", kernel);

    print_json(root);
    json_object_put(root);

    return 0;
}