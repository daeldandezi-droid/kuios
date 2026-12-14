/* KuiOS pkgfs - Superblock operations */

#include <linux/module.h>
#include <linux/fs.h>
#include <linux/mount.h>
#include <linux/parser.h>
#include <linux/slab.h>
#include <linux/init.h>
#include <linux/namei.h>
#include <linux/fs_parser.h>
#include <linux/fs_context.h>
#include <linux/fs_parser.h>
#include <linux/uaccess.h>
#include <linux/err.h>
#include "pkgfs.h"

static struct file_system_type pkgfs_fs_type;

static const struct super_operations pkgfs_sops = {
	.statfs		= simple_statfs,
	.drop_inode	= generic_delete_inode,
	.show_options	= generic_show_options,
};

static const struct tree_descr pkgfs_files[] = {
	{""},
};

/* Mount options */
enum {
	Opt_cas_path,
	Opt_merge_root,
	Opt_upper_dir,
	Opt_work_dir,
	Opt_err,
};

static const struct fs_parameter_spec pkgfs_param_specs[] = {
	fsparam_string("cas_path",	Opt_cas_path),
	fsparam_string("merge_root",	Opt_merge_root),
	fsparam_string("upper_dir",	Opt_upper_dir),
	fsparam_string("work_dir",	Opt_work_dir),
	{}
};

static const struct fs_parameter_description pkgfs_fs_parameters = {
	.name		= "pkgfs",
	.specs		= pkgfs_param_specs,
};

static int pkgfs_parse_param(struct fs_context *fc, struct fs_parameter *param)
{
	struct pkgfs_sb_info *sbi = fc->s_fs_info;
	struct fs_parse_result result;
	int opt, ret;

	opt = fs_parse(fc, &pkgfs_fs_parameters, param, &result);
	if (opt < 0)
		return opt;

	switch (opt) {
	case Opt_cas_path:
		kfree(sbi->cas_path);
		sbi->cas_path = result.string;
		result.string = NULL;
		break;
	case Opt_merge_root:
		kfree(sbi->merge_root_path);
		sbi->merge_root_path = result.string;
		result.string = NULL;
		break;
	case Opt_upper_dir:
		kfree(sbi->upper_dir);
		sbi->upper_dir = result.string;
		result.string = NULL;
		break;
	case Opt_work_dir:
		kfree(sbi->work_dir);
		sbi->work_dir = result.string;
		result.string = NULL;
		break;
	default:
		return -EINVAL;
	}
	return 0;
}

static int pkgfs_init_fs_context(struct fs_context *fc)
{
	struct pkgfs_sb_info *sbi;

	sbi = kzalloc(sizeof(*sbi), GFP_KERNEL);
	if (!sbi)
		return -ENOMEM;

	mutex_init(&sbi->lock);
	sbi->cas_tree = RB_ROOT;
	INIT_LIST_HEAD(&sbi->cas_lru);
	INIT_LIST_HEAD(&sbi->pkg_mounts);
	idr_init(&sbi->mount_idr);

	/* Default paths */
	sbi->cas_path = kstrdup(PKGFS_CAS_PATH, GFP_KERNEL);
	sbi->merge_root_path = kstrdup(PKGFS_MERGE_ROOT, GFP_KERNEL);
	sbi->upper_dir = kstrdup(PKGFS_OVERLAY_UPPERDIR, GFP_KERNEL);
	sbi->work_dir = kstrdup(PKGFS_OVERLAY_WORKDIR, GFP_KERNEL);

	if (!sbi->cas_path || !sbi->merge_root_path ||
	    !sbi->upper_dir || !sbi->work_dir) {
		pkgfs_exit_fs_context(fc);
		return -ENOMEM;
	}

	fc->s_fs_info = sbi;
	fc->ops = &pkgfs_fs_context_ops;
	return 0;
}

static void pkgfs_exit_fs_context(struct fs_context *fc)
{
	struct pkgfs_sb_info *sbi = fc->s_fs_info;

	if (!sbi)
		return;

	kfree(sbi->cas_path);
	kfree(sbi->merge_root_path);
	kfree(sbi->upper_dir);
	kfree(sbi->work_dir);
	idr_destroy(&sbi->mount_idr);
	kfree(sbi);
	fc->s_fs_info = NULL;
}

static int pkgfs_get_tree(struct fs_context *fc)
{
	return get_tree_nodev(fc, pkgfs_fill_super);
}

static const struct fs_context_operations pkgfs_fs_context_ops = {
	.parse_param	= pkgfs_parse_param,
	.get_tree	= pkgfs_get_tree,
	.free		= pkgfs_exit_fs_context,
};

static int pkgfs_fill_super(struct super_block *sb, struct fs_context *fc)
{
	struct pkgfs_sb_info *sbi = fc->s_fs_info;
	struct inode *root;
	int err;

	sb->s_magic = PKGFS_MAGIC;
	sb->s_op = &pkgfs_sops;
	sb->s_time_gran = 1;
	sb->s_fs_info = sbi;
	sbi->sb = sb;

	/* Initialize CAS */
	err = pkgfs_init_cas(sbi);
	if (err) {
		pkgfs_err(sbi, "Failed to initialize CAS: %d\n", err);
		return err;
	}

	/* Create root inode */
	root = new_inode(sb);
	if (!root) {
		err = -ENOMEM;
		goto err_cas;
	}
	inode_init_owner(&init_user_ns, root, NULL, S_IFDIR | 0755);
	root->i_op = &simple_dir_inode_operations;
	root->i_fop = &simple_dir_operations;
	set_nlink(root, 2);
	sb->s_root = d_make_root(root);
	if (!sb->s_root) {
		err = -ENOMEM;
		goto err_cas;
	}

	/* Setup overlay filesystem for merge view */
	err = pkgfs_setup_overlay(sbi);
	if (err) {
		pkgfs_warn(sbi, "Overlay setup failed: %d (continuing without merge view)\n", err);
		/* Not fatal - can work without merge view */
	}

	pkgfs_info(sbi, "pkgfs mounted at %s, CAS at %s\n", PKGFS_MOUNT_ROOT, sbi->cas_path);
	return 0;

err_cas:
	pkgfs_exit_cas(sbi);
	return err;
}

static void pkgfs_kill_sb(struct super_block *sb)
{
	struct pkgfs_sb_info *sbi = PKGFS_SB(sb);

	pkgfs_teardown_overlay(sbi);
	pkgfs_exit_cas(sbi);
	kill_litter_super(sb);
	kfree(sbi);
	sb->s_fs_info = NULL;
}

static struct file_system_type pkgfs_fs_type = {
	.name		= "pkgfs",
	.fs_flags	= FS_REQUIRES_DEV | FS_USERNS_MOUNT,
	.init_fs_context = pkgfs_init_fs_context,
	.kill_sb	= pkgfs_kill_sb,
	.owner		= THIS_MODULE,
};

MODULE_ALIAS_FS("pkgfs");

static int __init pkgfs_init(void)
{
	int err;

	err = register_filesystem(&pkgfs_fs_type);
	if (err)
		return err;

	/* Create default mount point directories */
	pkgfs_create_mount_dirs();

	pr_info("KuiOS pkgfs registered\n");
	return 0;
}

static void __exit pkgfs_exit(void)
{
	unregister_filesystem(&pkgfs_fs_type);
	pr_info("KuiOS pkgfs unregistered\n");
}

module_init(pkgfs_init);
module_exit(pkgfs_exit);

MODULE_LICENSE("GPL");
MODULE_AUTHOR("KuiOS Project");
MODULE_DESCRIPTION("KuiOS Package Filesystem");
MODULE_VERSION("0.1.0");