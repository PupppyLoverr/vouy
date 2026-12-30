# vo.uy Design

A desktop app for vector drawing and interface design. Documents are plain files on your computer. It works alone, and together with [vo.uy](https://vo.uy) if you have it.

![vo.uy Design](docs/screenshot.png)

## What it does

- Pages, frames, groups, rectangles, ellipses, lines, polygons, stars, pen and pencil paths, text and images
- Points and curves of any shape, masks, booleans
- Move, resize and rotate with alignment and equal spacing guides
- Fills with solid colors, gradients and images; strokes, shadows, corner radius, ready gradients, grain and textures
- Glass that bends and blurs what is behind it, with a tint and a setting that keeps text readable, and blurs that grow along a line
- Offset paths, live corners, width profiles, image trace and text along a path
- Auto layout with rows, columns and grids, guides, layout grids and styles
- Components with variants and properties, and other design files as libraries
- Variables for colors, numbers, texts and switches, with modes such as light and dark
- An Animate mode with a timeline, keyframes, springs and 41 ready animations, saved as GIF, PNG, moving SVG or CSS, and as MP4 or WebM where ffmpeg is installed
- A Website mode that writes frames as real pages with HTML and CSS that fit phones, tablets and wide screens, with collections of entries, a feed and forms. It starts as a page, blog, docs, portfolio, store front or link page, has search, filters and translations, reports weight and accessibility, and can publish to GitHub Pages through Git
- 105 ready blocks and 31 whole designs, and grids of copies that take data from a list, CSV or JSON
- A review that finds faint text, cut off words, small touch targets and loose ends, and repairs them
- Arrows that stay attached, sections, shades of a color, and a view for color blindness
- Earlier versions of a file, kept on your computer
- Prototypes with links, overlays, scrolling and transitions, played in the app or written as one web page, with gestures, dragging, form fields, control states and timelines that follow scrolling
- A phone preview of a prototype over the local network, only while you turn it on
- Find and replace in texts and names, and new names for many layers at once
- An Inspect tab with sizes, colors, fonts, and code as CSS, Tailwind, HTML and React
- Comments with answers, pinned to layers or the page
- Handles on the canvas for gradients, shadows, padding and gap
- Shortcuts that can be changed, with a preset of Figma keys
- Command palette, panels that resize and hide, light and dark, names on all buttons for screen readers
- Undo for every change, saves that never leave half a file, recovery after a crash
- Rebuilds a screenshot as a design with real layers. An agent measures the picture, drafts the layers, fits the texts and compares both, with the match in percent
- One design system from several screens, variations of a frame, and code with components as React, Tailwind or SwiftUI
- [Plugins](docs/PLUGINS.md): small scripts that change the design, without network access
- [Editing together](docs/LIVE.md) on a local network, without a server
- Proposals from agents, shown as before and after, to accept or reject
- Compare and merge of two versions of a file, in the app, on the command line and with Git
- Opens web pages: an `.html` file with its CSS and pictures becomes layers with auto layout
- Paste of layers copied in Figma, and import of a folder of Figma and SVG files
- Opens Figma `.fig` files, and JSON from Figma's REST API, as new documents, and lists what was changed or left out and which fonts are missing
- Import of SVG, PNG, JPEG, WebP and GIF; export of SVG, PNG, JPEG and PDF with vectors and text, one by one or with export settings on layers
- Variables in and out as W3C design tokens and CSS, and out as a Tailwind theme
- [A bar for AI](docs/AI.md): ask for a design or a change, and one or more agents draw it in the open document while you watch or go on. The chat stands over the canvas or at its side. It uses the agents on your computer, such as Claude Code, Codex or Vouy
- Tools for agents over MCP, with whole screens written from short markup in one call

It needs no account and no network. Publishing a site, the phone preview, editing together and AI use the network, and only after you start them. Publishing needs Git.

## Install

There are no downloads yet, so build the packages first.

### Linux

```sh
packaging/build.sh              # all packages for this system, in dist/
packaging/build.sh run deb      # or only some: tar run deb rpm appimage
packaging/linux/check.sh        # tries each of them in a throwaway folder
```

| File | How to use it |
| --- | --- |
| `vouy-design-VERSION-linux-ARCH.run` | `sh FILE` installs for your user in `~/.local`, without root. `sh FILE --uninstall` removes it. |
| `vouy-design-VERSION-linux-ARCH.tar.gz` | Unpack it, then `./install.sh` or `./install.sh --uninstall`. Or start `bin/vouy-design` where it is. |
| `vouy-design_VERSION_ARCH.deb` | `sudo apt install ./FILE` |
| `vouy-design-VERSION-1.ARCH.rpm` | `sudo dnf install ./FILE` |
| `vouy-design-ARCH.AppImage` | `chmod +x FILE`, then start it. Without FUSE, set `APPIMAGE_EXTRACT_AND_RUN=1`. It then leaves an unpacked copy in `/tmp`. |

To update, install the new version over the old one. See [Remove it](#remove-it) for what stays when you remove the app. `packaging/build.sh --install` builds the app and installs it for your user.

The program needs glibc 2.31 or newer when it is built with [cargo-zigbuild](https://github.com/rust-cross/cargo-zigbuild) in `PATH` (`cargo install cargo-zigbuild --locked`). That is Ubuntu 20.04, Debian 11, Fedora 32 and later. Without it, it needs about the glibc of the system it was built on, and the build warns about that. The build prints the version, and the file `REQUIREMENTS` in each package states it with the libraries. It does not run on systems with musl, such as Alpine.

The app draws with Vulkan, or with OpenGL where there is no Vulkan driver. The packages are not signed. The rpm was unpacked and started, but not installed on a system that uses rpm.

Formats whose tools are missing are left out: the deb needs `dpkg-deb` and `dpkg-shlibdeps`, the rpm needs `rpmbuild`. For the AppImage two files are downloaded from GitHub and compared with known checksums.

### macOS and Windows

On macOS the same script makes an app and a disk image. That is untested so far.

### Windows

The Windows packages are made on Linux:

```sh
packaging/windows/build-from-linux.sh
```

It writes three files for 64-bit Windows 11, and Windows 10 from version 1703, to `dist/`:

- `vouy-design-<version>-windows-x86_64-setup.exe` installs for your user in `%LOCALAPPDATA%\Programs\vouy-design`, without admin rights. `/S` installs silently.
- `vouy-design-<version>-windows-x86_64-portable.zip` needs no installation.
- `vouy-design.exe` is the program alone.

Remove it in Windows settings under Apps.

These packages were tested under Wine only, not on real Windows. The usual way the window reaches the screen there, DirectComposition, is missing in Wine and was never seen working. If the window stays empty, set the environment variable `GPUI_DISABLE_DIRECT_COMPOSITION=1` and start the app again.

The packages are not signed, so SmartScreen warns before the first start.

`packaging\windows\build.ps1` builds on Windows itself, with Inno Setup for the installer. That is untested so far.

### Remove it

Removing the app never touches your designs. These also stay, in the data folder:

- settings
- recovery copies of unsaved work, and pictures of recent files in `thumbnails`
- `versions`, earlier versions of files you saved. They hold the contents of designs.
- `ai`, the chats with agents, files added to them and the states for their undo. They hold the contents of designs.
- `tools-undo`, the undo copies of the tools for agents. They hold the contents of designs.
- `install.json`, which tells vo.uy where the app is. On Linux the `.run` file and `install.sh` remove it when it names the app they remove.

To remove everything, delete these folders too:

| | Data | Settings |
| --- | --- | --- |
| Linux | `~/.local/share/vouy-design` | `~/.config/vouy-design` |
| Windows | `%APPDATA%\vo.uy Design` | the same folder |

### Tools to build

You need Rust 1.100.1, Zig 0.17.1 and, on Linux, the packages listed in [CONTRIBUTING.md](CONTRIBUTING.md).

## Run

```sh
cargo run                       # from source
vouy-design                     # the start screen
vouy-design poster.vouydesign   # open a file, also .fig, .json from Figma, SVG, PNG and JPEG
```

Press `Ctrl+K` (`Cmd+K` on macOS) to search everything and `Ctrl+/` for all shortcuts.

Without a window:

```sh
vouy-design export poster.vouydesign --to poster.png --scale 2
vouy-design export poster.vouydesign --all --to out   # every layer with export settings
vouy-design prototype app.vouydesign --to app.html
vouy-design site site.vouydesign out          # a website in a folder
vouy-design check poster.vouydesign
vouy-design convert poster.fig poster.vouydesign
vouy-design mcp --root ~/designs
```

On Windows the terminal does not wait for these commands, because `vouy-design.exe` is a window program. Their output can come after the next prompt or not appear at all. To be sure, send it to a file, for example `vouy-design check poster.vouydesign > result.txt 2>&1` in `cmd`.

## More

- [ARCHITECTURE.md](ARCHITECTURE.md): how it is built, and why on this base
- [docs/AI.md](docs/AI.md): the AI bar, its agents and what they can reach
- [docs/TOOLS.md](docs/TOOLS.md): the tools for agents
- [docs/INTEGRATION.md](docs/INTEGRATION.md): how it works with vo.uy
- [CONTRIBUTING.md](CONTRIBUTING.md): build, test and change it

## License

AGPL-3.0-or-later, see [LICENSE](LICENSE). It is based on desigma and uses other free work, see [NOTICE](NOTICE).
