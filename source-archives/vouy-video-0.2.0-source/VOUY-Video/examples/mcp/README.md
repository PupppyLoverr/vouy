# MCP settings

`vouy-video connect <program>` puts the entry into the settings of a program for you, with a key of its own. These files are for doing it by hand.

Replace the path with the place of the program on your machine. `vouy-video config` prints the right one.

| File | For |
| --- | --- |
| `mcp.json` | Vouy (`~/.vouy/mcp.json`), Claude Code (`.mcp.json` in a project), Cursor (`~/.cursor/mcp.json`), Claude Desktop (`claude_desktop_config.json`) |
| `vscode.json` | VS Code (`.vscode/mcp.json`) |
| `codex.toml` | Codex (`~/.codex/config.toml`) |
| `http.json` | Any app that connects by address, after `vouy-video mcp --http` |
| `headless.json` | A server without the window, with one folder and saving allowed |
