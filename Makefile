# SPDX-License-Identifier: GPL-3.0-or-later

APP_ID := io.github.xdanep.Archivista
PREFIX ?= /usr/local
DESTDIR ?=

bindir := $(DESTDIR)$(PREFIX)/bin
datadir := $(DESTDIR)$(PREFIX)/share
icondir := $(datadir)/icons/hicolor

.PHONY: build check install uninstall

build:
	cargo build --release --locked

check:
	cargo fmt --check
	cargo clippy --all-targets --locked -- -D warnings
	cargo test --locked
	desktop-file-validate data/$(APP_ID).desktop
	appstreamcli validate --no-net data/$(APP_ID).metainfo.xml

# Does not build, so that it can run as root after "make build".
install:
	install -Dm755 target/release/archivista $(bindir)/archivista
	install -Dm644 data/$(APP_ID).desktop $(datadir)/applications/$(APP_ID).desktop
	install -Dm644 data/$(APP_ID).metainfo.xml $(datadir)/metainfo/$(APP_ID).metainfo.xml
	install -Dm644 data/icons/scalable/apps/$(APP_ID).svg $(icondir)/scalable/apps/$(APP_ID).svg
	install -Dm644 data/icons/symbolic/apps/$(APP_ID)-symbolic.svg $(icondir)/symbolic/apps/$(APP_ID)-symbolic.svg

uninstall:
	rm -f $(bindir)/archivista
	rm -f $(datadir)/applications/$(APP_ID).desktop
	rm -f $(datadir)/metainfo/$(APP_ID).metainfo.xml
	rm -f $(icondir)/scalable/apps/$(APP_ID).svg
	rm -f $(icondir)/symbolic/apps/$(APP_ID)-symbolic.svg
