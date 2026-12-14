/* KuiOS pkgfs - Inode operations */

#include <linux/fs.h>
#include <linux/slab.h>
#include <linux/uaccess.h>
#include <linux/namei.h>
#include "pkgfs.h"

static struct kmem_cache *pkgfs_inode_cachep;

struct inode *pkgfs_alloc_inode(struct super_block *sb)
{
	struct pkgfs_inode_info *info;

	info = kmem_cache_alloc(pkgfs_inode_cachep, GFP_KERNEL);
	if (!info)
		return NULL;

	info->pkg_mount = NULL;
	memset(&info->erofs, 0, sizeof(info->erofs));
	memset(&info->merge, 0, sizeof(info->merge));

	return &info->vfs_inode;
}

void pkgfs_free_inode(struct inode *inode)
{
	struct pkgfs_inode_info *info = PKGFS_I(inode);

	if (info->merge.target)
		kfree(info->merge.target);

	kmem_cache_free(pkgfs_inode_cachep, info);
}

void pkgfs_destroy_inode(struct inode *inode)
{
	/* Called when inode is evicted from cache */
}

static int pkgfs_init_inode_cache(void)
{
	pkgfs_inode_cachep = kmem_cache_create("pkgfs_inode",
					       sizeof(struct pkgfs_inode_info),
					       0, SLAB_RECLAIM_ACCOUNT | SLAB_MEM_SPREAD,
					       NULL);
	return pkgfs_inode_cachep ? 0 : -ENOMEM;
}

static void pkgfs_destroy_inode_cache(void)
{
	kmem_cache_destroy(pkgfs_inode_cachep);
}

/* Inode operations for package mount points */
const struct inode_operations pkgfs_pkg_iops = {
	.lookup		= simple_lookup,
	.getattr	= simple_getattr,
	.setattr	= simple_setattr,
};

/* Inode operations for merge view (overlay) */
const struct inode_operations pkgfs_merge_iops = {
	.lookup		= simple_lookup,
	.getattr	= simple_getattr,
	.setattr	= simple_setattr,
	.readlink	= generic_readlink,
	.get_link	= simple_get_link,
};

/* File operations for package files (read-only) */
static int pkgfs_file_open(struct inode *inode, struct file *file)
{
	struct pkgfs_inode_info *info = PKGFS_I(inode);
	struct pkgfs_file_info *fi;

	if (!info->pkg_mount)
		return -EINVAL;

	fi = kmalloc(sizeof(*fi), GFP_KERNEL);
	if (!fi)
		return -ENOMEM;

	fi->pkg_mount = info->pkg_mount;
	fi->is_merge_view = false;

	/* Open underlying EROFS file */
	if (info->pkg_mount->cas_entry && info->pkg_mount->cas_entry->erofs_sb) {
		struct path path = {
			.mnt = info->pkg_mount->cas_entry->erofs_sb->s_root->d_parent,
			.dentry = info->pkg_mount->cas_entry->erofs_sb->s_root,
		};
		fi->erofs_file = dentry_open(&path, O_RDONLY, current_cred());
		if (IS_ERR(fi->erofs_file)) {
			kfree(fi);
			return PTR_ERR(fi->erofs_file);
		}
	}

	file->private_data = fi;
	return 0;
}

static int pkgfs_file_release(struct inode *inode, struct file *file)
{
	struct pkgfs_file_info *fi = PKGFS_F(file);

	if (fi->erofs_file)
		fput(fi->erofs_file);
	kfree(fi);
	return 0;
}

static ssize_t pkgfs_file_read(struct file *file, char __user *buf, size_t count, loff_t *ppos)
{
	struct pkgfs_file_info *fi = PKGFS_F(file);

	if (!fi->erofs_file)
		return -EINVAL;

	return vfs_read(fi->erofs_file, buf, count, ppos);
}

static loff_t pkgfs_file_llseek(struct file *file, loff_t offset, int whence)
{
	struct pkgfs_file_info *fi = PKGFS_F(file);

	if (!fi->erofs_file)
		return -EINVAL;

	return vfs_llseek(fi->erofs_file, offset, whence);
}

static int pkgfs_file_mmap(struct file *file, struct vm_area_struct *vma)
{
	struct pkgfs_file_info *fi = PKGFS_F(file);

	if (!fi->erofs_file)
		return -EINVAL;

	if (!(vma->vm_flags & VM_READ))
		return -EACCES;

	vma->vm_flags |= VM_DONTEXPAND | VM_DONTDUMP;
	return fi->erofs_file->f_op->mmap(fi->erofs_file, vma);
}

const struct file_operations pkgfs_file_fops = {
	.open		= pkgfs_file_open,
	.release	= pkgfs_file_release,
	.read		= pkgfs_file_read,
	.llseek		= pkgfs_file_llseek,
	.mmap		= pkgfs_file_mmap,
};

/* Directory operations */
static int pkgfs_dir_open(struct inode *inode, struct file *file)
{
	return dcache_dir_open(inode, file);
}

static int pkgfs_dir_release(struct inode *inode, struct file *file)
{
	return dcache_dir_close(inode, file);
}

static loff_t pkgfs_dir_llseek(struct file *file, loff_t offset, int whence)
{
	return dcache_dir_lseek(file, offset, whence);
}

static int pkgfs_dir_iterate(struct file *file, struct dir_context *ctx)
{
	struct inode *inode = file_inode(file);
	struct pkgfs_inode_info *info = PKGFS_I(inode);

	if (info->pkg_mount && info->pkg_mount->cas_entry &&
	    info->pkg_mount->cas_entry->erofs_sb) {
		/* Iterate underlying EROFS directory */
		struct file *erofs_dir = dentry_open(
			&(struct path){
				.mnt = info->pkg_mount->cas_entry->erofs_sb->s_root->d_parent,
				.dentry = info->pkg_mount->cas_entry->erofs_sb->s_root,
			}, O_RDONLY | O_DIRECTORY, current_cred());

		if (!IS_ERR(erofs_dir)) {
			int ret = iterate_dir(erofs_dir, ctx);
			fput(erofs_dir);
			return ret;
		}
	}

	/* Fallback: show package mount points */
	return simple_dir_iterate(file, ctx);
}

const struct file_operations pkgfs_dir_fops = {
	.open		= pkgfs_dir_open,
	.release	= pkgfs_dir_release,
	.llseek		= pkgfs_dir_llseek,
	.iterate_shared = pkgfs_dir_iterate,
};

/* Lookup in package mount */
static struct dentry *pkgfs_pkg_lookup(struct inode *dir, struct dentry *dentry, unsigned int flags)
{
	struct pkgfs_inode_info *info = PKGFS_I(dir);

	if (!info->pkg_mount || !info->pkg_mount->cas_entry)
		return ERR_PTR(-ENOENT);

	if (!info->pkg_mount->cas_entry->erofs_sb)
		return ERR_PTR(-ENOENT);

	/* Delegate to EROFS */
	return erofs_lookup(dir, dentry, flags);
}

/* Lookup in merge view */
static struct dentry *pkgfs_merge_lookup(struct inode *dir, struct dentry *dentry, unsigned int flags)
{
	/* The merge view is handled by overlayfs, so this shouldn't be called directly.
	 * But if it is, fall through to simple_lookup */
	return simple_lookup(dir, dentry, flags);
}

/* Super operations */
const struct super_operations pkgfs_sops = {
	.alloc_inode	= pkgfs_alloc_inode,
	.free_inode	= pkgfs_free_inode,
	.destroy_inode	= pkgfs_destroy_inode,
	.statfs		= simple_statfs,
	.drop_inode	= generic_delete_inode,
	.show_options	= generic_show_options,
};

int __init pkgfs_init_inode_cache(void)
{
	return pkgfs_init_inode_cache();
}

void pkgfs_exit_inode_cache(void)
{
	pkgfs_destroy_inode_cache();
}