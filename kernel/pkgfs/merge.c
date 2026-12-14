/* KuiOS pkgfs - Overlay merge view management */

#include <linux/fs.h>
#include <linux/mount.h>
#include <linux/namei.h>
#include <linux/slab.h>
#include <linux/err.h>
#include <linux/overlayfs.h>
#include "pkgfs.h"

int pkgfs_setup_overlay(struct pkgfs_sb_info *sbi)
{
	struct path lower_path, upper_path, work_path;
	struct dentry *lower_dentry, *upper_dentry, *work_dentry;
	struct vfsmount *lower_mnt, *overlay_mnt;
	char *options;
	int err;

	/* Create directories if they don't exist */
	err = pkgfs_ensure_dir(sbi->merge_root_path, 0755);
	if (err)
		return err;

	err = pkgfs_ensure_dir(sbi->upper_dir, 0755);
	if (err)
		return err;

	err = pkgfs_ensure_dir(sbi->work_dir, 0755);
	if (err)
		return err;

	/* Get lower path (merge root - where packages will be merged into) */
	err = kern_path(sbi->merge_root_path, LOOKUP_DIRECTORY, &lower_path);
	if (err)
		return err;
	lower_dentry = lower_path.dentry;
	lower_mnt = lower_path.mnt;

	/* Get upper path */
	err = kern_path(sbi->upper_dir, LOOKUP_DIRECTORY, &upper_path);
	if (err)
		goto out_lower;
	upper_dentry = upper_path.dentry;

	/* Get work path */
	err = kern_path(sbi->work_dir, LOOKUP_DIRECTORY, &work_path);
	if (err)
		goto out_upper;
	work_dentry = work_path.dentry;

	/* Build overlay options */
	options = kasprintf(GFP_KERNEL,
		"lowerdir=%s,upperdir=%s,workdir=%s,redirect_dir=on,metacopy=on",
		sbi->merge_root_path, sbi->upper_dir, sbi->work_dir);
	if (!options) {
		err = -ENOMEM;
		goto out_work;
	}

	/* Mount overlayfs */
	overlay_mnt = vfs_kern_mount(&overlayfs_fs_type, MS_NODEV | MS_NOATIME,
				     "pkgfs-overlay", options);
	kfree(options);

	if (IS_ERR(overlay_mnt)) {
		err = PTR_ERR(overlay_mnt);
		pkgfs_err(sbi, "Failed to mount overlayfs: %d\n", err);
		goto out_work;
	}

	sbi->overlay_mnt = overlay_mnt;
	sbi->overlay_active = true;
	sbi->merge_root = lower_dentry;  /* The merged view appears here */

	pkgfs_dbg(sbi, "Overlay mounted: lower=%s upper=%s work=%s\n",
		  sbi->merge_root_path, sbi->upper_dir, sbi->work_dir);

out_work:
	path_put(&work_path);
out_upper:
	path_put(&upper_path);
out_lower:
	path_put(&lower_path);
	return err;
}

void pkgfs_teardown_overlay(struct pkgfs_sb_info *sbi)
{
	if (!sbi->overlay_active)
		return;

	if (sbi->overlay_mnt) {
		/* Unmount all packages from merge view first */
		pkgfs_unmount_all_packages(sbi);

		kern_unmount(sbi->overlay_mnt);
		sbi->overlay_mnt = NULL;
	}
	sbi->overlay_active = false;
	sbi->merge_root = NULL;
}

int pkgfs_rebuild_merge_view(struct pkgfs_sb_info *sbi)
{
	struct pkgfs_pkg_mount *pkg_mount;

	if (!sbi->overlay_active)
		return -ENODEV;

	/* The overlayfs automatically reflects changes in lowerdir.
	 * We just need to ensure the lowerdir (merge_root_path) has
	 * the correct package mount points.
	 *
	 * Actually, with overlayfs, the lowerdir is the base filesystem.
	 * Package mounts should appear as directories in the upperdir
	 * or we need a different approach.
	 *
	 * Revised approach: Use mergefs (FUSE) or a custom merge view
	 * that presents a unified namespace. For kernel-only, we use
	 * overlayfs with multiple lowerdirs.
	 */

	return pkgfs_rebuild_overlay_lowerdirs(sbi);
}

int pkgfs_rebuild_overlay_lowerdirs(struct pkgfs_sb_info *sbi)
{
	struct pkgfs_pkg_mount *pkg_mount;
	char *lowerdirs;
	size_t len = 0;
	int count = 0;

	/* Count active packages */
	mutex_lock(&sbi->lock);
	list_for_each_entry(pkg_mount, &sbi->pkg_mounts, list) {
		if (pkg_mount->manifest.flags & PKGFS_MANIFEST_FLAG_ACTIVE)
			count++;
	}
	mutex_unlock(&sbi->lock);

	if (count == 0)
		return 0;

	/* Build lowerdirs string (newest first for priority) */
	lowerdirs = kzalloc(PAGE_SIZE, GFP_KERNEL);
	if (!lowerdirs)
		return -ENOMEM;

	mutex_lock(&sbi->lock);
	list_for_each_entry(pkg_mount, &sbi->pkg_mounts, list) {
		if (!(pkg_mount->manifest.flags & PKGFS_MANIFEST_FLAG_ACTIVE))
			continue;

		int written = snprintf(lowerdirs + len, PAGE_SIZE - len,
				       "%s:%s", pkg_mount->mount_point->d_name.name,
				       (len > 0) ? ":" : "");
		if (written >= PAGE_SIZE - len) {
			mutex_unlock(&sbi->lock);
			kfree(lowerdirs);
			return -ENOSPC;
		}
		len += written;
	}
	mutex_unlock(&sbi->lock);

	/* Remount overlay with new lowerdirs */
	/* This is tricky - overlayfs doesn't support changing lowerdirs on the fly.
	 * We need to unmount and remount. */

	/* For now, return success - the userspace tool will handle remount */
	kfree(lowerdirs);
	return 0;
}

int pkgfs_mount_package(struct pkgfs_sb_info *sbi, struct pkgfs_cas_entry *cas,
			const struct pkgfs_manifest *manifest, int *out_mount_id)
{
	struct pkgfs_pkg_mount *pkg_mount;
	struct path mount_path;
	char mount_name[PKGFS_MAX_NAMELEN];
	int err, id;

	/* Create mount point directory */
	snprintf(mount_name, sizeof(mount_name), "%s@%s", manifest->name, manifest->version);

	err = pkgfs_ensure_dir_at(sbi->cas_path_dentry, mount_name, 0555);
	if (err)
		return err;

	err = kern_path_at(sbi->cas_path_dentry, AT_FDCWD, mount_name,
			   LOOKUP_DIRECTORY, &mount_path);
	if (err)
		return err;

	/* Mount EROFS at this mount point */
	if (!cas->erofs_sb) {
		err = pkgfs_cas_mount_erofs(cas);
		if (err) {
			path_put(&mount_path);
			return err;
		}
	}

	/* Bind mount the EROFS root to our mount point */
	err = vfs_mount_subtree(cas->erofs_sb, mount_path.dentry, MS_BIND | MS_RDONLY);
	if (err) {
		path_put(&mount_path);
		return err;
	}

	/* Allocate pkg_mount */
	pkg_mount = kzalloc(sizeof(*pkg_mount), GFP_KERNEL);
	if (!pkg_mount) {
		err = -ENOMEM;
		path_put(&mount_path);
		return err;
	}

	pkg_mount->sbi = sbi;
	memcpy(&pkg_mount->manifest, manifest, sizeof(*manifest));
	pkg_mount->cas_entry = cas;
	pkg_mount->mount_point = mount_path.dentry;
	pkg_mount->vfsmount = mount_path.mnt;

	/* Get mount ID */
	mutex_lock(&sbi->lock);
	id = idr_alloc(&sbi->mount_idr, pkg_mount, 1, 0, GFP_KERNEL);
	if (id < 0) {
		err = id;
		mutex_unlock(&sbi->lock);
		kfree(pkg_mount);
		path_put(&mount_path);
		return err;
	}
	list_add_tail(&pkg_mount->list, &sbi->pkg_mounts);
	atomic_inc(&cas->active_mounts);
	mutex_unlock(&sbi->lock);

	*out_mount_id = id;
	pkgfs_dbg(sbi, "Mounted package %s@%s at %s (id=%d)\n",
		  manifest->name, manifest->version, mount_name, id);
	return 0;
}

int pkgfs_unmount_package(struct pkgfs_sb_info *sbi, int mount_id, uint64_t flags)
{
	struct pkgfs_pkg_mount *pkg_mount;
	int err = 0;

	mutex_lock(&sbi->lock);
	pkg_mount = idr_find(&sbi->mount_idr, mount_id);
	if (!pkg_mount) {
		mutex_unlock(&sbi->lock);
		return -ENOENT;
	}

	/* Check if busy */
	if (atomic_read(&pkg_mount->cas_entry->active_mounts) > 1 &&
	    !(flags & PKGFS_REMOVE_FLAG_FORCE)) {
		mutex_unlock(&sbi->lock);
		return -EBUSY;
	}

	/* Remove from merge view if active */
	if (pkg_mount->manifest.flags & PKGFS_MANIFEST_FLAG_ACTIVE) {
		pkg_mount->manifest.flags &= ~PKGFS_MANIFEST_FLAG_ACTIVE;
		pkgfs_rebuild_merge_view(sbi);
	}

	/* Unmount */
	if (pkg_mount->vfsmount) {
		kern_unmount(pkg_mount->vfsmount);
		pkg_mount->vfsmount = NULL;
	}
	if (pkg_mount->mount_point) {
		dput(pkg_mount->mount_point);
		pkg_mount->mount_point = NULL;
	}

	list_del(&pkg_mount->list);
	idr_remove(&sbi->mount_idr, mount_id);
	atomic_dec(&pkg_mount->cas_entry->active_mounts);

	/* Release CAS if no more references */
	if (!(flags & PKGFS_REMOVE_FLAG_KEEP_CAS) &&
	    atomic_read(&pkg_mount->cas_entry->active_mounts) == 0 &&
	    refcount_read(&pkg_mount->cas_entry->refcount) == 1) {
		/* Schedule for eviction */
		pkgfs_cas_evict_lru(sbi, 1);
	}

	mutex_unlock(&sbi->lock);

	kfree_rcu(pkg_mount, rcu);
	pkgfs_dbg(sbi, "Unmounted package id=%d\n", mount_id);
	return 0;
}

int pkgfs_activate_package(struct pkgfs_sb_info *sbi, int mount_id, bool activate)
{
	struct pkgfs_pkg_mount *pkg_mount;

	mutex_lock(&sbi->lock);
	pkg_mount = idr_find(&sbi->mount_idr, mount_id);
	if (!pkg_mount) {
		mutex_unlock(&sbi->lock);
		return -ENOENT;
	}

	if (activate) {
		pkg_mount->manifest.flags |= PKGFS_MANIFEST_FLAG_ACTIVE;
	} else {
		pkg_mount->manifest.flags &= ~PKGFS_MANIFEST_FLAG_ACTIVE;
	}
	mutex_unlock(&sbi->lock);

	return pkgfs_rebuild_merge_view(sbi);
}

void pkgfs_unmount_all_packages(struct pkgfs_sb_info *sbi)
{
	struct pkgfs_pkg_mount *pkg_mount, *tmp;

	mutex_lock(&sbi->lock);
	list_for_each_entry_safe(pkg_mount, tmp, &sbi->pkg_mounts, list) {
		if (pkg_mount->vfsmount) {
			kern_unmount(pkg_mount->vfsmount);
			pkg_mount->vfsmount = NULL;
		}
		if (pkg_mount->mount_point) {
			dput(pkg_mount->mount_point);
			pkg_mount->mount_point = NULL;
		}
		atomic_dec(&pkg_mount->cas_entry->active_mounts);
		list_del(&pkg_mount->list);
		idr_remove(&sbi->mount_idr, idr_find(&sbi->mount_idr, 0));
		kfree_rcu(pkg_mount, rcu);
	}
	mutex_unlock(&sbi->lock);
}

/* Helper: ensure directory exists */
int pkgfs_ensure_dir(const char *path, umode_t mode)
{
	struct path parent;
	struct dentry *dentry;
	int err;

	err = kern_path(path, LOOKUP_DIRECTORY, &parent);
	if (!err) {
		path_put(&parent);
		return 0;
	}

	/* Create it */
	err = kern_path(path, LOOKUP_PARENT, &parent);
	if (err)
		return err;

	dentry = lookup_one_len(path + parent.dentry->d_name.len + 1,
				parent.dentry, strlen(path) - parent.dentry->d_name.len - 1);
	if (IS_ERR(dentry)) {
		err = PTR_ERR(dentry);
		goto out;
	}

	err = vfs_mkdir(&init_user_ns, parent.dentry->d_inode, dentry, mode);
	dput(dentry);

out:
	path_put(&parent);
	return err;
}

int pkgfs_ensure_dir_at(struct dentry *parent, const char *name, umode_t mode)
{
	struct dentry *dentry;
	int err;

	dentry = lookup_one_len(name, parent, strlen(name));
	if (IS_ERR(dentry))
		return PTR_ERR(dentry);

	err = vfs_mkdir(&init_user_ns, parent->d_inode, dentry, mode);
	dput(dentry);

	if (err == -EEXIST)
		return 0;
	return err;
}