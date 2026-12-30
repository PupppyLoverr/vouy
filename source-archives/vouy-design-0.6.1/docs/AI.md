# Design with AI

The AI button at the end of the tools opens a bar. What you type there goes to an agent, which draws in the design that is open. `Ctrl+L` (`Cmd+L` on macOS) opens and closes the bar.

The start screen has the same box. What you ask for there starts a new design, saved in the folder that is named under the box.

## The bar

- While it is open, the tools stand at the left side of the canvas. All shortcuts stay the same.
- The first button adds files. They can also be pasted or dropped on the bar. Pictures show small and other files as chips. A click opens a picture, a design or a text large, and × takes it out. A request can be only files.
- Agents see pictures, read designs with their tools, and get the first 32 KB of each added text with the request, up to 96 KB in all. Of other files, such as a PDF, they see only the name.
- The next one names the design. Its menu lists the designs of the folder, makes a new one and chooses another folder.
- Selected layers show as a chip, and the agent is told which they are. A click on the chip leaves them out until you select something else.
- The model button has the model, how long it thinks, its options and how many agents may work at once. A click on the model name lists the models of all agents. The star keeps one at the top.
- Enter sends, and Shift and Enter start a new line. While agents work, what you send reaches them at once if the agent can take it, or follows when they are done.
- Escape closes a menu, then folds the chat, then closes the bar. Agents go on when the bar is closed. The square button stops them.

## The chat at the side

The button with the panel in the chat, or `Ctrl+Shift+B` (`Cmd+Shift+B`), moves the chat into the Chat tab of the right panel. The tools go back to the bottom of the canvas. The same key or the button at the end of the tabs moves the chat back. Its text and running agents stay as they are.

Drag the edge of the panel to make it 320 to 560 wide. The app remembers the width, and opens the chat where it was last. In a window under 900 wide the panel lies over the canvas.

## Chats

Each chat belongs to one design. The agent names it, and a click on the title renames it or opens an earlier one. Chats are kept on your computer, in `ai/chats` in the data folder, with the state before and after each request for the undo.

When a request is done, its steps fold into a line that says how long it took. A click opens them. Small pictures show the frames that were made or changed, and a click goes to one.

"Undo all of this" below an answer takes back what that request changed, also after a restart. What you changed since stays. In the document a request is one step.

## Working at the same time

You can draw while agents work. If you and an agent change the same property of a layer, yours stays, and the agent is told. While you drag something, its changes wait until you let go.

Each agent has a cursor with its name and what it does. A colored dot marks its layer in the list. Click a cursor to follow the agent or to stop it.

For larger requests the agent can start helpers, up to 4 agents in all, or 8 if you choose so. Each helper gets frames of its own and cannot change those of others.

## Agents

| Agent | Kept to the design tools |
| --- | --- |
| Claude Code, Codex, OpenCode, Pi, Grok | Yes |
| Vouy, Cursor, Oh My Pi, Muse, Devin, fx, Hermes, Antigravity | No, so they are off until you allow them |
| Others from the registry of the Agent Client Protocol, or a command of your own | No, so they are off until you allow them |

The app starts the agent that is installed on your computer. It has no account and no key of its own, and does not read those of the agent. Sign in to an agent once in its own program. What the agent sends to its provider, and what that costs, is between you and them.

An agent that is missing is dimmed. Install shows the command first and runs it after a click.

### What an agent can reach

The agent talks to the app over a connection on your own computer, with a key that is made for each request. It has the tools in [TOOLS.md](TOOLS.md) for designs in the folder of the bar, and four more: guides for design work, the title of the chat, and helpers. It works in an empty folder.

The five agents above that are kept to the design tools get no terminal, no web and no file access. `crates/agents/tests/lock.py` checks that with the real programs and a stand-in for their provider. An update of an agent can change what it does, so run it again then.

The other agents have tools of their own that the app cannot take away. Once you allow one, it can do what that program can do on your computer.
