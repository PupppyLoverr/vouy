# Who holds the film

This page says how V-O-U-Y VIDEO decides who may change a film: you, the built-in assistant, or an agent that connects from outside. The first part is for a person. The second part lists the types and functions that hold these rules, for whoever builds on them.

## The model in plain words

**You always hold the film.** You can edit everything at any time. Nothing an assistant or an agent does can lock you out.

**An agent changes only what you hand to it.** You can hand over the whole film, one scene, some tracks, a range of time, or some tracks within a range of time. Two agents never hold the same part. When an agent tries to change anything outside its part, the whole change is refused and the agent is told in one sentence what it holds. A change that has no place on the timeline, such as the name of the film or its settings, counts as the whole film. A marker lies on no track, so it needs a part that holds every track at its time. A trial run is held to the same rule: it is refused with the same sentence, and it asks you nothing. A job that edits when it ends, such as stabilising or following a movement, edits as the agent that started it. Giving a media item another file changes the picture wherever it is used, so it counts as the whole film. Reading the film is always free.

**A held part may grow and shrink.** An agent that holds a scene can make it longer or shorter: trim with a ripple, insert a shot, take one out, change a speed. The scenes after it then move along, and that counts as inside its part. The rule is: a change is inside the part when everything outside keeps its content, its order and its distances, and what comes after the part moves as a whole by one amount. The app compares the film before and after to find out. It does not trust the name of the command. Anything that would change something outside beyond that one common move is refused as a whole, and the sentence says what it was:

- Music that begins before the ripple and runs on past the end of the scene would stay while the picture after the scene moves. That is refused, and the music clip is named. Music that begins after the frame at which the ripple works moves as a whole, so it is fine. So is music that ends inside the scene, as long as it still ends there afterwards. When the scene gets so much shorter that the music would run on into what comes after it, or start in what comes before it, the edit is refused and the clip is named.
- A clip on a locked track, or on a track that does not move with the others, that lies after the scene would stay. Refused. Such a clip before or inside the scene is no obstacle.
- A transition at the border belongs to both sides. It may move with its cut. A change that takes it away, shortens it or adds one there is refused.
- Markers, notes and scene borders after the part move along. A note of someone else inside the part may move with its place, and its words stay theirs. A marker or a note in time that is cut out lies at the cut afterwards.
- A shot that goes in at the first frame of the held scene belongs to that scene. When the person does the same, it belongs to the scene before, as ever.

The same holds for a part given as a range. The range ends where its footage ends now. When nothing lies after a range, as at the end of the film, it grows with whatever the agent puts there. An agent with the whole film can also ripple before a scene that you took back: that scene then moves as a whole. A part made of tracks cannot grow in this way, because the other tracks would not keep their distances. An agent whose part moved because another one grew is told so with its next answer.

**A clip that shows another sequence.** A change inside a title or a compound clip counts as a change of every clip that shows it. When a clip outside the part shows it too, the change is refused, and so is a ripple. So an agent cannot put a sequence that no clip shows yet into a clip, unless it made that sequence or holds the whole film: otherwise it could take a sequence of yours by showing it in its own part.

**Your edit wins.** When you edit inside a part that an agent holds, your edit is done at once. What you touched is yours again: the scene around your edit if the film has scenes, otherwise the clips you touched and the time they cover. A clip that you cut or change counts with its whole length. So a cut through music or a look that runs under the whole film takes back every scene below it: select the clip that you mean before you cut. The agent keeps the rest of its part. It is told why when its next change there is refused, and it reads what you did with `work_status`, `wait`, `work_ask` and `work_tell`.

**You can pause and take back.** A paused agent changes nothing and loses nothing. Resume lets it go on. Take back makes a part yours again, and one act takes everything back from everyone. What an agent finished stays in the film. Its drafts go, because a draft was never part of the film.

**You choose how often it asks.** For each hand-over: at every stage, at the start and the end, or never. The agent tells its plan as a short list of stages. With "at every stage", its next change after each stage waits for your yes. With "at the start and the end", the plan waits for your yes, and after the last stage the part is yours again, so more work needs your yes too. Your yes is to the plan you saw: when the agent tells another plan afterwards, its next change waits for your yes again. A stage that waits for your yes cannot be marked as done. The app holds this, not the good will of the agent. What the app cannot know is when a stage is over: with "at every stage" an agent that never says that a stage is done works on under the yes to its plan, and you see that in its list of stages.

**A new agent holds nothing.** Its first try to change the film changes nothing and raises one question for you: which part, and how often it should ask. The answers offered come from your settings. You can also hand a part to an agent before it connects: say that it is new, and it takes the part up when it comes with a key that you made under that name. A name that nobody has is otherwise taken for a slip of the pen, and the answer lists the agents that are known. A name alone proves nothing: only a key says that an agent is the one you trusted before. The window marks an agent without a key as "not proven", and shows one that takes the name of the built-in AI with "(outside)" after it. When the program of an agent is closed, the window says that it is not connected and no longer that it edits or asks. The part stays with it until you take it back. An agent without a key cannot take it up again: when it returns it is a new agent and asks anew.

**Without a window nobody is there to ask.** When the program runs alone as a server, whoever started it holds the whole film and nothing asks.

**A version before every job.** At each hand-over the film as it was is kept with a name and a time. Versions live in the app's data folder, not in the project file, and survive a restart. The 20 newest are kept, up to 256 MB for one film. You can compare a version with the film, and bring back all of it or a part of it. Each of these is one step that you can undo.

**Since.** Every change an agent made since a hand-over is listed with its scene, its kind and its frames. The agent can mark a change as "not sure" and say why. You can keep a change, ask about it, or undo it. Undo brings that place back from the version as one step. When a change cannot go back alone, the app says why and changes nothing: you edited the same place later, another change of the same hand-over lies partly on that place, another agent changed it in a later hand-over, the film was moved in time since, or the change has no place on a track. A change that moved the film itself, such as a ripple trim, goes back while it is the latest step of all. Changes of the same hand-over that lie wholly inside the place go back with it and are marked as undone. All changes of a hand-over go back together in one step. When some of them moved the film, that needs that nobody else made a step since. In the window Since is the right column of the whole film (Ctrl+Shift+H). When a change cannot go back alone, it names the change that stands on it and offers to undo both, or to keep both. When you take an undo back, the changes are in the film again and count as they did before. "Play what changed" plays only the changed places, with two seconds before and after each. Below the changes stand the kept versions: look at one beside the film, or go back to it. The film as it was before you went back is kept as a version too.

**Undo is yours.** Your undo and redo act on your own steps. An agent can undo only its own latest steps. When a later step of someone else changed the same thing, a step cannot go back alone and the app says so. The same goes for a step that moved the film under a later one: two agents in neighbouring scenes take their ripples back in the order last to first.

**Notes.** You can leave a note at a frame. The agent that holds that frame is told with its next answer and can answer under the note. An agent can write a note where it holds anything at that frame, and changes only its own notes. Notes belong to the film and are saved with it.

## For builders

The rules are in `crates/vv-core` and know nothing of files, windows or networks. `crates/vv-engine` joins them to the open project, to kept versions and to events. Every edit goes through one private function of the editor, `land`, and every undo and redo through `undo_by` and `redo_by`. These are the places where the rules are held.

### vv-core, `control`

| Name | What it is |
| --- | --- |
| `ASSISTANT` | The name under which the built-in assistant edits. The person is `editor::PERSON`. |
| `Agent` | Someone who is not the person: id, unique name, colour 1 to 8, `proven` when a key named it, `connected`. |
| `Part` | What can be handed over: `Film`, `Scene`, `Tracks`, `Range`, `TracksInRange`. |
| `Asks` | How often an agent stops for a yes: `EveryStage`, `StartAndEnd`, `Never`. |
| `Gets`, `Defaults` | The person's settings for a hand-over that they did not spell out. |
| `Stage`, `StageState` | One line of an agent's plan: done, now or next. |
| `WorkState` | `Editing`, `Paused`, `Asking`, `Done`, `TakenBack`. |
| `Now` | Where an agent works: sequence, frame, track, clip, a few words. |
| `Planned` | A clip an agent means to make. A draft, not part of the film. |
| `Question` | A question with offered answers. `gate` is true for the yes that a change waits for. |
| `Request` | An agent asks for a part. Answered with a hand-over or with "not now". |
| `Reach` | How the person can be asked: `Nobody`, `Command` (a command line that works in their name), `Window`. |
| `FILM_STAGES`, `Agreed` | The six stages of the plan `film`, and what the person said yes to. |
| `Job` | One hand-over from its start to its end, with stages, changes and the film as it was. |
| `Change`, `Verdict` | One change by an agent in one scene, and what the person said about it: open, kept, undone, asked. |
| `Change::moved_by` | How many frames everything after the change moved with it. 0 when nothing did. |
| `find` | The agent a person means by a name. An unknown name gives a sentence with the known ones. |
| `Hole` | A scene or a stretch of a track inside a held part that the person edited. |
| `AtWork`, `Piece`, `View` | What a window draws: every agent with a hand-over, what it holds now, open requests, known agents. |
| `Since` | The changes of one hand-over, counts by kind, and the scenes the person edited. |
| `Since::play_ranges` | The stretches to play for "play what changed". |
| `CHANGES_KEPT`, `Since::dropped` | A hand-over lists up to 5000 changes. Older ones leave the list and are counted here. |
| `words` | A part as a phrase, such as "scene 2, 'Night' (00:00:08:00 to 00:00:16:00)". |
| `Control::set_present` | Says whether a person is there. Without one nothing is held and nothing asks. |
| `Control::set_defaults` | Sets what a hand-over gets and how often it asks when the person does not say. |
| `Control::admit` | The one way in for an agent. A key that the caller has checked finds the same agent again. |
| `Control::expect` | Makes an agent known before it connects. |
| `Control::gone` | Marks an agent as not connected. |
| `Control::hand_over` | Hands a part to an agent and keeps the film as it is. Refused when it meets another agent's part. |
| `Control::ask_for`, `refuse` | An agent asks for a part in words. The person's "not now". |
| `Control::pause`, `resume` | Stops and restarts an agent's changes. Nothing is lost. |
| `Control::take_back`, `take_back_all` | Makes a part, or every part, the person's again. Returns sentences for the person. |
| `Control::hand_back` | Gives a part that was taken back to the same agent again. |
| `Control::approve`, `set_asks` | The yes that a change waits for. A new choice of how often to ask. |
| `Control::tell_stages`, `stage_done`, `finish` | The agent's plan, the end of a stage, the end of its work. Another plan after the person's yes waits for a yes again. |
| `Control::set_now`, `plan_clips` | Where the agent works and the drafts it shows. |
| `Control::ask`, `answer` | A question of the agent and the person's answer. |
| `Control::remark` | Marks a change as "not sure" and says why. |
| `Control::take_messages` | What happened since the agent's last answer, in plain words, each sentence once. |
| `Control::waits` | True while only the person can let the agent go on. |
| `Control::holds` | What an agent holds, as a phrase. |
| `Control::working_sequence` | The sequence an agent works in when it names none. |
| `Control::judge` | Says whether a change may land. Called by the editor for everyone but the person. When the change is not inside the part as it stands, `control/grown.rs` asks whether it only made it longer or shorter. |
| `Control::view`, `since` | The state for a window. |
| `Control::looked`, `set_verdict` | The person has seen the changes. Their word on one change. |
| `Control::remember`, `reset` | Puts back hand-overs that were written down. Starts over for another film. |

### vv-core, other parts

| Name | What it is |
| --- | --- |
| `touch::between` | What differs between two states of the film: stretches of tracks, whole tracks, frames, or the whole film. Every rule reads this. |
| `touch::account` | The same as a short account for whoever read the film before: what was made, changed, moved and removed, with new places. |
| `touch::kept` | Whether everything outside a stretch stayed as it was or moved along as a whole. The rule of a part that grows. |
| `touch::Touch`, `Rect`, `Shift` | The answer: `rects`, `tracks`, `new_tracks`, `frames`, `said` for notes, `whole`, and `moved` for a ripple edit. |
| `merge::carry` | Makes the change between two states on a third one, or names what stands in the way. Used to take one step back while later steps stay. |
| `restore::part`, `restore::whole` | Brings tracks between two frames, or the whole film, back from an older state. |
| `Editor::control`, `control_mut` | The rules of this editor. |
| `Editor::hand_over` | `Control::hand_over` with the film as it is now. |
| `Editor::judge` | A trial run of commands against the rules. Changes nothing. |
| `Editor::undo_by`, `redo_by` | Takes back or brings back the latest step of one author. Refused with a sentence when it cannot go alone. |
| `Editor::undo`, `redo` | The same for the person. None when there is no step or it was refused. |
| `Editor::undo_change`, `undo_job` | The person takes back one change of an agent, or all of a hand-over, from the film as it was. One step. |
| `Editor::restore_part`, `restore_whole` | A part or all of an older state comes back as one step of the person. |
| `Editor::stamp` | Gives the film its id for kept versions. Undo keeps it. |
| `EditError::Outside`, `Paused`, `Waits` | Why a change was refused: outside the part, paused, or waiting for the person. |
| `Outcome::rippled` | True when a command moved everything after a frame. |
| `Outcome::blocked` | What was in the way of a ripple: the clip, its track, the frame, how far all of it moved and why. A ripple stops there, so that picture and sound stay in step. |
| `Command::GoOn` | Runs a command whose ripple goes on past what is in the way. What has no room then comes late. |
| `query::out_of_step`, `Command::PutInStep` | Linked clips that are apart and by how many frames, and the way back: the one that nothing else holds moves. |
| `Note`, `NoteAnswer`, `Sequence::notes` | Words at a frame with answers. Saved with the film. |
| `Command::AddNote`, `AnswerNote`, `UpdateNote`, `RemoveNote` | The commands for notes. The app writes the author. |
| `Project::uid` | The id of the film for kept versions. Empty until one is kept. |

### vv-engine, on `Session`

| Name | What it is |
| --- | --- |
| `Event::Control` | Who holds what changed, or what an agent shows about its work. |
| `set_person_present`, `person_present` | A window calls this once with true. |
| `set_reach`, `reach` | How the person can be asked. |
| `tell_film`, `approve_question`, `send_back` | The plan of a whole film, the yes to one question by its number, and a treatment that goes back with the person's words. |
| `keep_within` | Narrows a hand-over to one scene and widens it again. For the app only. |
| `keep_scene` | Keeps one scene in place of its older version. These versions, and one for each stage, are not counted among the 20. |
| `job_of`, `waits` | The hand-over of an agent, and whether it waits for a yes. |
| `set_control_defaults`, `control_defaults` | The person's settings for a hand-over. |
| `admit`, `expect_agent`, `agent_gone` | The place to plug in the key of an agent. |
| `hand_over` | Hands a part over and keeps a version. Returns `Handed` with the ids of both. |
| `grant`, `refuse` | The person's answer to an agent that asked for a part. |
| `pause`, `resume`, `take_back`, `take_back_all`, `hand_back` | The person's acts. |
| `approve`, `set_asks`, `answer` | The person's yes, a new choice, an answer to a question. |
| `ask_for`, `tell_stages`, `stage_done`, `finish`, `set_now`, `plan_clips`, `ask`, `remark` | What an agent tells. |
| `messages`, `holds`, `working_sequence` | What an agent is told with its next answer, what it holds, where it works. |
| `judge` | A trial run for `who`. Changes nothing and asks nothing. The tools call it for every `dry_run`. |
| `stabilise_as`, `track_as`, `sync_multicam_as`, `relink_as` | Jobs and relinking done as `who` and held to what `who` may change. The forms without `_as` are the person's. |
| `wait_for_person` | Blocks until the person has answered or the time is up. |
| `control_view`, `since`, `since_before` | The state for a window, the changes of a hand-over, the film as it was. |
| `looked`, `keep_change`, `ask_about_change`, `undo_change`, `undo_all` | The person's acts in Since. |
| `goes_with`, `undo_together` | The changes that stand on a change, and taking all of them back as one step. |
| `versions`, `keep_version`, `version`, `remove_version` | Kept versions: list, keep one now, read one, remove one. |
| `differs_from_version` | Where the film differs from a version. |
| `restore_version`, `restore_part`, `restore_scene` | Brings all or a part of a version back as one step. |
| `undo`, `redo`, `undo_as`, `redo_as` | Undo by author. `undo_as("user")` gives the sentence of a refusal. |
| `VersionInfo`, `VERSIONS_KEPT`, `BYTES_KEPT` | A kept version, and the limits: 20 versions, 256 MB for one film. |

### Where things are kept

- Kept versions: `<data folder>/versions/<id of the film>/`, one file for each state of the film, and `index.json` with names and times.
- What agents changed: `journal.json` in the same folder, written with every save, so it matches the saved film. The copy of unsaved work has a journal of its own beside it (`.journal`), so after a crash "Since" lists what is in the film that was opened, whichever of the two that is.
- In the project file: notes at frames, and the id of the film once a version was kept. A film without notes and versions is written as before.
- Who holds what: `held.json` in the same folder. After a restart an agent that held a part holds it again, as one that is away. It is known by its key, or by a finger print of its connection, never by its name. The part stays with the person when they edited inside it, when they opened another film in between, or when no window is open. An agent that waited for a yes asks again, and one that was paused stays paused.

## For agents and for the window: the tool layer

Everything above is reached through `vv-tools`, by agents over MCP and by the person through the window and the command line. [mcp.md](mcp.md) lists the tools an agent has.

### The person's tools

`App::call("user", tool, arguments, context)` runs them. Agents are refused with "Only the person can use ...".

| Tool | Actions |
| --- | --- |
| `person_hand` | `list` (agents, their state, open questions), `hand_over` (to an `agent`, with `new` for one that nobody knows yet, or as the answer to a `question`), `not_now`, `pause`, `resume`, `take_back`, `take_back_all`, `hand_back`, `yes`, `asks`, `answer`, `send_back` (a treatment, with `text`) |
| `person_review` | `looked`, `keep`, `ask`, `undo`, `undo_all` on the changes of agents |
| `version_edit` | `keep`, `restore`, `restore_part`, `remove` |
| `note_edit` | `add`, `answer`, `update`, `remove`, also for agents inside their part |

### The question at the start, as data

`App::sheets()` gives every open question as one `Sheet`. `App::on_sheets_change(f)` calls `f` when the list changes. The window draws one sheet from one `Sheet` and answers with `App::answer_sheet(id, Some(Terms))`, or `None` for "not now".

```rust
pub struct Sheet {
    pub id: u64,
    pub who: String,          // the agent
    pub colour: u8,           // 1 to 8
    pub proven: bool,         // false: an unnamed session agent
    pub connected: bool,
    pub need: String,         // what it tried to do, in one line
    pub words: String,        // what the agent says it wants to do
    pub part: Option<Part>,   // the part it asked for
    pub sequence: Option<Id>,
    pub part_words: String,   // the part in plain words
    pub suggested: Gets,      // the kind of part the person hands over by default
    pub asks: Asks,           // how often it asks, from the person's defaults
    pub folders: Vec<FolderAsk>, // { path, write }
    pub budget: u32,          // paid requests it asked for
    pub cost: Option<String>, // the price of the first one, when known
    pub send: Vec<String>,    // services it wants to send material to
    pub questions: Vec<u64>,  // permission questions this sheet stands for
    pub project: String,
    pub time: u64,
}

pub struct Terms {
    pub part: Option<Part>,
    pub sequence: Option<Id>,
    pub asks: Option<Asks>,
    pub folders: Vec<FolderAsk>,
    pub budget: u32,          // 0: every paid request is asked about
    pub send: Vec<String>,
}
```

`Terms::as_asked(&sheet)` gives what was asked for, with a budget of 0. What was given is in `App::grant_of(agent)` and ends when the job ends, when the film is taken back and when another project is opened.

A window that draws sheets leaves out the permission questions whose id is in `questions`, and the request of the same agent in `control_view().requests`. A window that draws none still shows every part as before: a yes to the permission question covers that call alone, and gives no folder and no budget for later.

`Approvals::offers_always(id)` says whether "always" may be shown for a permission question. It is false for a question that is asked every time and for an agent without a key.

### What the person looks at

The window calls `App::set_person_focus(Some(Focus { sequence, playhead, clips, media, range }))` when the selection changes. Agents read it in `work_status` under `person`. Until a window has told it, the answer says that the selection is not known. The playhead and whether the film plays come from the player.

### A whole film

An agent that holds the whole film can tell the plan `film` (`work_tell` with `plan`). Its stages are fixed: understand the footage, treatment, script and scenes, edit, review, fix and hand back. The papers of the first two may be written at once, and no cut passes before the person's yes to the treatment. That yes belongs to the length, what the film says, for whom and from what: when the agent changes one of these, the cut waits again. Style and order stay free. A stage ends only when its papers are complete. The yes is kept in the data folder and never read from the film file.

The built-in AI works to this plan with `vv_tools::director`. `Director::start` takes the person's words and a `StopAt` with hours, requests and a budget. Each piece is a talk of its own with a fixed set of tools, in which nothing can be sent, bought, exported or opened. Every request asks `cost::may_send` first. In the edit the hand-over is narrowed to one scene at a time, and each scene that is done gets a version. When something fails the work stops there, and `resume` goes on, also after a restart. `standing` says how far it is.

### Films made while the window was closed

`App::film_offers()` gives them, newest first, and `App::on_film_offers(f)` calls `f` with the list when it changes. Each `FilmOffer` has `who`, `colour`, `proven`, `film`, `path`, `unsaved`, `copy`, `made`, `open_here`, `time`, `seconds`, `clips`, `media` and `text`, a sentence ready to be shown. `App::open_film_offer(id, seen)` opens it in place of the open film, so the window asks about unsaved changes first. `App::dismiss_film_offer(id)` is the person's no.

### Who is connected

`connected` in `Session::control_view().known` is true while an agent has at least one connection, and false again when the last one ends: the end of its program, the end of its session over HTTP, or ten minutes of silence.

### Identity

`vv_connect::identity::Identities` keeps the agents: `add(name)` gives the card and the key once, `renew`, `remove`, `list`, `check(key)`. Only a digest of a key is kept. `Session::admit(name, key)` enters a proven agent, `Session::admit_session(name, session)` an unnamed one, and `Session::paint_agent(name, colour)` gives it the colour of its card. The window can make an agent with `app.identities.add(name)` and must show the key once. The number of an agent is never given twice, so a new agent does not pass for one whose key was taken away.

