## What's new
- **Tabs:** the tools are now tabs, so you can switch between them without going back.
- **More files:** add files at any time with the + button, or by dropping them on the window.
- **Compress several files:** they are compressed one after another, with a progress bar.

## Installing
Choose one of the two versions. Both require a 64-bit PC (x86_64).

### Flatpak
For any system with [Flatpak](https://flatpak.org/setup/).

1. Download `Archivista-0.2.0-x86_64.flatpak` below.
2. Open it with your software center, or run `flatpak install --user Archivista-0.2.0-x86_64.flatpak`.

The first time, it also downloads the GNOME runtime from Flathub if you do not have it. New versions must be installed by hand.

### AppImage
For Ubuntu 24.04, Debian 13, Fedora 40 or any system of the same age or newer.

1. Download `Archivista-0.2.0-x86_64.AppImage` below.
2. Allow it to run: in Files, open its Properties and turn on "Executable as Program", or use `chmod +x`.
3. Open it. To add it to your app menu and to "Open With", and to receive updates, you can use [AppManager](https://github.com/kem-a/AppManager).

## Source code
You do not need this to use the app.

- `Archivista-0.2.0-sources.tar` contains the source code of the libraries and programs in the AppImage, as their licenses require.
- The Flatpak includes [Ghostscript 10.08.1](https://github.com/ArtifexSoftware/ghostpdl-downloads/releases/download/gs10081/ghostscript-10.08.1.tar.gz) and [qpdf 12.4.3](https://github.com/qpdf/qpdf/archive/refs/tags/v12.4.3.tar.gz), without changes.
