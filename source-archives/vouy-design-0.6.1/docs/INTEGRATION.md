# vo.uy Design and vo.uy

Each app works alone. When both are installed, vo.uy can open a design in vo.uy Design, and exports can go back to the project it came from.

The two apps share files and one command line. There is no socket, no link scheme and no background service. This page describes protocol 1.

## What you see

In vo.uy:

- The SVG page in the side panel has a button "Open in vo.uy Design". Unsaved edits are written first.
- A `.vouydesign` file in the Files tab has the same button.
- If vo.uy Design is missing, too old or too new, a short notice says so.

In vo.uy Design:

- The window knows the project when vo.uy opened it, and offers a folder of that project for exports.
- When a saved or exported SVG is open in vo.uy, its page follows within a second. If you edited it there too, vo.uy asks which version to keep.

## How vo.uy finds vo.uy Design

vo.uy Design writes one file each time its window starts, and only when the content differs:

| System | File |
| --- | --- |
| Linux | `$XDG_DATA_HOME/vouy-design/install.json`, normally `~/.local/share/vouy-design/install.json` |
| macOS | `~/Library/Application Support/vo.uy Design/install.json` |
| Windows | `%APPDATA%\vo.uy Design\install.json` |

If `VOUY_DESIGN_HOME` is set to a full path, the file is `data/install.json` in that folder. Both apps need the same value.

```json
{
  "app": "uy.vo.design",
  "version": "0.2.1",
  "protocol": { "min": 1, "max": 1 },
  "formats": ["vouydesign/1", "svg"],
  "exec": "/home/you/Applications/vouy-design.AppImage"
}
```

- `exec` is the program that wrote the file. For an AppImage it is the AppImage itself.
- `bundle` is added on macOS and names the `.app` folder.
- With several copies installed, the one started last is used.

vo.uy uses the file only when all of this is true:

- `app` is `uy.vo.design`.
- `exec` is a full path to a file that exists. Its name starts with `vouy-design` or ends in `.AppImage`.
- On Linux and macOS, `exec` can be run and is not writable by everyone.

If the protocol ranges of both apps have no number in common, vo.uy says which app to update.

If the file is missing or not usable, vo.uy looks for a program named `vouy-design` in `PATH` and the usual install folders. On macOS it also looks for `vo.uy Design.app` in `/Applications` and `~/Applications`. It then runs `vouy-design handshake`, which prints the same object to standard output, and checks the protocol there. Nothing else is searched.

## Opening a file

```sh
vouy-design open --protocol 1 [--project DIR] [--task ID] [--from vouy] [--] FILE
```

| Argument | Rule |
| --- | --- |
| `--protocol` | Required. A number inside the range vo.uy Design supports |
| `--project` | Full path of a folder that exists |
| `--task` | 1 to 64 letters, digits, `.`, `_` or `-` |
| `--from` | Name of the calling app, same characters as `--task` |
| `FILE` | Required. Full path of a `vouydesign`, `fig`, `json` from Figma, `html`, `htm`, `svg`, `png`, `jpg`, `jpeg`, `webp` or `gif` file that exists |

An unknown option, an option given twice or a second file is refused. The arguments only say what to open. None of them can run a command, save or export.

vo.uy starts the program without a shell. It does not pass on variables whose names end in `_KEY`, `_TOKEN`, `_SECRET` or `_PASSWORD`. vo.uy Design keeps running when vo.uy closes.

`vouy-design FILE` works too, for file managers. Here the path may be relative, and there is no project.

`vouy-design --version` prints `vouy-design 0.2.1`.

## Sending exports back

With a project, exports go by default:

- to the folder of the opened file, when that file is in the project
- to `design` in the project folder otherwise

Only `svg`, `png`, `jpg`, `jpeg`, `pdf` and `vouydesign` files can be sent back. The file must end up in the project after links are followed. A name with `..` or a link that leads elsewhere is refused. A file that exists is replaced only when you say so. Files are written in full or not at all.

## How vo.uy Design looks for vo.uy

It checks whether vo.uy exists in these places, without starting it:

| System | Places |
| --- | --- |
| Linux | `~/Applications/Vouy.AppImage`, `~/.local/bin/Vouy.AppImage`, `~/.local/bin/vouy.AppImage` |
| macOS | `/Applications/Vouy.app`, `~/Applications/Vouy.app` |
| Windows | `%LOCALAPPDATA%\Programs\Vouy\Vouy.exe`, `%LOCALAPPDATA%\Programs\vouy\bin\vouy.exe` |
| All | `~/.local/bin/vouy` and `vouy` in `PATH` |

This only sets the status text. Nothing depends on it.

## Letting the agent edit designs

The [AI bar](AI.md) of vo.uy Design can use Vouy without any setup. This section is about the other direction, an agent in vo.uy that works on design files.

vo.uy Design has an MCP server that works on files without a window. It is not registered for you, because the MCP settings can hold secrets of other servers. Add it yourself:

```sh
vouy mcp add --global vouy-design -- /full/path/to/vouy-design mcp --root /full/path/to/project
```

Or add this entry to `~/.vouy/mcp.json`:

```json
{
  "mcpServers": {
    "vouy-design": {
      "command": "/full/path/to/vouy-design",
      "args": ["mcp", "--root", "/full/path/to/project"]
    }
  }
}
```

The server starts in your home folder, not in the project, so its tools need the folder in `--root`, which can be given several times. Without it they only reach `Documents/vo.uy Design`. [TOOLS.md](TOOLS.md) lists the tools. If `VOUY_DESIGN_HOME` is set, add it under `env`, because vo.uy starts servers with a small set of variables.

## Changing the protocol

- A new optional field in `install.json` does not need a new number. Readers ignore fields they do not know.
- A new or changed argument of `open` does, because unknown arguments are refused. Raise `max`, and keep `min` as long as the old form still works.
- The numbers are in `crates/core/src/bridge.rs` here and in `app/src/design_app.rs` in vo.uy.
