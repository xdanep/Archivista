<div align="center">
  <img src="data/icons/scalable/apps/io.github.xdanep.Archivista.svg" width="128" alt="">
  <h1>Archivista</h1>
  <p>Compress, split, merge and rotate PDF files</p>
  <img src="data/screenshots/tools.png" width="700" alt="The list of tools for a PDF file">
</div>

Archivista is a GNOME app for everyday work with PDF files. Everything happens
on your computer: files are never uploaded.

- **Compress** files with four levels of quality.
- **Split** a document by page ranges, or into single pages.
- **Merge** several files in the order you choose.
- **Rotate** a document with a preview of the result.

Original files are only replaced when you choose to, and only after the new file
is complete.

> Archivista is in development and has no releases yet.

## Building

You need Rust 1.92 or later, GTK 4.14, libadwaita 1.5 and GNU Make, including
the development files of both libraries. [qpdf](https://github.com/qpdf/qpdf) and
[Ghostscript](https://www.ghostscript.com/) must be installed to run the app.

On Arch Linux:

```sh
sudo pacman -S --needed rust gtk4 libadwaita make qpdf ghostscript
```

Run it without installing:

```sh
cargo run
```

Install it in `/usr/local`, with its icon and menu entry:

```sh
make build
sudo make install
```

Before sending a change, run `make check`. It also needs `desktop-file-utils` and
`appstream`.

## Credits

Archivista began as a fork of [Qpdf Tools](https://github.com/silash35/qpdftools)
by Silas Henrique, and was then rewritten in Rust with a new interface. The
original app is in the public domain, and its code is still in the history of
this repository.

Much of the code was written with the help of AI (Claude).

## License

Copyright © 2026 Aniel Castañeda Borrego

[GPL-3.0-or-later](LICENSE)
