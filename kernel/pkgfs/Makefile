# KuiOS pkgfs Makefile
obj-$(CONFIG_KUI_PKGFS) += pkgfs.o

pkgfs-y := super.o inode.o dir.o file.o merge.o cas.o ioctl.o stats.o

ccflags-y += -I$(src)
ccflags-$(CONFIG_KUI_PKGFS_DEBUG) += -DKUI_PKGFS_DEBUG
ccflags-$(CONFIG_KUI_PKGFS_STATS) += -DKUI_PKGFS_STATS