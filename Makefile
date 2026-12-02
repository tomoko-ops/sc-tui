.PHONY: all build run test check install uninstall clean

CARGO ?= $(shell command -v cargo 2>/dev/null || echo $$HOME/.cargo/bin/cargo)
BUILDDIR ?= /tmp/sc-tui-makepkg

all: build

build:
	$(CARGO) build --release

run:
	$(CARGO) run --release

check:
	$(CARGO) check

test:
	$(CARGO) test

# Rebuild and install/update the native Arch Linux pacman package in one command
install:
	rm -f sc-tui-*.pkg.tar.*
	BUILDDIR=$(BUILDDIR) makepkg -sfi

uninstall:
	sudo pacman -Rns sc-tui

clean:
	rm -rf target pkg src $(BUILDDIR) sc-tui-*.pkg.tar.*
