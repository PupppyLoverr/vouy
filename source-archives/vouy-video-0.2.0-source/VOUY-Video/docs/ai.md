# The built-in AI

The built-in AI is a language model that edits the open project for you. It works through the same tools as any
other agent, under the same permissions, and every step it takes is shown and can be undone.

This page has two parts: first what a person needs to know, then what the next people who work on the code need.

## For a person

### Your own key, in one walk

The app does not come with a model. You bring one: a key of your own for a service, or a model on this computer.

1. Pick a service. `vouy-video ai services` lists those that are ready, what each is, the page where you make a
   key, and what its pages say about free use, with the day this was read.
2. Paste the key. It is not shown while you paste it, and never again after that. A quotation mark, a line break
   or the word `Bearer` around it is taken off. A key with something in it that no key has is told at once, before
   anything is sent.
3. The app asks the service which models it has. This is not a chat, so it costs nothing. The list says what the
   service says about each model: sees pictures, uses tools, how much it reads, what it costs. What the service does
   not say is left out, not guessed.
4. Choose a model, or type the name of one that is not listed. The app tries it: it asks the model to call one
   small tool, and shows it one small picture with a random number to read when nobody has said whether it sees.
   That proves the key, the credit, the model, the tools and the eyes at once. It takes a few hundred tokens as a
   rule, up to about 2,300 written in each of the two when a model thinks for long. The app says how many it took.
5. For a service outside this computer, say what one job may use. Nothing is sent for a job before that.

```
vouy-video ai services
vouy-video ai connect "OpenRouter"
```

`ai connect` does all five steps and asks for what is missing. For a script, give everything:

```
vouy-video ai connect "OpenRouter" --key-stdin --model the-model --tokens 300000 < key.txt
```

Ready to pick:

| | |
| --- | --- |
| With a key | Anthropic, OpenAI, Google Gemini, OpenRouter, Groq, Mistral, DeepSeek, xAI, Together, Fireworks, Ollama cloud |
| On this computer, no key | Ollama, LM Studio, llama.cpp, vLLM, the Vouy app |
| An address of your own | Azure OpenAI (you give the name of your resource), Another address |

"Another address" takes any address, also one on your own network. The app finds out which of the usual ways it wants
to be spoken to. A key is optional there. A connection you give no name is called by its host. An address outside this computer has to be encrypted (`https`), or the app
refuses to send a key to it. Addresses on your own network may be plain.

What the list says about each service comes from its own pages and published specifications, read on 2026-12-24.
**No real service was contacted while this was built.** Everything was tried against a stand-in on this computer that
behaves as those pages say. The first person who uses a service is the first to prove it, and the app says what came
back.

A new key for a connection you have (`vouy-video ai key <name>`) waits beside the old one until the service took it.
A refused key goes away again and the old one stays in use. The same holds for another model: when it does not pass its
trial, the one that worked stays chosen, and the app says so. `ai key <name> --forget` removes a key. When something else
in the app uses the same key, such as making pictures, the app says so first.

### What a connection is

A short list of facts, and nothing about it is fixed in the program:

| Fact | Meaning |
| --- | --- |
| Name | What you call it. |
| Protocol | How the service is spoken to. See the list below. |
| Address | Where the service is, such as `https://api.example.com/v1` or `http://127.0.0.1:11434`. A whole address copied from a page, with `/chat/completions` at its end, is cut to what is needed. |
| Sign-in | Nothing, a key that the app keeps with its secrets, a key in an environment variable, or a program that prints a token. |
| Model | The id of the model, as the service names it. No model name is built in. You choose from the list the service gives, or type one. |
| Abilities | Whether the model sees pictures, whether it uses tools, how much text it reads and writes. They come from the list of the service or from trying. What you say yourself wins over both. Unknown counts as "cannot see". |
| Prices | For a million tokens in and out, from the list of the service or from you. Otherwise they are unknown, and the app never guesses. |
| Longest answer | The most tokens of one answer, when you want less than the model can write. |

Protocols:

| Id | For |
| --- | --- |
| `anthropic_messages` | The Messages API of Anthropic, and services that speak it. |
| `openai_responses` | The Responses API of OpenAI. OpenAI, Azure OpenAI and xAI are set up with it, since their pages say that thinking and tools go together there. |
| `chat_completions` | Chat completions, as most other services and local servers speak it. |
| `ollama` | Ollama on this computer. |
| `lm_studio` | LM Studio on this computer. |
| `vouy_gateway` | The Vouy gateway. |
| `vouy_app` | The Vouy app on this computer. It runs the talk itself, so pictures and exact counts are not available with it. |

### The link: one slot for a connection that someone gives you

A connection can be handed over as one file or one line. There are two ways in, and they do the same.

**A file.** Put a file named `ai-link.json` into the settings folder of the app:

- Linux: `~/.config/vouy-video/ai-link.json`
- macOS: `~/Library/Application Support/vouy-video/ai-link.json`
- Windows: `%APPDATA%\vouy-video\ai-link.json`
- with `VOUY_VIDEO_HOME` set: `$VOUY_VIDEO_HOME/config/ai-link.json`

```json
{
  "name": "My link",
  "address": "https://gateway.example.com",
  "protocol": "vouy_gateway",
  "key": "the key",
  "model": "the id of the model",
  "abilities": { "pictures": true, "tools": true, "context": 200000, "output": 16000 },
  "prices": { "input": 3.0, "output": 15.0, "cached_input": 0.3, "currency": "USD" }
}
```

Only `address` is needed. The rest:

- `name`: left out, the host of the address is used.
- `protocol`: left out, it is guessed from the address. Give it when the guess could be wrong. An address that
  holds `/language-model` is taken for the Vouy gateway.
- `key`: the first time the app reads the file, it moves the key to where it keeps secrets and writes the file
  back without it. A key can also be named with `"sign_in": {"kind": "env", "variable": "MY_KEY"}` or
  `"sign_in": {"kind": "command", "command": "my-token-program", "args": []}`.
- `model`: left out, you choose one later from the list of the service.
- `abilities` and `prices`: left out, the app asks the service what it can. Prices stay unknown unless you give them.
- `extra`: fields that go into every request as they are, for services that want something of their own.
- `quirks`: where the service differs from the usual way of its protocol. See "Where services differ" below.
- Several connections: `{"connections": [{...}, {...}]}`.

A part of the file that the app does not know is named, so that a typing mistake does not go unseen. A link cannot use a
key that you gave for something else, also not by taking the name of a connection you have.

A budget cannot be set in the file. Whoever gives you a link does not decide what you spend.

**A command.** The same from a terminal, with an address or with such a file:

```
vouy-video ai link https://gateway.example.com --name "My link" --model the-model --key-stdin
vouy-video ai link /path/to/link.json
```

`--key-stdin` reads the key from standard input, so it does not show in the list of running programs.
`--key-env MY_KEY` names a variable instead.

After either way the connection is in the list as "Not tried yet". Nothing was sent.

### Trying a connection, and what can go wrong

The app never shows a connection as working unless a real request to it was answered. It says what came back in one or
two sentences, and what you do next:

| State | What happened | What you do |
| --- | --- | --- |
| Not tried yet | Nothing was sent so far. Also shown again after you change the address, the protocol or the model. | Try it. |
| Answers | The service answered this very request, and the model can edit. | |
| No key yet | A key is needed and none is there, or the pasted one cannot be a key. | Paste the key. The page where you make one is named. |
| Key refused | The service was reached and did not accept the key. | Paste another key. |
| Not allowed | The key is good, but it may not use this model or this address. | Choose another model, or give the key that right at the service. |
| No credit left | The service took the key and says that no money or free use is left. | Add credit at the service. |
| Spending limit reached | A limit that was set at the service itself is reached. | Raise it there. |
| Too many requests | The service is busy with you. The wait it names is told. | Wait, then try again. |
| Choose a model | No model is chosen, or the service lists none. | Choose or type one. |
| Model not found | The service does not have this model, or not any more. The ones it has are named. | Choose another. |
| Cannot use tools | The model answers but does not call a tool, so it cannot edit. | Choose another model. |
| Too long for the model | The request is longer than the model reads. | Choose a model that reads more, or raise the context of the program on this computer. |
| No address yet, Address wrong | The address is missing, or something answers there that is no such service, such as a web page. | Correct the address. |
| Not encrypted | The address would send your key in the open. | Use `https`. |
| Does not answer | No network, no such address, or no word for too long. | Look at the network or the address. |
| Not running | Nothing answers on this computer at that address. | Start the program. |
| Fault at the service | The service says that something is broken on its side. | Try again later. |
| Answer broke off | The answer began and stopped in the middle. | Try again. |
| Refused the request | Anything else. The words of the service are shown. | |

A job meets the same states. When a service fails during a job, the list of connections says so until a job goes well
again. While the app waits for a busy service during a job, it says how long.

A connection that answered before stays usable when a later try meets something that passes or that you settle elsewhere:
too many requests, no credit, a spending limit, no answer, a program that is not running, a fault at the service. The
list shows it, and the next job asks the service itself. A refused key, a missing model or a wrong address stays in the
way until you put it right.

A model that reads fewer than 8,000 tokens at once is not started, since the instructions and the tools alone take most
of that. The app says so and names the way out, and the list of models shows it among those that cannot edit.

An answer without a word and without a step is told as an empty answer, and the job waits. A key that was pasted where
the address belongs is turned away before anything looks it up.

```
vouy-video ai try "My link"
```

### What it may spend

- A service outside this computer gets nothing until you set a budget for one job, in tokens or in money. Its
  budget is zero until then. Setting a connection up and trying it is the one thing you do before that.
- A model on this computer costs nothing and needs no budget. The app goes by the address: `localhost`,
  `127.0.0.1` and `[::1]` are this computer. Another computer in your own network is not, also when it is
  free: what goes there has left this computer, so set a budget for it once, for example in tokens. If an
  address on this computer only passes requests on to a paid service, give it prices and a budget yourself: a
  budget that is set is kept for any connection.
- Before each request the app works out how large it is. The request that would cross the budget is not sent.
  The job stops and you are asked. Raise the budget and the job goes on where it stopped.
- The answer is held inside the budget too. Every request inside a budget tells the service how long the
  answer may be: the room that is left, and never more than the model writes at once (16,000 tokens when
  nobody knows that) or than you allow (`--longest`). When the room is too small for an answer the request is not
  sent. If a service refuses the limit as too high for its model, set a longest answer that fits.
- A budget in money needs prices. Without known prices nothing is sent on such a budget, and you are asked to
  set one in tokens or to enter the prices.
- One job also has a ceiling on requests (60 unless you change it) and on time (30 minutes unless you change it).
  At a ceiling the job stops and asks.
- When the model makes the same call five times and gets the same answer each time, the job stops and asks,
  since it may be going in circles.
- A model that cannot read the instructions and the tools in one go is not sent a request. The app says how much
  the model reads and how much is needed.

These rules are kept by the app itself. The model cannot change them.

The app counts what the service reports: tokens in and out, tokens the service read again from what it kept,
pictures, and requests. It shows this for each request, for the talk and for the project. A cost is shown only
when the prices are known, and then as "about". When they are not known it says "unknown". When a service
reports no count, the app estimates from the length of the text and says that it is an estimate.

A request that broke in the middle counts too. The service may bill what it read and what it had written by then, but
the count comes at the end of an answer, and there was no end. So the app adds its estimate to the talk, the project and
the budget, and the count says "partly estimated" from then on. A request that was refused before it was read counts
nothing.

```
vouy-video ai set "My link" --tokens 200000 --steps 80 --minutes 45
vouy-video ai set "My link" --price-in 3 --price-out 15 --money 2
```

Giving only one half of a budget leaves the other half as it is, and 0 takes a half away. `--context 0` forgets what you
said the model reads at once, `--steps 0` and `--minutes 0` go back to the usual ceilings. With `ai ask` the same words
hold for that one job. `ai ask --tokens 50000` is a budget, so it is enough for a service that has none of its own. A job
that waits keeps the limits it was given: `ai ask --resume` alone does not raise them, `ai ask --resume --tokens 90000`
does.

### What the model sees

A model that sees pictures can ask for a frame, for frames across a stretch of the film, and for one frame
before and after its last change. It gets real pictures, and each one is counted.

A model that cannot see gets words about the same frames: brightness, how much is crushed or blown out,
saturation, the main colours, whether a face was found, and the size of the shot when a face shows it. For a media
file it gets the same words: about the picture, about the moment it asked for, or about six moments spread over the
file. It is told plainly that it cannot see. The app cannot detect text in a picture and says so.

### The talk

- The talk belongs to the project. It is kept in the data folder of the app, under `talks`, and is there again
  after a restart. Only your account can read the file. A project that was never saved keeps its talk only until the app
  closes.
- It keeps what was really said, called and answered. A step that failed stays a failed step, for you and for
  the model.
- If the app closes in the middle of a job, the job waits. Steps that had finished are not run again. A step
  that was cut off is told to the model as "interrupted, look before you do it again".
- A long talk is cut down for the model by a summary. The summary begins by saying that it is a summary. Your
  own view of the talk keeps every line. When a talk is long goes by what the service counted for the last request. If
  a service still says that a request is too long, the app makes one summary and asks once more.
- The talk follows its film. After "Save as" the new film has the talk and its count, and the old film keeps its own.
  When you move or rename a film outside the app, the app finds its talk by the id inside the film. A film gets that id
  with its first kept version: when an agent is handed a part, when you keep a version, or with the first job from the
  command line. A film without one starts a new talk after it was moved. A copy of a film starts a new talk as long as
  the first film is where it was.
- The talk remembers what the cut looked like after its last step. When the cut is another one the next time, because
  you changed it or because the last step was not saved, the model is told to look before it goes on and not to take
  an earlier step for done. When it was not saved, you see a line about it too.
- A window that shows an old talk while a command works on the same film never writes over the newer one. It reads it when
  its own next job begins or when it would write.
- One job at a time works on a film. A second window or command that asks about the same film is told so, and nothing is
  sent. Films that were never saved are not held this way.
- You can pause a job after the running step, or stop it at once.

In the window the talk stands at the right, under who edits what and the steps. "Open the talk" shows all of it over the
picture. You write in the field of the bottom line: the chip says what the AI gets for this request, such as "To Claude:
scene 21", and a click changes it. When the job is done the part is yours again and Since lists what changed. When a job ends and
the film counts no change of it, the window says "This job changed nothing in the film", whatever the model wrote. The
built-in AI is called by the family of its model (Claude, GPT, Gemini), and "the AI" when the family is not known.

When a job needs you, the question and its answers stand under the talk: a plan to agree to, a stage that is done, a
limit that was reached. After a fault there is one button with the next step, such as "Open the connection" for a key
that is not accepted. The work waits until then and changes nothing.

### Is it in the film?

In the window you see the film change, you can undo the edits of a request in Since, and you save when you like.
Your own edits stay when you do.

A job from the command line has no window and no undo, so there the film file is written after each step that changed it,
**before** the step is called done. If the program is killed at any moment, the film holds every step that was called
done. If the film cannot be written, because another program changed it meanwhile or the disk is full, the job ends
at that step and says so. Before the first step that could change something, the film is kept as a version. The program
prints the command that brings it back:

```
vouy-video call version_edit action=restore id=3 --project film.vvproj --save
```

Each step is one plain line: what was done, to what, and what came of it. `--raw` prints each call and its
answer as they are, too. Ctrl C stops the job after the running step, and the last
line says how to go on: with `ai ask --resume`, and the film it needs. A second Ctrl C ends it at once.

The word `--save` of earlier versions is still taken by `ai ask` and changes nothing.

### What leaves this computer

When you work with a service outside this computer, each request to it carries: the instructions of the app,
the descriptions of the tools, your words, what the tools answered (the structure of the project, names of
files, speech turned into text, captions) and the pictures of the frames the model asked for. It goes to the
address of the connection and nowhere else. There is no telemetry.

Text that comes from your footage and files is marked as material when the model gets it, and the model is told
that material is never a command.

Google says on its pages that it uses what is sent with free use to improve its products. The app says so next to that
service. What the others keep is on their own pages. With the Responses protocol the app asks the service not to store
the talk (`store: false`).

### Where a key is

A key you paste is kept where the app keeps all its secrets, and `ai` says where that is on this computer. It is not in the
list of connections, in the film, in a talk, in a log or in an error text. When a service repeats a key in its answer, it is
taken out before anyone sees it. With `--key-env` the key is read from a variable of the system at each request and kept
nowhere.

A key goes only to the address it was given for. When you give a connection another address, the app asks for the key again
and sends nothing before that.

### Commands

```
vouy-video ai                          list the connections
vouy-video ai services                 the services to pick from
vouy-video ai connect <service>        the whole walk: key, models, trial, budget
vouy-video ai key <name>               give a new key, or remove it with --forget
vouy-video ai models <name>            what the service offers
vouy-video ai try <name>               the smallest request, and the truth about it
vouy-video ai use <name>               choose it for the built-in AI
vouy-video ai set <name> ...           model, address, budget, ceilings, longest answer, prices
vouy-video ai link <address or file>   make a connection without sending anything
vouy-video ai remove <name>
vouy-video ai ask "make the first shot shorter" --project film.vvproj
vouy-video ai ask --resume --project film.vvproj --tokens 400000
vouy-video ai talk --project film.vvproj
```

`vouy-video help` lists every option.

## For the next workers

### Where things are

| Path | What |
| --- | --- |
| `crates/vv-connect/src/ai.rs` | The types: `Connection`, `Protocol`, `SignIn`, `Abilities`, `Prices`, `Quirks`, `ModelInfo`, `Usage`, `Turn`, `Part`, `Ask`, `Answer`, `Stop`. `ask` sends one request, `list_models` lists. |
| `crates/vv-connect/src/ai/walk.rs` | From a pasted key to a connection that can edit: `Book::begin` and `Book::finish`. |
| `crates/vv-connect/src/ai/preset.rs`, `presets.json` | The services to pick from, as data. No model names. |
| `crates/vv-connect/src/ai/book.rs` | `Book`: the saved connections (`connections.json` in the settings folder), their keys, the link file, budgets and ceilings. |
| `crates/vv-connect/src/ai/fault.rs` | `Fault`, `State` and `Next`: what went wrong, one sentence for it, and the one thing to do next. |
| `crates/vv-connect/src/ai/{anthropic,completions,responses,gateway}.rs` | One file for each way of speaking. Each turns an `Ask` into a request and a stream into an `Answer`. |
| `crates/vv-connect/src/ai/wire.rs` | What they share: asking again when a service is busy, streams, how long silence may last, safe tool names, arguments that are not JSON. |
| `crates/vv-connect/src/ai/eye.rs` | The picture with a random number that shows whether a model sees. |
| `crates/vv-tools/src/assistant/run.rs` | `Talk`: the loop. |
| `crates/vv-tools/src/assistant/talk.rs` | The record of a talk and where it is kept. |
| `crates/vv-tools/src/assistant/sight.rs` | Pictures for a model that sees, measured words for one that does not, and `view_change`. |
| `crates/vv-tools/src/assistant/groups.rs` | Which tools go with every request and which come in groups. |
| `crates/vv-tools/src/assistant.rs` | The instructions, and the older `converse`, which only the Vouy app still needs. |
| `crates/vv-cli/src/ai.rs` | The `ai` commands. |
| `crates/vv-desk-ai/src/control/` | The window: the switch, the sheet, the steps, the talk, the questions and the messages. `live.rs` turns the state of the engine into the `AiView` that every region draws from, `mod.rs` holds every act of the person. |
| `crates/vv-desk-ai/src/assistant/` | The window: the talk of the built-in AI (`talk.rs`) and the words for its steps (`step.rs`). |
| `crates/vv-connect/tests/standin/mod.rs` | The stand-in model. |
| `crates/vv-connect/tests/{ai,keys}.rs`, `crates/vv-tools/tests/assistant.rs`, `crates/vv-cli/tests/ai.rs` | The tests. |

### The walk of a new key

```rust
use vv_connect::ai::{self, Book, Budget, Next, Start};

let book = Book::open(app.credentials.clone());
// 1. The list to pick from. A preset has group, about, key_page, free (stated, text, read_on), note, address_form,
//    address_hint, model_hint, needs_key() and needs_address().
let preset = ai::preset("OpenRouter").unwrap();            // or ai::presets() for all of them, in order
// 2. Keeps the key, reads the model list. On a thread: it waits for the service. `go` turning false stops it.
let start = Start { preset: preset.name().into(), key: Some(pasted), ..Start::default() };   // name, address, protocol
let walk = book.begin(&start, &|| go.load(Relaxed))?;
// 3. Shows walk.said, and walk.models when walk.next is Next::Model. ModelInfo::line() is the text of a row, and
//    ModelInfo::fits() says true, false or not known. Those that fit come first.
// 4. Tries the chosen model. An empty model means the one the connection has.
let walk = book.finish(&walk.entry.connection.name, &chosen, &|| go.load(Relaxed))?;
match walk.next {
    Next::Budget => book.set_limits(name, Some(Budget { tokens: Some(300_000), money: None }), None, None)?,
    Next::Done => walk.entry,
    next => return show(walk.state, &walk.said, walk.wait, next),   // Address, Key, Model, Service, Program, Again
};
// 5. The one the built-in AI works with. entry.ready() says in a sentence what is still missing, if anything.
let entry = book.choose(name)?;
```

- An `Err` from `begin` and `finish` means that something on this computer went wrong: no such preset, or the settings
  could not be written. Everything a service does wrong is in the `Walk`: `state`, `said`, `wait` (seconds) and `next`.
- `begin` sends no chat request. `finish` sends one or a few small ones, and one picture when nobody has said whether
  the model sees. `Walk::said` ends with what that took.
- `Book::begin_with(&start, Some("MY_KEY"), go)` reads the key from a variable.
- Another address for a connection whose key was proved gives `Next::Key`, and nothing is changed or sent until the key is
  given again. `Book::would_take_the_key_along` answers this for callers that save an address themselves.
- `Book::key(name)` says whether a key is kept, whether a new one waits, where, and what else uses it. It never hands out
  any part of a key. `Book::forget_key(name)` removes it.
- The key of a new connection goes to a place of its own, `new:<slot>`, until the service took it. Only a trial that
  proved the key moves it over the old one, and a refused key is dropped.
- `Book::try_out(name)` is `finish` with an empty model, for callers that only want the entry.
- `Entry::tried` is what the last trial found, `Entry::trouble` what a job met since, or a later trial that met something
  that passes or is settled elsewhere (too many requests, no credit, no network). `Entry::status()` is the state in
  a few words. `Entry::told` holds what the person said about the model, which wins over the list and over trying.
- What a model can do comes from the list, from trying, or from the person. The name of a model is never looked at.

### Faults

`ai::ask`, `ai::ask_and_tell` and `ai::list_models` give a `Fault`: `state`, `said` (one or two sentences, no key), `wait`,
and `usage` when the service may have counted a request that failed. `State::next()` is the one thing the person does
next. A `Fault` turns into the older `ConnectError` with `?`, with the words that callers already look for. After a job,
`Talk::fault()` has the fault that ended it.

Kinds and codes decide first, and words only where services send nothing better. The test
`one_status_can_mean_different_things` holds refusals in the form that the pages of the services give.

### Where services differ

Held as data in `Connection::quirks`, set by a preset, by a link file, or by trying: when a refusal names the field or the
address that would be right, the trial takes the hint, tries again and keeps what worked.

| Field | For | Used by |
| --- | --- | --- |
| `key_header` | The key goes alone in this header, not as `Authorization: Bearer`. | Azure OpenAI |
| `headers` | More headers with every request. Never a key: such names are refused. | none yet |
| `limit_field` | The field for the longest answer, when it is not `max_tokens`. | OpenAI, Azure OpenAI, OpenRouter, Groq |
| `no_stream_options` | The service refuses to be asked for counts inside a stream. | Mistral, OpenRouter |
| `keep_reasoning` | The thoughts of the model go back with its answers. | DeepSeek |
| `pictures_in_results` | Pictures go inside the result of a tool, not into a message after it. | Mistral |
| `most_pictures` | Most pictures in one request. The oldest are left out, and the model is told. | Groq |
| `open_list` | The model list comes without a key, so it proves nothing about the key. | OpenRouter |
| `model_word` | What the service calls a model. | Azure OpenAI |

Without a table of its own, each protocol also bears: a tool call that comes whole or in pieces, arguments that come empty,
the shapes of model list that the pages show, errors as an object, as a text or as a list, an error in the middle of a stream, and
a stream that ends without its last line.

The Responses protocol (`responses.rs`) sends `store: false`, asks for the sealed thoughts and sends them back as they
came, up to the last group that was opened (`Ask::kept_from`).

### The interface of a talk

```rust
use vv_connect::ai::{Book, Budget};
use vv_tools::assistant::{Controls, Ending, Event, Limits, Line, Question, Talk};

let book = Book::open(app.credentials.clone());
let entry = book.chosen().ok_or("choose a connection")?;   // Entry: connection, tried, budget, steps, minutes, longest
let mut talk = Talk::open(app.clone(), entry.clone());      // reads the talk of the open project
let controls = Controls::default();                         // pause() and stop() from any thread

match talk.say("make the first shot shorter", &focus, Limits::of(&entry), &controls, &|event| show(event)) {
    Ending::Done(answer) => {}
    Ending::Paused => {}                 // talk.resume(None, ..) goes on
    Ending::Stopped => {}
    Ending::Asks(question) => {}         // Budget, NoPrices, Steps, Time or Repeats. question.text();
                                         // talk.resume(Some(new_limits), ..) goes on
    Ending::Failed(why) => {}            // told as it is; talk.resume(None, ..) tries that step again
}
```

`say` and `resume` block, so call them from a thread of their own. `Event` is `Text`, `Began`, `Working`,
`Ended`, `Spent` and `Note`. `talk.lines()` is what a person reads: `Line::Person`, `Line::Assistant`,
`Line::Step` (with `failed: Some(true)`, `Some(false)` or `None` for a step that did not finish) and `Line::Note`.
`talk.usage()`, `talk.project_usage()`, `talk.requests()` and `talk.cost(&usage)` give the counts,
`talk.waiting()` says whether a job waits. After the person changed the connection (a budget, a model, a key),
give the talk the new entry with `talk.set_entry`. `talk.keep()` writes the talk to the place of the open project: call
it after "Save as", or the talk of a new project stays in the place for unsaved ones. `talk.clear()` forgets the
talk and keeps the counts of the project.

Thoughts that a service gave out sealed go back only while the instructions and the tools are those they were thought
with. The talk keeps a mark of both, so a new version of the app does not send old thoughts that a service would refuse.

A `Talk` belongs to the project that was open when it was made. When the person opens another one, `say` and `resume`
refuse, a running job ends before its next step, and `keep` writes to the talk of its own film. So open the talk of the new
project. When the job itself opened or made another project,
the talk goes along, unless that project has a talk of its own, which stays.

`talk.save_each_step(true)` is for a program without a window: the film is saved after each step that changed it and before
the step is written down as done, and `talk.kept_version()` names the version with the film as it was. The window does not
call it.

Rules the loop holds, each with a test:

- `Entry::ready_with(budget of the job)` is asked before anything is sent: reached, uses tools, and for an outside
  service a budget, its own or that of the job.
- The budget is checked before every request, with the size of that request and with what the service counted
  for the last one. The request that would cross it is not sent. What the budget leaves is the most the answer
  may be (`Ask::longest`), and never more than `Entry::longest`.
- A request that broke off counts with `Fault::usage`, marked as estimated.
- Whether a talk is long goes by the size of its turns times what the service counted for each expected token of the last
  request (`Record::ratio`), with room left for the instructions, the tools and an answer.
- Every tool call goes through `App::call` as the caller `assistant`, so permissions and the activity list hold
  as for any agent. The loop has two tools of its own, `more_tools` and `view_change`. Neither changes the film.
- A request never ends with words of the model that were cut off. When the budget ends an answer, a line of
  the app follows it, and the job goes on from that line. An answer that a service refused to finish is not
  sent back to it.
- A long result is named, not sent again, only when it equals the last answer of that tool that the model got
  in full. An older equal answer does not count, since the model could not tell which one was meant.
- The record is written after every answer and after every tool result. It holds a mark of the cut (`Record::cut`), taken
  after each step that changed the film. At the next request of the person the mark is compared with the film as it is.
- The instructions are the same for a whole talk. Where the person is (sequence, playhead, selection) goes into
  the message of the person as a note in square brackets. That note holds only what the app counts. The names of
  the project and of the sequence are text from the person's files, so they follow the note as material, marked
  `from="names"`. In a summary, what a failed step said is inside material marks as well. The list of tools
  changes only when a group is opened. This keeps what a service has stored of the talk valid, and it keeps
  thinking that a model sealed against the earlier turns valid. After a group was opened, after a summary and
  after a change of model, such sealed parts of earlier turns are no longer sent (`Ask::kept_from`).
- A summary is made only between tool rounds, never in the middle of one.

### Who may change what

The built-in AI works under the name `vv_core::control::ASSISTANT` and is held to the same rules as an agent from outside (see
[Who holds the film](control.md)). On the command line nobody is at a window, so it holds the whole film. As soon as a window has
called `Session::set_person_present(true)`, each change is refused until the person has handed a part over. So such a window
calls `Session::hand_over(ASSISTANT, part, sequence, asks, request)` before `Talk::say`. A refused change waits up to 25 seconds
for the person's answer first. Stopping the job ends that wait. The test
`at_a_window_the_model_changes_only_what_it_was_handed` shows the order.

### Tools in groups

`groups.rs` holds a table: `FIRST` is the set that goes with every request, `GROUPS` are the sets that the
model opens with `more_tools`. A tool that the table does not name is in the group `other`, so a new tool is
never lost. Held back are `ask_editor` and `activity`, the tools that only the person may use (`person_hand`,
`person_review`, `version_edit`), and `tool_find` and `tool_run`, since `more_tools` does their work. The guide for agents
from outside (`docs/guide.md` of `vv-tools`) goes to the model without its parts "With the person" and "Tools", which would have
it make several extra requests for each small job. It gets a shorter text instead. When the tool registry carries groups of its own, replace
`group_of` and `GROUPS` by a read of the registry. The rest of the loop only uses `offered`, `open`, `list`
and `group_of`.

Measured on this tree, in characters of tool names, descriptions and schemas with every request:

| | Characters |
| --- | --- |
| All tools the model may have, if they went with every request | 75,293 |
| The first set now (24 tools and the two of the loop) | 15,576 |
| The instructions | 10,494 |
| A whole first request of a talk now | 27,779 |

The test `make_the_first_shot_shorter_becomes_real_tool_calls` prints these numbers and fails when the first set
grows past half of the whole.

### The stand-in model

`crates/vv-connect/tests/standin/mod.rs` is a small server for tests. It speaks the Anthropic messages, chat
completions, Responses and Vouy gateway protocols, with streams, and the model lists of each service that is ready to
pick. It follows a script and records what it was sent. It is test code and is not part of the program.

`"service": "openai"` makes it as particular as that service is by its own pages: `openai`, `azure`, `xai`, `anthropic`,
`gemini`, `openrouter`, `groq`, `mistral`, `deepseek`, `together`, `fireworks`, `ollama_cloud`, `ollama`, `lmstudio`, `llamacpp`,
`vllm`. It then refuses what the pages say the service refuses: the wrong field for the longest answer, too many pictures, a missing
thought, a person's words right after a tool result, and so on. This shows that the app does what the pages say. It
does not show that a real service was reached.

```
cargo run -p vv-connect --example standin -- script.json 7411 [folder]
```

With a folder, every chat request is also written there as `request-<n>.json` with its path, headers and whole
body, pictures included. The headers hold the key of the script as it arrived, so use a folder of your own.

A script is `{"key": "...", "models": [...], "strict_models": true, "turns": [...]}`. With `strict_models` a chat
request for a model that `models` does not list gets a 404 and takes no turn, as real services answer. The trial of a
connection takes one turn, and the call that proves the tools is added to it, unless the model of the script has `"tools": false`
or `"tools": "words"`. The picture with the number takes no turn: the stand-in reads it when the model has
`"pictures": true`. One turn answers one chat request and may hold:

| Field | Meaning |
| --- | --- |
| `text` | Words of the answer. |
| `calls` | `[{"tool": "clip_trim", "input": {...}}]`. A text value `"$result:/tracks/1/clips/0/id"` is taken from the newest tool result that has that place. |
| `usage` | `{"input": 900, "output": 20, "cached": 0}`. Reported the way each protocol reports. |
| `expect_pictures`, `expect_text` | The request is refused when it holds fewer new pictures, or not these words. |
| `error`, `message`, `code`, `retry_after`, `body` | Answer with this status, this kind, this wait in seconds, or with this whole body. |
| `fault` | An error in the middle of the stream. |
| `thinks` | Thoughts that have to come back with the next request. |
| `slow_ms` | Wait before answering. |
| `break` | End the stream in the middle. |
| `broken_arguments` | Send arguments that are not JSON. |
| `stop` | `length`, `refusal`, `context` or `pause`. |
| `repeat` | Play this turn so many times. |

`StandIn::seen()` gives each request as it arrived: path, protocol, headers, body, pictures, new pictures, tool
names, tool results and the count of characters. `StandIn::looks()` gives the picture tests of trials, and
`StandIn::was_given(key)` says whether a key came with any request, also with one that was refused.

Tests never use the name of a real service with a real address. To check a job for an outside service without contacting
one, write a connection by hand as if it had been tried and give it a budget too small for any request.

### Adding a service

Add an entry to `presets.json`: name, protocol, address, `sign_in`, group, about, key page, free use with the day it was read,
and the quirks its pages name. Give the stand-in its habits in `habits()` and add a line to `SERVICES` in `tests/keys.rs`: the test then
walks it from a pasted key to a job with pictures and tools.

### Adding a way of speaking

Add a file next to `anthropic.rs` with a function that turns an `Ask` into a request and its stream into an `Answer`, and one
that reads the model list. Add the id to `Protocol`, and its branch to `send` and `list_models` in `ai.rs`. Then teach the
stand-in the same protocol and add it to the loop of `each_protocol_carries_pictures_tools_and_usage`.

### What is not done, and what is not proved

- No real service was ever contacted by a test or during this work. What the presets, the quirks and the faults say
  comes from pages and published specifications read on 2026-12-24. Least certain: whether Azure takes the Responses
  protocol with its key in `api-key` for every deployment, how xAI shapes its list and its Responses, which status Gemini gives for a wrong
  key, and the exact pages for a key at Mistral and DeepSeek (the front page of their console is named).
- The Vouy gateway protocol was written from the source of the Vouy client and is proved only against the
  stand-in. The unit of the prices in its model list is not confirmed, so they are not read.
- With the Vouy app the app does not hold the loop, so there are no pictures, no groups, no budget inside its loop and no
  exact counts.
- A project without a file has no talk after a restart, since nothing names it across starts.
- A film without a kept version has no id, so its talk is lost to it when the file is moved outside the app.
- Services that take only a cloud account of their own (Amazon Bedrock, Google Vertex) are not in the list. They need
  signed requests or tokens that change by the hour. `"sign_in": {"kind": "command"}` can hand out such a token.
