/* KuiOS pkgfs - Package Filesystem
 *
 * Copyright (C) 2026 KuiOS Project
 * Licensed under GPL-2.0-only
 */

#ifndef _KUI_PKGFS_H_
#define _KUI_PKGFS_H_

#include <linux/fs.h>
#include <linux/mutex.h>
#include <linux/rbtree.h>
#include <linux/refcount.h>
#include <linux/list.h>
#include <linux/idr.h>
#include <linux/workqueue.h>
#include <linux/fsverity.h>

#define PKGFS_MAGIC		0x4B554950	/* "KUIP" */
#define PKGFS_MAX_NAMELEN	256
#define PKGFS_CAS_PATH		"/var/lib/kui/pkg/cas"
#define PKGFS_MOUNT_ROOT	"/mnt/kui/pkg"
#define PKGFS_MERGE_ROOT	"/usr"
#define PKGFS_OVERLAY_WORKDIR	"/var/lib/kui/pkg/overlay-work"
#define PKGFS_OVERLAY_UPPERDIR	"/var/lib/kui/pkg/overlay-upper"

/* Package manifest (stored in CAS alongside EROFS image) */
struct pkgfs_manifest {
	char		name[PKGFS_MAX_NAMELEN];
	char		version[64];
	char		arch[32];
	char		content_hash[65];	/* sha256 hex */
	uint64_t	installed_size;
	uint64_t	download_size;
	time64_t	installed_at;
	uint32_t	flags;
#define PKGFS_MANIFEST_FLAG_ACTIVE	(1 << 0)
#define PKGFS_MANIFEST_FLAG_MODEL	(1 << 1)	/* Contains AI model */
#define PKGFS_MANIFEST_FLAG_SYSTEM	(1 << 2)	/* Base system package */
};

/* Content-addressable store entry */
struct pkgfs_cas_entry {
	struct rb_node		rb_node;		/* keyed by content_hash */
	char			content_hash[65];	/* sha256 of EROFS image */
	refcount_t		refcount;		/* number of packages using this */
	struct file		*erofs_file;		/* backing file (pinned) */
	struct super_block	*erofs_sb;		/* EROFS superblock if mounted */
	struct list_head	lru_list;		/* for eviction */
	atomic_t		active_mounts;		/* currently mounted count */
};

/* Per-package mount instance */
struct pkgfs_pkg_mount {
	struct pkgfs_sb_info	*sbi;
	struct pkgfs_manifest	manifest;
	struct pkgfs_cas_entry	*cas_entry;
	struct dentry		*mount_point;		/* /mnt/kui/pkg/name@ver */
	struct vfsmount		*vfsmount;		/* EROFS mount */
	struct list_head	list;			/* on sbi->pkg_mounts */
	struct rcu_head		rcu;
};

/* pkgfs superblock info */
struct pkgfs_sb_info {
	struct super_block	*sb;
	struct mutex		lock;			/* protects all below */
	struct rb_root		cas_tree;		/* CAS entries by hash */
	struct list_head	cas_lru;		/* LRU for eviction */
	struct list_head	pkg_mounts;		/* active package mounts */
	struct idr		mount_idr;		/* mount ID -> pkg_mount */
	atomic64_t		total_refs;
	atomic64_t		cache_hits;
	atomic64_t		cache_misses;

	/* Merge/overlay management */
	struct dentry		*merge_root;		/* /usr merge point */
	struct vfsmount		*overlay_mnt;		/* overlayfs mount */
	char			*upper_dir;		/* overlay upper dir */
	char			*work_dir;		/* overlay work dir */
	bool			overlay_active;

	/* Stats */
#ifdef CONFIG_KUI_PKGFS_STATS
	struct pkgfs_stats	stats;
#endif
};

/* Inode private data */
struct pkgfs_inode_info {
	struct inode		vfs_inode;
	struct pkgfs_pkg_mount	*pkg_mount;
	union {
		struct {
			loff_t	erofs_offset;
			u64	erofs_inode_num;
		} erofs;
		struct {
			char	*target;	/* for symlinks in merge view */
		} merge;
	};
};

/* File private data */
struct pkgfs_file_info {
	struct pkgfs_pkg_mount	*pkg_mount;
	bool			is_merge_view;
	struct file		*erofs_file;	/* underlying EROFS file */
};

/* IOCTL interface */
#define PKGFS_IOC_MAGIC		'K'

#define PKGFS_IOC_INSTALL	_IOW(PKGFS_IOC_MAGIC, 1, struct pkgfs_ioc_install)
#define PKGFS_IOC_REMOVE	_IOW(PKGFS_IOC_MAGIC, 2, struct pkgfs_ioc_remove)
#define PKGFS_IOC_ACTIVATE	_IOW(PKGFS_IOC_MAGIC, 3, struct pkgfs_ioc_activate)
#define PKGFS_IOC_LIST		_IOR(PKGFS_IOC_MAGIC, 4, struct pkgfs_ioc_list)
#define PKGFS_IOC_STATS		_IOR(PKGFS_IOC_MAGIC, 5, struct pkgfs_ioc_stats)
#define PKGFS_IOC_GC		_IO(PKGFS_IOC_MAGIC, 6)
#define PKGFS_IOC_VERIFY	_IOW(PKGFS_IOC_MAGIC, 7, struct pkgfs_ioc_verify)

struct pkgfs_ioc_install {
	char		cas_path[PATH_MAX];	/* path to .kpkg or EROFS image */
	char		manifest_json[4096];	/* manifest as JSON */
	uint64_t	flags;
#define PKGFS_INSTALL_FLAG_REPLACE	(1 << 0)
#define PKGFS_INSTALL_FLAG_NO_MERGE	(1 << 1)
	int		__user *out_mount_id;
};

struct pkgfs_ioc_remove {
	int		mount_id;
	uint64_t	flags;
#define PKGFS_REMOVE_FLAG_FORCE		(1 << 0)
#define PKGFS_REMOVE_FLAG_KEEP_CAS	(1 << 1)
};

struct pkgfs_ioc_activate {
	int		mount_id;
	bool		activate;
};

struct pkgfs_ioc_list {
	uint32_t	max_entries;
	uint32_t	__user *count;
	struct pkgfs_manifest __user *entries;
};

struct pkgfs_ioc_stats {
	uint64_t	total_cas_entries;
	uint64_t	total_cas_bytes;
	uint64_t	active_mounts;
	uint64_t	cache_hits;
	uint64_t	cache_misses;
	uint64_t	merge_files;
	uint64_t	merge_dirs;
};

struct pkgfs_ioc_verify {
	char		content_hash[65];
	bool		__user *valid;
};

/* Function declarations */
extern int pkgfs_init_cas(struct pkgfs_sb_info *sbi);
extern void pkgfs_exit_cas(struct pkgfs_sb_info *sbi);
extern struct pkgfs_cas_entry *pkgfs_cas_get(struct pkgfs_sb_info *sbi, const char *hash);
extern void pkgfs_cas_put(struct pkgfs_cas_entry *entry);
extern int pkgfs_cas_add(struct pkgfs_sb_info *sbi, const char *hash, struct file *file);
extern int pkgfs_cas_evict_lru(struct pkgfs_sb_info *sbi, unsigned int count);

extern int pkgfs_mount_package(struct pkgfs_sb_info *sbi, struct pkgfs_cas_entry *cas,
			       const struct pkgfs_manifest *manifest, int *out_mount_id);
extern int pkgfs_unmount_package(struct pkgfs_sb_info *sbi, int mount_id, uint64_t flags);
extern int pkgfs_activate_package(struct pkgfs_sb_info *sbi, int mount_id, bool activate);

extern int pkgfs_setup_overlay(struct pkgfs_sb_info *sbi);
extern void pkgfs_teardown_overlay(struct pkgfs_sb_info *sbi);
extern int pkgfs_rebuild_merge_view(struct pkgfs_sb_info *sbi);

#ifdef CONFIG_KUI_PKGFS_STATS
extern void pkgfs_stats_inc_hits(struct pkgfs_sb_info *sbi);
extern void pkgfs_stats_inc_misses(struct pkgfs_sb_info *sbi);
#else
static inline void pkgfs_stats_inc_hits(struct pkgfs_sb_info *sbi) {}
static inline void pkgfs_stats_inc_misses(struct pkgfs_sb_info *sbi) {}
#endif

/* Debug macros */
#ifdef CONFIG_KUI_PKGFS_DEBUG
#define pkgfs_dbg(sbi, fmt, ...) \
	pr_debug("pkgfs: " fmt, ##__VA_ARGS__)
#else
#define pkgfs_dbg(sbi, fmt, ...) \
	do { } while (0)
#endif

#define pkgfs_err(sbi, fmt, ...) \
	pr_err("pkgfs: " fmt, ##__VA_ARGS__)
#define pkgfs_warn(sbi, fmt, ...) \
	pr_warn("pkgfs: " fmt, ##__VA_ARGS__)
#define pkgfs_info(sbi, fmt, ...) \
	pr_info("pkgfs: " fmt, ##__VA_ARGS__)

/* Inode helpers */
static inline struct pkgfs_inode_info *PKGFS_I(struct inode *inode)
{
	return container_of(inode, struct pkgfs_inode_info, vfs_inode);
}

static inline struct pkgfs_file_info *PKGFS_F(struct file *file)
{
	return file->private_data;
}

static inline struct pkgfs_sb_info *PKGFS_SB(struct super_block *sb)
{
	return sb->s_fs_info;
}

#endif /* _KUI_PKGFS_H_ */