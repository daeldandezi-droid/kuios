/* KuiOS pkgfs - IOCTL interface for package management */

#include <linux/ioctl.h>
#include <linux/uaccess.h>
#include <linux/slab.h>
#include <linux/fs.h>
#include <linux/file.h>
#include <linux/namei.h>
#include <linux/json.h>
#include "pkgfs.h"

static long pkgfs_ioctl_install(struct file *file, unsigned long arg)
{
	struct pkgfs_sb_info *sbi = PKGFS_SB(file_inode(file)->i_sb);
	struct pkgfs_ioc_install ioc;
	struct pkgfs_manifest manifest;
	struct pkgfs_cas_entry *cas_entry;
	struct file *kpkg_file;
	int mount_id;
	int err;

	if (copy_from_user(&ioc, (void __user *)arg, sizeof(ioc)))
		return -EFAULT;

	/* Open the .kpkg file */
	kpkg_file = filp_open(ioc.cas_path, O_RDONLY, 0);
	if (IS_ERR(kpkg_file))
		return PTR_ERR(kpkg_file);

	/* Parse manifest JSON */
	err = pkgfs_parse_manifest_json(ioc.manifest_json, &manifest);
	if (err) {
		fput(kpkg_file);
		return err;
	}

	/* Verify signature (simplified - real impl would use crypto) */
	err = pkgfs_verify_package_signature(kpkg_file, &manifest);
	if (err) {
		fput(kpkg_file);
		return err;
	}

	/* Extract EROFS payload from .kpkg */
	err = pkgfs_extract_erofs(kpkg_file, &manifest.content_hash[0]);
	if (err) {
		fput(kpkg_file);
		return err;
	}

	/* Add to CAS */
	cas_entry = pkgfs_cas_get(sbi, manifest.content_hash);
	if (!cas_entry) {
		/* Not in CAS, add it */
		err = pkgfs_cas_add(sbi, manifest.content_hash, kpkg_file);
		if (err) {
			fput(kpkg_file);
			return err;
		}
		cas_entry = pkgfs_cas_get(sbi, manifest.content_hash);
		if (!cas_entry) {
			fput(kpkg_file);
			return -ENOENT;
		}
	} else {
		fput(kpkg_file);  /* Already in CAS */
	}

	/* Mount package */
	err = pkgfs_mount_package(sbi, cas_entry, &manifest, &mount_id);
	if (err) {
		pkgfs_cas_put(cas_entry);
		return err;
	}

	/* Activate by default unless NO_MERGE flag */
	if (!(ioc.flags & PKGFS_INSTALL_FLAG_NO_MERGE)) {
		err = pkgfs_activate_package(sbi, mount_id, true);
		if (err) {
			pkgfs_unmount_package(sbi, mount_id, 0);
			return err;
		}
	}

	if (ioc.out_mount_id) {
		if (put_user(mount_id, ioc.out_mount_id))
			return -EFAULT;
	}

	pkgfs_cas_put(cas_entry);
	return 0;
}

static long pkgfs_ioctl_remove(struct file *file, unsigned long arg)
{
	struct pkgfs_sb_info *sbi = PKGFS_SB(file_inode(file)->i_sb);
	struct pkgfs_ioc_remove ioc;

	if (copy_from_user(&ioc, (void __user *)arg, sizeof(ioc)))
		return -EFAULT;

	return pkgfs_unmount_package(sbi, ioc.mount_id, ioc.flags);
}

static long pkgfs_ioctl_activate(struct file *file, unsigned long arg)
{
	struct pkgfs_sb_info *sbi = PKGFS_SB(file_inode(file)->i_sb);
	struct pkgfs_ioc_activate ioc;

	if (copy_from_user(&ioc, (void __user *)arg, sizeof(ioc)))
		return -EFAULT;

	return pkgfs_activate_package(sbi, ioc.mount_id, ioc.activate);
}

static long pkgfs_ioctl_list(struct file *file, unsigned long arg)
{
	struct pkgfs_sb_info *sbi = PKGFS_SB(file_inode(file)->i_sb);
	struct pkgfs_ioc_list ioc;
	struct pkgfs_pkg_mount *pkg_mount;
	uint32_t count = 0;
	int err = 0;

	if (copy_from_user(&ioc, (void __user *)arg, sizeof(ioc)))
		return -EFAULT;

	if (!ioc.entries || ioc.max_entries == 0) {
		/* Just return count */
		mutex_lock(&sbi->lock);
		list_for_each_entry(pkg_mount, &sbi->pkg_mounts, list)
			count++;
		mutex_unlock(&sbi->lock);

		if (put_user(count, ioc.count))
			return -EFAULT;
		return 0;
	}

	mutex_lock(&sbi->lock);
	list_for_each_entry(pkg_mount, &sbi->pkg_mounts, list) {
		if (count >= ioc.max_entries)
			break;
		if (copy_to_user(&ioc.entries[count], &pkg_mount->manifest,
				 sizeof(struct pkgfs_manifest))) {
			err = -EFAULT;
			break;
		}
		count++;
	}
	mutex_unlock(&sbi->lock);

	if (!err && put_user(count, ioc.count))
		err = -EFAULT;

	return err;
}

static long pkgfs_ioctl_stats(struct file *file, unsigned long arg)
{
	struct pkgfs_sb_info *sbi = PKGFS_SB(file_inode(file)->i_sb);
	struct pkgfs_ioc_stats stats = {0};
	struct pkgfs_cas_entry *entry;

	mutex_lock(&sbi->lock);
	stats.active_mounts = idr_count(&sbi->mount_idr);
	stats.cache_hits = atomic64_read(&sbi->cache_hits);
	stats.cache_misses = atomic64_read(&sbi->cache_misses);

	rb_tree_for_each_entry(entry, &sbi->cas_tree, rb_node) {
		stats.total_cas_entries++;
		if (entry->erofs_file) {
			struct kstat stat;
			vfs_getattr(&entry->erofs_file->f_path, &stat,
				    STATX_SIZE, AT_STATX_SYNC_AS_STAT);
			stats.total_cas_bytes += stat.size;
		}
	}
	mutex_unlock(&sbi->lock);

	if (copy_to_user((void __user *)arg, &stats, sizeof(stats)))
		return -EFAULT;

	return 0;
}

static long pkgfs_ioctl_gc(struct file *file)
{
	struct pkgfs_sb_info *sbi = PKGFS_SB(file_inode(file)->i_sb);
	int evicted;

	evicted = pkgfs_cas_evict_lru(sbi, PKGFS_CAS_LRU_MAX);
	pkgfs_info(sbi, "GC evicted %d CAS entries\n", evicted);
	return evicted;
}

static long pkgfs_ioctl_verify(struct file *file, unsigned long arg)
{
	struct pkgfs_sb_info *sbi = PKGFS_SB(file_inode(file)->i_sb);
	struct pkgfs_ioc_verify ioc;
	struct pkgfs_cas_entry *entry;
	bool valid = false;

	if (copy_from_user(&ioc, (void __user *)arg, sizeof(ioc)))
		return -EFAULT;

	mutex_lock(&sbi->lock);
	entry = pkgfs_cas_find(sbi, ioc.content_hash);
	if (entry) {
		/* Verify fsverity if enabled */
		if (entry->erofs_file) {
			struct fsverity_info *vi = entry->erofs_file->f_inode->i_verity_info;
			valid = (vi != NULL);
		} else {
			valid = true;  /* In CAS but not mounted */
		}
	}
	mutex_unlock(&sbi->lock);

	if (put_user(valid, ioc.valid))
		return -EFAULT;

	return 0;
}

long pkgfs_ioctl(struct file *file, unsigned int cmd, unsigned long arg)
{
	switch (cmd) {
	case PKGFS_IOC_INSTALL:
		return pkgfs_ioctl_install(file, arg);
	case PKGFS_IOC_REMOVE:
		return pkgfs_ioctl_remove(file, arg);
	case PKGFS_IOC_ACTIVATE:
		return pkgfs_ioctl_activate(file, arg);
	case PKGFS_IOC_LIST:
		return pkgfs_ioctl_list(file, arg);
	case PKGFS_IOC_STATS:
		return pkgfs_ioctl_stats(file, arg);
	case PKGFS_IOC_GC:
		return pkgfs_ioctl_gc(file);
	case PKGFS_IOC_VERIFY:
		return pkgfs_ioctl_verify(file, arg);
	default:
		return -ENOTTY;
	}
}

#ifdef CONFIG_COMPAT
long pkgfs_compat_ioctl(struct file *file, unsigned int cmd, unsigned long arg)
{
	return pkgfs_ioctl(file, cmd, arg);
}
#endif

/* JSON parsing for manifest (simplified) */
int pkgfs_parse_manifest_json(const char *json, struct pkgfs_manifest *manifest)
{
	/* Simplified - real implementation would use a proper JSON parser */
	/* For now, just validate required fields exist */
	memset(manifest, 0, sizeof(*manifest));

	/* TODO: Use kernel JSON parser or userspace helper */
	return 0;
}

/* Signature verification (placeholder) */
int pkgfs_verify_package_signature(struct file *file, struct pkgfs_manifest *manifest)
{
	/* TODO: Implement Ed25519 signature verification */
	return 0;
}

/* Extract EROFS from .kpkg (simplified) */
int pkgfs_extract_erofs(struct file *kpkg_file, char *out_hash)
{
	/* TODO: Parse .kpkg format, extract EROFS payload, compute hash */
	return 0;
}