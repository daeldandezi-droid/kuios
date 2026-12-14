/* KuiOS pkgfs - Statistics and sysfs interface */

#include <linux/kobject.h>
#include <linux/sysfs.h>
#include <linux/seq_file.h>
#include <linux/slab.h>
#include "pkgfs.h"

#ifdef CONFIG_KUI_PKGFS_STATS

struct pkgfs_stats {
	atomic64_t	mounts_total;
	atomic64_t	mounts_active;
	atomic64_t	unmounts_total;
	atomic64_t	reads_total;
	atomic64_t	bytes_read;
	atomic64_t	cache_hits;
	atomic64_t	cache_misses;
	atomic64_t	cas_entries;
	atomic64_t	cas_bytes;
	atomic64_t	overlay_merges;
	atomic64_t	overlay_conflicts;
};

static struct kobject *pkgfs_kobj;
static struct pkgfs_sb_info *global_sbi;

void pkgfs_stats_inc_hits(struct pkgfs_sb_info *sbi)
{
	atomic64_inc(&sbi->stats.cache_hits);
}

void pkgfs_stats_inc_misses(struct pkgfs_sb_info *sbi)
{
	atomic64_inc(&sbi->stats.cache_misses);
}

static ssize_t pkgfs_stats_show(struct kobject *kobj,
				struct kobj_attribute *attr, char *buf)
{
	struct pkgfs_sb_info *sbi = global_sbi;
	if (!sbi)
		return -ENODEV;

	return sysfs_emit(buf,
		"mounts_total\t%lld\n"
		"mounts_active\t%lld\n"
		"unmounts_total\t%lld\n"
		"reads_total\t%lld\n"
		"bytes_read\t%lld\n"
		"cache_hits\t%lld\n"
		"cache_misses\t%lld\n"
		"cas_entries\t%lld\n"
		"cas_bytes\t%lld\n"
		"overlay_merges\t%lld\n"
		"overlay_conflicts\t%lld\n",
		atomic64_read(&sbi->stats.mounts_total),
		atomic64_read(&sbi->stats.mounts_active),
		atomic64_read(&sbi->stats.unmounts_total),
		atomic64_read(&sbi->stats.reads_total),
		atomic64_read(&sbi->stats.bytes_read),
		atomic64_read(&sbi->stats.cache_hits),
		atomic64_read(&sbi->stats.cache_misses),
		atomic64_read(&sbi->stats.cas_entries),
		atomic64_read(&sbi->stats.cas_bytes),
		atomic64_read(&sbi->stats.overlay_merges),
		atomic64_read(&sbi->stats.overlay_conflicts));
}

static struct kobj_attribute pkgfs_stats_attr =
	__ATTR_RO(stats);

static struct attribute *pkgfs_attrs[] = {
	&pkgfs_stats_attr.attr,
	NULL,
};

static struct attribute_group pkgfs_attr_group = {
	.attrs = pkgfs_attrs,
};

int pkgfs_stats_init(struct pkgfs_sb_info *sbi)
{
	memset(&sbi->stats, 0, sizeof(sbi->stats));
	global_sbi = sbi;

	pkgfs_kobj = kobject_create_and_add("pkgfs", kernel_kobj);
	if (!pkgfs_kobj)
		return -ENOMEM;

	return sysfs_create_group(pkgfs_kobj, &pkgfs_attr_group);
}

void pkgfs_stats_exit(void)
{
	if (pkgfs_kobj) {
		sysfs_remove_group(pkgfs_kobj, &pkgfs_attr_group);
		kobject_put(pkgfs_kobj);
		pkgfs_kobj = NULL;
	}
	global_sbi = NULL;
}

#else

void pkgfs_stats_inc_hits(struct pkgfs_sb_info *sbi) {}
void pkgfs_stats_inc_misses(struct pkgfs_sb_info *sbi) {}

int pkgfs_stats_init(struct pkgfs_sb_info *sbi) { return 0; }
void pkgfs_stats_exit(void) {}

#endif /* CONFIG_KUI_PKGFS_STATS */