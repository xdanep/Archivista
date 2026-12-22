<div align="center">
  <img src="data/icons/scalable/apps/io.github.xdanep.Archivista.svg" width="128" alt="">
  <h1>Archivista</h1>
  <p>Compress, split, merge and rotate PDF files</p>
  <img src="data/screenshots/compress.png" width="700" alt="Three PDF files ready to be compressed">
</div>

Archivista is a GNOME app for everyday work with PDF files. Everything happens
on your computer: files are never uploaded.

- **Compress** several files at once, with four levels of quality.
- **Split** a document by page ranges, or into single pages.
- **Merge** several files in the order you choose.
- **Rotate** a document with a preview of the result.

Original files are only replaced when you choose to, and only after the new file
is complete.

## Installing

The [latest release](https://github.com/xdanep/Archivista/releases/latest) has
two versions, both for x86_64:

- **Flatpak:** works on any system with [Flatpak](https://flatpak.org/setup/), and
  can only access the files you choose. Install it with your software center, or
  with `flatpak install --user FILE.flatpak`. New versions must be installed by
  hand.
- **AppImage:** allow it to run and open it. It includes everything the app needs,
  and works on Ubuntu 24.04, Debian 13, Fedora 40 and systems of the same age or
  newer.

## Building

You need Rust 1.92 or later, GTK 4.14, libadwaita 1.5, gettext and GNU Make,
including the development files of the libraries. [qpdf](https://github.com/qpdf/qpdf) and
[Ghostscript](https://www.ghostscript.com/) must be installed to run the app.

On Arch Linux:

```sh
sudo pacman -S --needed rust gtk4 libadwaita gettext make qpdf ghostscript
```

Run it without installing:

```sh
make run
```

Install it in `/usr/local`, with its icon and menu entry:

```sh
make build
sudo make install
```

GitHub Actions builds an AppImage on each change, with the scripts in
`appimage`. A tag such as `v0.1.0` also prepares a draft release with the text in
`.github/release-notes.md`.

Before sending a change, run `make check`. It also needs `desktop-file-utils` and
`appstream`.

## Translating

Translations are in `po`, one file per language, and can be edited with
[Poedit](https://poedit.net) or any text editor. Use `make run` to see the result.

- Keep the values in braces, such as `{count}`, exactly as they are.
- The letter after `_` is the keyboard shortcut. It can be a different one.

To add a language, add its code to `po/LINGUAS` and create its file with
`msginit -l CODE -i po/archivista.pot -o po/CODE.po`.

After changing any text in the code, run `make update-po`.

## Credits

Archivista began as a fork of [Qpdf Tools](https://github.com/silash35/qpdftools)
by Silas Henrique, and was then rewritten in Rust with a new interface. The
original app is in the public domain, and its code is still in the history of
this repository.

Much of the code was written with the help of AI (Claude).

The Spanish translation was written entirely by Aniel Castañeda Borrego, a native
speaker, who also directs the project and tests each tool by hand.

## License

Copyright © 2026 Aniel Castañeda Borrego

[GPL-3.0-or-later](LICENSE)
