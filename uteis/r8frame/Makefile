obj-m := r8frame.o

KDIR ?= $(HOME)/kbuild/linux-4.19.123
PWD  := $(shell pwd)
ARCH ?= arm
CROSS_COMPILE ?= arm-linux-gnueabi-

all:
	$(MAKE) -C $(KDIR) M=$(PWD) ARCH=$(ARCH) CROSS_COMPILE=$(CROSS_COMPILE) modules

clean:
	$(MAKE) -C $(KDIR) M=$(PWD) ARCH=$(ARCH) CROSS_COMPILE=$(CROSS_COMPILE) clean
