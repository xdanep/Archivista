First version of **Archivista**. This app, designed for GNOME, helps you work with your PDF files: with it you can compress, split, merge and rotate them. Each of these tools has several options:

### Compress
Reduces the size of a file, with four levels of quality:
- **Smallest:** 72 dpi images, for screens.
- **Balanced:** 150 dpi images, for reading and sharing.
- **High:** 300 dpi images, for printing.
- **Maximum:** 300 dpi images and original colors, for professional printing.

If the result would not be smaller than the original, Archivista tells you and does not save it.

### Split
- **Page range:** extracts the pages you choose into a single PDF.
- **Several ranges:** creates a PDF for each range, for example `1-7, 9-10, 23-40`.
- **Every page:** creates a PDF for each page.

### Merge
Joins two or more files into one PDF. Drag them, or use their menu, to choose the order.

### Rotate
Turns all the pages of a document 90° to the left, 90° to the right or 180°, with a preview of the first page.

## Languages
Archivista is currently available in English and Spanish. If you want to help translate it into your language, see [Translating](https://github.com/xdanep/Archivista#translating) in the README.

## Installing
1. Download `Archivista-0.1.0-x86_64.AppImage` below.
2. Allow it to run: in Files, open its Properties and turn on "Executable as Program", or use `chmod +x`.
3. Open it. To add it to your app menu and receive updates, you can use [AppManager](https://github.com/kem-a/AppManager).

It includes everything it needs, and follows the accent color and dark style of your desktop. It requires a 64-bit PC (x86_64) with Ubuntu 24.04, Debian 13, Fedora 40 or any system of the same age or newer.

## Good to know
- Your files never leave your computer.
- Files protected with a password are not supported yet.
- Found a problem? [Tell us about it](https://github.com/xdanep/Archivista/issues).

`Archivista-0.1.0-sources.tar` contains the source code of the libraries and programs in the AppImage, as their licenses require. You do not need it to use the app.
