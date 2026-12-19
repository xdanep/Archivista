# SPDX-License-Identifier: GPL-3.0-or-later

APP_ID := io.github.xdanep.Archivista
PREFIX ?= /usr/local
DESTDIR ?=

bindir := $(DESTDIR)$(PREFIX)/bin
datadir := $(DESTDIR)$(PREFIX)/share
icondir := $(datadir)/icons/hicolor

LINGUAS := $(shell cat po/LINGUAS)
DESKTOP := data/$(APP_ID).desktop
METAINFO := data/$(APP_ID).metainfo.xml
POT := po/archivista.pot
XGETTEXT_FLAGS := --from-code=UTF-8 --output=$(POT) --sort-by-file --no-wrap \
	--package-name=Archivista --copyright-holder="Aniel Castañeda Borrego" \
	--msgid-bugs-address=https://github.com/xdanep/Archivista/issues

.PHONY: build run check install uninstall translations update-po

build: translations
	cargo build --release --locked

run: translations
	cargo run

# Compiles the translations into target, where "make run" and "make install"
# take them from.
translations:
	@mkdir -p target/data
	@for lang in $(LINGUAS); do \
		mkdir -p target/locale/$$lang/LC_MESSAGES && \
		msgfmt --check -o target/locale/$$lang/LC_MESSAGES/archivista.mo po/$$lang.po || exit 1; \
	done
	msgfmt --desktop -d po --template=$(DESKTOP) -o target/$(DESKTOP)
	msgfmt --xml -d po --template=$(METAINFO) -o target/$(METAINFO)

# Run this after changing any text in the app.
#
# The Rust support of xgettext skips the contents of macros such as
# glib::clone!, so the code is read as C, without lifetimes, which C would take
# for unfinished characters. For this reason, messages must be in one line.
update-po:
	@mkdir -p target/pot/src
	@for file in src/*.rs; do \
		sed -E "s/'([a-z_]+)([^a-z_'])/\1\2/g" $$file > target/pot/$$file || exit 1; \
	done
	xgettext $(DESKTOP) $(METAINFO) $(XGETTEXT_FLAGS)
	xgettext $(wildcard src/*.rs) $(XGETTEXT_FLAGS) --join-existing \
		--directory=target/pot --language=C \
		--keyword --keyword=gettext --keyword=gettext_f --keyword=gettext_noop \
		--keyword=ngettext_f:1,2 --add-comments=Translators:
	@# Lets msgfmt check that translations keep the {named} values.
	sed -i '/^msgid .*{[a-z]*}/i #, python-brace-format' $(POT)
	@for lang in $(LINGUAS); do \
		msgmerge --update --backup=none --previous --no-wrap po/$$lang.po $(POT) || exit 1; \
	done

check: translations
	cargo fmt --check
	cargo clippy --all-targets --locked -- -D warnings
	cargo test --locked
	desktop-file-validate target/$(DESKTOP)
	appstreamcli validate --no-net target/$(METAINFO)

# Does not build, so that it can run as root after "make build".
install:
	install -Dm755 target/release/archivista $(bindir)/archivista
	install -Dm644 target/$(DESKTOP) $(datadir)/applications/$(APP_ID).desktop
	install -Dm644 target/$(METAINFO) $(datadir)/metainfo/$(APP_ID).metainfo.xml
	install -Dm644 data/icons/scalable/apps/$(APP_ID).svg $(icondir)/scalable/apps/$(APP_ID).svg
	install -Dm644 data/icons/symbolic/apps/$(APP_ID)-symbolic.svg $(icondir)/symbolic/apps/$(APP_ID)-symbolic.svg
	for lang in $(LINGUAS); do \
		install -Dm644 target/locale/$$lang/LC_MESSAGES/archivista.mo \
			$(datadir)/locale/$$lang/LC_MESSAGES/archivista.mo || exit 1; \
	done

uninstall:
	rm -f $(bindir)/archivista
	rm -f $(datadir)/applications/$(APP_ID).desktop
	rm -f $(datadir)/metainfo/$(APP_ID).metainfo.xml
	rm -f $(icondir)/scalable/apps/$(APP_ID).svg
	rm -f $(icondir)/symbolic/apps/$(APP_ID)-symbolic.svg
	for lang in $(LINGUAS); do rm -f $(datadir)/locale/$$lang/LC_MESSAGES/archivista.mo; done
