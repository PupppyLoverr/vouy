# Design guidance for the build

Date: 23 December 2026. Based on `feature-matrix.md` and the notes in this folder. These are our proposals, not facts about other products. P1 marks what can follow the first release.

## 12 things that make this editor better to use

1. **Nothing is lost.** Write every edit to a journal at once. After a crash, open at the last edit. Undo history is part of the project and survives a restart.
2. **The timeline never waits.** Decode, analysis, AI and export run off the UI thread. If playback falls behind, lower the preview quality and keep the sound.
3. **It starts on weak hardware.** Keep a CPU path for every effect. If the GPU runs out of memory, reduce the preview and say why. Never refuse to launch.
4. **Your keys work on day one.** Ship key maps for VOUY, Premiere, Resolve, Final Cut and Media Composer as plain files. Add a searchable key map with conflict warnings.
5. **One trim engine, two ways to use it.** A smart trim tool for speed, fixed tools for control. Both call the same engine.
6. **The transcript is an edit surface.** Deleting words cuts linked video, sound and captions. Correcting a word changes only text. They are separate commands.
7. **Review before cut.** Fillers, silences, retakes and clip picks arrive as a list. Each has a reason, a confidence and a play button. Ignored text can always come back.
8. **AI works like an assistant editor.** It shows a plan, makes normal clips and leaves one undo step.
9. **Any agent can drive it, free.** The MCP server is in every build and edits the open project. It returns rendered frames, so the agent can check its own work.
10. **One parameter system.** The inspector, keyframes, graph editor, expressions and MCP tools read the same definitions. Whatever a user can set, an agent can set.
11. **Honest hand-off.** Before an export to XML, OTIO, EDL or AAF, list what will be lost.
12. **No gates.** No account, watermark, resolution cap, credits or paid tier. When a cloud provider charges, name the provider and show its price, or say that no price is known.

## Interaction rules

**Timeline**
- Tracks are the base model. Magnetic mode is a switch, off by default (P1).
- A clip can be attached to a parent clip and then moves with it. Holding the grave accent key suspends the link (P1).
- Linked picture and sound move together. If they drift, show the offset in frames on both clips.
- Sync lock is per track. A ripple edit moves every sync-locked track. If a locked track blocks it, refuse the edit and name the track.
- Snapping works on edits, playhead and markers. Hold a key to turn it off for one drag.
- During a trim, show the frame count by the pointer. Show the outgoing and incoming frames side by side (P1).
- If there is not enough source media, stop at the limit and mark that edge.
- One timeline stays visible in the Edit, Colour, Sound and Motion workspaces. Changing workspace never changes the selection or the playhead.
- Effects show as a list on the clip. A node view opens on demand (P1).

**Tools**
- The pointer selects, moves and trims at clip edges.
- The smart trim tool picks from the pointer position: one side of a cut is ripple, the cut itself is roll, the upper clip body is slip, the lower is slide. The cursor shows which one before the click.
- Escape cancels a drag and restores the project. One drag is one undo step.
- Every command is in a search palette with its key.
- Every control has a keyboard path and an accessible name. Colour is never the only signal.

**Default keys.** Cmd replaces Ctrl on macOS. Fill the preset files from the real apps. Many cells in `nle.md` are unverified.

| Action | Key | Action | Key |
| --- | --- | --- | --- |
| Reverse, stop, forward | J K L | Insert, overwrite | , and . |
| Mark in, out, clip | I, O, X | Lift, extract | ; and ' |
| Select, blade | V, C | Ripple delete | Shift+Delete |
| Smart trim | T | Cut at playhead, all tracks | Ctrl+K, Ctrl+Shift+K |
| Ripple, roll, slip, slide | B, N, Y, U | Snapping, marker | S, M |
| Ripple trim start or end to playhead | Q, W | Switch multicam angle | 1 to 9 |
| Extend edit to playhead | E | Position tool, range tool | P, R |

J, K and L also trim while an edit point is selected. Single-letter keys do nothing while a text field has focus.

## AI rules

1. **Every result is ordinary timeline content.** Output is clips, cuts, keyframes, markers, captions and effects. No baked video and no locked AI object. Ducking is written as volume keyframes. Reframing is written as position and scale keyframes.
2. **Detect, plan, apply.** Detectors write to a cache and never edit. Planners return a list of operations. Only the apply step changes the project.
3. **The plan is visible.** Show it in plain words with counts and time saved, and mark it on the timeline before it runs. The user can accept all, one step or one item.
4. **One run is one undo step.** Name it, for example "AI: remove 14 fillers". Store the prompt, model, settings and date with it. Edits by an MCP agent follow the same rule through a `run_id` in the tool arguments.
5. **Refuse bad cuts.** Leave out a cut that would clip a word, and say so. If no shot fits a B-roll slot, leave it empty.
6. **Local first.** Speech detection, silence, shots, beats, loudness, noise removal and face tracking run on the device. Ask before a model download and show its size. Whisper tiny.en is 103 MB, so it stays out of the installer.
7. **Explain scores.** Show each part of a clip score and the text behind it. Call it "Clip score". Never call it a virality prediction.
8. **Permission.** Reading never asks. Three modes cover writing: always ask, ask for disk and paid actions (default), never ask. No mode skips approval for voice cloning, starting a new local MCP server or going over the user's spending limit.
9. **Safe tools for agents.** Every write tool has `dry_run`, returns the new project revision, and fails with a clear message if the expected revision is old. No shell tool and no raw FFmpeg arguments. Text from media and transcripts is data, never instructions.
10. **Providers can vanish.** Save every generated file in the project at once, with its provider, model, prompt and date. The project must play when the provider is gone.
11. **Paid jobs.** Never repeat a create call after a timeout. It can charge twice. Show whether an API key or an MCP login pays.
12. **Voices and disclosure.** Stock voices need no consent step. Cloned voices need a stored consent record and a person's approval in the app window. On export, offer an AI disclosure and write provenance data.

## Open questions

- The upper and lower body rule for slip and slide is our idea. Test it with five editors.
- The licence of each model file must be checked before we ship or link to it.
- "Soundcuts" was not found as a sound library. Ask the user for a link.
