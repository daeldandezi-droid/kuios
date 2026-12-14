/* KuiOS pkgfs - Content-Addressable Store management */

#include <linux/slab.h>
#include <linux/fs.h>
#include <linux/file.h>
#include <linux/mount.h>
#include <linux/namei.h>
#include <linux/hash.h>
#include <linux/crypto.h>
#include <linux/scatterlist.h>
#include <linux/vmalloc.h>
#include "pkgfs.h"

#define PKGFS_CAS_LRU_MAX	1024
#define PKGFS_HASH_ALGO		"sha256"

/* Compute SHA256 of a file */
static int pkgfs_compute_file_hash(struct file *file, char *out_hash)
{
	struct crypto_shash *tfm;
	struct shash_desc *desc;
	char *buf;
	loff_t pos = 0;
	ssize_t read;
	int ret = 0;

	tfm = crypto_alloc_shash(PKGFS_HASH_ALGO, 0, 0);
	if (IS_ERR(tfm))
		return PTR_ERR(tfm);

	desc = kmalloc(sizeof(*desc) + crypto_shash_descsize(tfm), GFP_KERNEL);
	if (!desc) {
		ret = -ENOMEM;
		goto out_tfm;
	}
	desc->tfm = tfm;
	desc->flags = 0;

	buf = kvmalloc(PAGE_SIZE, GFP_KERNEL);
	if (!buf) {
		ret = -ENOMEM;
		goto out_desc;
	}

	ret = crypto_shash_init(desc);
	if (ret)
		goto out_buf;

	while ((read = kernel_read(file, buf, PAGE_SIZE, &pos)) > 0) {
		ret = crypto_shash_update(desc, buf, read);
		if (ret)
			goto out_buf;
	}
	if (read < 0) {
		ret = read;
		goto out_buf;
	}

	ret = crypto_shash_final(desc, (u8 *)out_hash);
	if (ret)
		goto out_buf;

	/* Convert to hex */
	for (int i = 0; i < 32; i++)
		sprintf(out_hash + i * 2, "%02x", (unsigned char)out_hash[i]);
	out_hash[64] = '\0';

out_buf:
	kvfree(buf);
out_desc:
	kfree(desc);
out_tfm:
	crypto_free_shash(tfm);
	return ret;
}

/* RB tree search/insert for CAS entries */
static struct pkgfs_cas_entry *pkgfs_cas_find(struct pkgfs_sb_info *sbi, const char *hash)
{
	struct rb_node *node = sbi->cas_tree.rb_node;

	while (node) {
		struct pkgfs_cas_entry *entry = rb_entry(node, struct pkgfs_cas_entry, rb_node);
		int cmp = strcmp(hash, entry->content_hash);
		if (cmp < 0)
			node = node->rb_left;
		else if (cmp > 0)
			node = node->rb_right;
		else
			return entry;
	}
	return NULL;
}

static int pkgfs_cas_insert(struct pkgfs_sb_info *sbi, struct pkgfs_cas_entry *entry)
{
	struct rb_node **new = &sbi->cas_tree.rb_node;
	struct rb_node *parent = NULL;

	while (*new) {
		struct pkgfs_cas_entry *this = rb_entry(*new, struct pkgfs_cas_entry, rb_node);
		int cmp = strcmp(entry->content_hash, this->content_hash);
		parent = *new;
		if (cmp < 0)
			new = &(*new)->rb_left;
		else if (cmp > 0)
			new = &(*new)->rb_right;
		else
			return -EEXIST;
	}

	rb_link_node(&entry->rb_node, parent, new);
	rb_insert_color(&entry->rb_node, &sbi->cas_tree);
	list_add_tail(&entry->lru_list, &sbi->cas_lru);
	return 0;
}

/* Initialize CAS from disk */
int pkgfs_init_cas(struct pkgfs_sb_info *sbi)
{
	struct file *dir;
	struct kstat stat;
	int err;

	/* Ensure CAS directory exists */
	err = kern_path(sbi->cas_path, LOOKUP_DIRECTORY, &sbi->cas_path_dentry);
	if (err) {
		/* Create it */
		err = vfs_mkdir(&init_user_ns, sbi->cas_path_dentry->d_inode,
				sbi->cas_path_dentry, 0755);
		if (err && err != -EEXIST) {
			pkgfs_err(sbi, "Failed to create CAS dir %s: %d\n", sbi->cas_path, err);
			return err;
		}
		err = kern_path(sbi->cas_path, LOOKUP_DIRECTORY, &sbi->cas_path_dentry);
		if (err)
			return err;
	}

	/* Scan existing CAS entries */
	dir = dentry_open(sbi->cas_path_dentry, O_RDONLY | O_DIRECTORY, current_cred());
	if (IS_ERR(dir))
		return PTR_ERR(dir);

	/* TODO: Iterate directory and load existing CAS entries */

	fput(dir);
	return 0;
}

void pkgfs_exit_cas(struct pkgfs_sb_info *sbi)
{
	struct pkgfs_cas_entry *entry, *tmp;

	rbtree_postorder_for_each_entry_safe(entry, tmp, &sbi->cas_tree, rb_node) {
		if (entry->erofs_sb) {
			deactivate_locked_super(entry->erofs_sb);
			entry->erofs_sb = NULL;
		}
		if (entry->erofs_file) {
			fput(entry->erofs_file);
			entry->erofs_file = NULL;
		}
		rb_erase(&entry->rb_node, &sbi->cas_tree);
		list_del(&entry->lru_list);
		kfree(entry);
	}

	if (sbi->cas_path_dentry)
		dput(sbi->cas_path_dentry);
}

/* Get or create CAS entry */
struct pkgfs_cas_entry *pkgfs_cas_get(struct pkgfs_sb_info *sbi, const char *hash)
{
	struct pkgfs_cas_entry *entry;

	mutex_lock(&sbi->lock);
	entry = pkgfs_cas_find(sbi, hash);
	if (entry) {
		refcount_inc(&entry->refcount);
		/* Move to end of LRU (most recently used) */
		list_move_tail(&entry->lru_list, &sbi->cas_lru);
		pkgfs_stats_inc_hits(sbi);
		mutex_unlock(&sbi->lock);
		return entry;
	}
	pkgfs_stats_inc_misses(sbi);
	mutex_unlock(&sbi->lock);
	return NULL;
}

void pkgfs_cas_put(struct pkgfs_cas_entry *entry)
{
	if (refcount_dec_and_test(&entry->refcount)) {
		/* Could add to reclaim workqueue here */
	}
}

/* Add new CAS entry from file */
int pkgfs_cas_add(struct pkgfs_sb_info *sbi, const char *hash, struct file *file)
{
	struct pkgfs_cas_entry *entry;
	char computed_hash[65];
	int err;

	/* Verify hash matches */
	err = pkgfs_compute_file_hash(file, computed_hash);
	if (err)
		return err;

	if (strcmp(hash, computed_hash) != 0)
		return -EINVAL;

	entry = kzalloc(sizeof(*entry), GFP_KERNEL);
	if (!entry)
		return -ENOMEM;

	strscpy(entry->content_hash, hash, sizeof(entry->content_hash));
	refcount_set(&entry->refcount, 1);
	INIT_LIST_HEAD(&entry->lru_list);
	atomic_set(&entry->active_mounts, 0);
	entry->erofs_file = file;
	get_file(file);

	mutex_lock(&sbi->lock);
	err = pkgfs_cas_insert(sbi, entry);
	mutex_unlock(&sbi->lock);

	if (err) {
		fput(file);
		kfree(entry);
		return err;
	}

	/* Mount EROFS to verify it's valid */
	entry->erofs_sb = mount_subtree(file, "erofs", MS_RDONLY | MS_SILENT, NULL);
	if (IS_ERR(entry->erofs_sb)) {
		err = PTR_ERR(entry->erofs_sb);
		entry->erofs_sb = NULL;
		pkgfs_warn(sbi, "EROFS mount verify failed for %s: %d\n", hash, err);
		/* Don't fail - we can still use it */
	}

	pkgfs_dbg(sbi, "Added CAS entry %s (ref=%d)\n", hash, refcount_read(&entry->refcount));
	return 0;
}

/* Evict LRU entries */
int pkgfs_cas_evict_lru(struct pkgfs_sb_info *sbi, unsigned int count)
{
	struct pkgfs_cas_entry *entry, *tmp;
	int evicted = 0;

	mutex_lock(&sbi->lock);
	list_for_each_entry_safe_reverse(entry, tmp, &sbi->cas_lru, lru_list) {
		if (evicted >= count)
			break;
		if (atomic_read(&entry->active_mounts) > 0)
			continue;
		if (refcount_read(&entry->refcount) > 1)
			continue;

		rb_erase(&entry->rb_node, &sbi->cas_tree);
		list_del(&entry->lru_list);

		if (entry->erofs_sb) {
			deactivate_locked_super(entry->erofs_sb);
			entry->erofs_sb = NULL;
		}
		if (entry->erofs_file) {
			fput(entry->erofs_file);
			entry->erofs_file = NULL;
		}
		kfree(entry);
		evicted++;
	}
	mutex_unlock(&sbi->lock);

	return evicted;
}

int pkgfs_cas_mount_erofs(struct pkgfs_cas_entry *entry)
{
	if (entry->erofs_sb)
		return 0;

	if (!entry->erofs_file)
		return -ENOENT;

	entry->erofs_sb = mount_subtree(entry->erofs_file, "erofs", MS_RDONLY | MS_SILENT, NULL);
	if (IS_ERR(entry->erofs_sb)) {
		int err = PTR_ERR(entry->erofs_sb);
		entry->erofs_sb = NULL;
		return err;
	}
	return 0;
}

void pkgfs_cas_unmount_erofs(struct pkgfs_cas_entry *entry)
{
	if (entry->erofs_sb) {
		deactivate_locked_super(entry->erofs_sb);
		entry->erofs_sb = NULL;
	}
}