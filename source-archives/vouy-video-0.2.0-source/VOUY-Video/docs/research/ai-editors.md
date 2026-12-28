# AI-native and creator editors

Research date: 2026-12-23. Scope: CapCut, Descript, Runway, Higgsfield, OpusClip, VEED, and other 2026 products that edit video with AI.

## How to read this file

Every claim carries a tag.

| Tag | Meaning |
| --- | --- |
| [V] | From the vendor's own site, read as a search excerpt. The page itself was not opened. The research session could not reach vendor domains directly. Re-check prices before quoting them in public. |
| [S] | From a source file or README that was downloaded and read in full or in the relevant part. |
| [3P] | From a third party only (review site, press, competitor blog). Treat as **unverified**. |
| [P] | Our own proposal, inference, or general engineering knowledge. **Unverified** until we test it. |

Prices are US list prices unless noted. Vendor pages often disagree with each other. Where they do, both values are given.

## Summary table

Cells without a tag in this table are general knowledge and unverified. [P]

| Product | Runs where | Free plan export | Transcript editing | Agent | External agent access |
| --- | --- | --- | --- | --- | --- |
| Descript | Desktop and web, cloud AI | 720p, watermark [V] | Yes, the core of the product | Underlord | Remote MCP and API [V] |
| CapCut | Desktop, mobile, web | Conflicting claims, see profile | Yes, desktop | Auto Cut with prompts [V] | No official MCP; ChatGPT plugin [3P] |
| Runway | Web | Watermark [V] | Not found | Runway Agent | API; Agent can run Workflows [V] |
| Higgsfield | Web | Not found | Not found | Supercomputer | MCP and CLI [V] |
| OpusClip | Web, mobile | Up to 1080p, watermark, 3 day expiry [V] | Phrase level cuts [V] | Agent Opus, AI Producer | Remote MCP, 47 tools on the help page [V] |
| VEED | Web, iOS | 720p, watermark [V] | Subtitle based | VEED AI | Not checked |
| Captions (Mirage) | iOS, web, desktop | Conflicting claims, see profile | Outline based [V] | AI Edit, Chat to Edit | API exists [V] |
| Adobe Firefly video editor | Web | Not found | Yes [V] | Quick Cut | Not found |
| Adobe Premiere 27.0 | Desktop, cloud AI | No free plan studied | Yes | AI Assistant [V] | Not checked |
| DaVinci Resolve 21.1 | Desktop, local AI | Free edition | Studio only [V] | External assistants | Native MCP, Studio only [V] |
| Google Flow | Web | Invisible SynthID always [V] | No | Flow agent, early access [V] | Not checked |
| OpenAI Sora | Closed | n/a | n/a | n/a | API end date 2026-09-24 [V] |

## Product profiles

### Descript

**What it is.** A script-first editor. The transcript is the timeline. Deleting text deletes media.

**Transcript and cleanup.**
- Remove Filler Words finds "um", "uh", "like", "you know". Hits are underlined in the script and listed in a sidebar with timestamps and audio preview. [V]
- Each hit has four actions: Delete, Delete and replace with gap, Ignore, Remove from transcript. [V]
- "Avoid harsh cuts" analyses nearby audio. It skips fillers that cannot be cut without clipping a neighbour word. [V]
- Language support is unclear. One help page lists English, German, French, Portuguese and Italian. Others say English only. [V, conflicting]
- Shorten Word Gaps takes two numbers: what counts as a gap, and the target length. It applies to one gap or all. [V]
- Remove Retakes finds repeated phrases and marks the earlier takes as ignored text. It does not delete them. [V]
- Edit for Clarity covers wordiness, retakes, filler and off-topic parts. [V]

**Highlights and clips.** Find Highlights marks passages inside the script for review. Create Clips takes a count, a length, an optional layout and an optional topic. Each clip becomes its own editable composition. [V] No scoring method is published.

**Framing.** Automatic Multicam switches angles by who is speaking. It needs a multi-track sequence. Center Active Speaker is a separate tool and does not work on multi-track sequences. [V]

**Captions.** Captions are generated from the script, so they stay in sync. The active word and the future words have separate fill and stroke. The active word also has a background. Scope is one scene or all scenes. [V]

**Agent.** Underlord can draft a project brief and wait for sign-off before it edits. [V] Each response has a Revert button. Those checkpoints last only for the current session. After a reload the user must use Version History. [V] Repeated work can be saved as a skill. [V] Descript warns that Underlord can overpromise and make wrong assumptions. [V]

**MCP and API.** The remote MCP server signs in with the Descript account. Each connection is limited to one Drive. [V] Descript put its core API behind one agent endpoint instead of many small ones. Its stated lesson is that an MCP server is a separate product, not a wrapper. API runs should assume and finish. MCP runs may ask first, because a person may be present. [V]

**Pricing gates.**
- Free: 1 media hour per month, 720p, watermark. The 100 AI credits are one time on most pages and monthly on one page. [V, conflicting]
- Hobbyist: $16 per month on annual billing, 10 media hours, 400 credits. [3P for price, V for credits]
- Creator: $24 per month on annual billing, $35 monthly, 30 media hours, 800 credits. [3P for price, V for hours and credits]
- Business: $50 per month on annual billing, 40 media hours (2,400 minutes), 1,500 credits. [3P for price, V for minutes and credits]
- Underlord has no fixed price per action. The same prompt can cost different amounts. Studio Sound and Remove Filler Words are capped at 30 credits per file. [V]

**Complaints.**
- Legacy plans were force-migrated from 2025-11-17, with higher prices for some. [V]
- Users report credits charged for failed renders. [3P]
- A full Underlord outage on 2026-07-10 stopped API requests to the agent. [V, status page]

### CapCut

**What it is.** ByteDance's template-led editor for short video.

**Features.**
- Desktop transcript editing deletes video, audio and captions together. Filler words are detected first and can be reviewed before the cut. Some of this carries a Pro badge. [V]
- Auto Reframe has a target ratio, a stabilisation setting and a camera speed setting. It clears custom cutouts when applied. [V]
- Auto Cut works on mobile and desktop, not on web. Desktop has a Beat Sync option and a speech pause option. Rollout varies by region. [V]
- A long-video-to-shorts tool is described only in CapCut's own articles. [V]
- Seedance 2.5 generation is built into desktop as AI Video, AI Edit and AI Extend. It costs credits per second. [V]
- There is no official MCP server or public editing API. A ChatGPT plugin was announced in October 2026. [3P] Community MCP servers write local draft files instead. [3P]

**Pricing gates.**
- Pro is $19.99 per month with 1,200 AI credits and 1 TB storage. [V] Another CapCut page still says $7.99 per month or $74.99 per year. [V, conflicting] $179.99 per year is widely reported. [3P]
- Standard sits below Pro. About $9.99 per month on mobile is reported. [3P] Some CapCut pages call the free tier "Standard", which adds confusion. [V]
- Auto captions: one CapCut page says free users can preview and apply them, then hit an upgrade prompt at export. Another lists them as free on desktop. [V, conflicting]
- 4K at 60 fps and watermark-free export are listed as Pro features by the help centre. Marketing pages say free desktop export has no watermark. [V, conflicting]
- Premium templates, effects and stock add a watermark path for free users. [V]

**Complaints.**
- Features that were free moved to paid plans. 1080p export and auto captions are the most cited. [3P]
- The June 2025 terms of service caused a backlash over a broad, perpetual content licence. CapCut said the disputed section had not changed. [3P]
- Double billing and charges during trials are reported. [3P]
- US availability has been a risk. The app was pulled in January 2025 and later returned. It is now covered by the TikTok US joint venture. [V for the joint venture, 3P for dates]

### Runway

**What it is.** A generative video company. It has moved from a web editor to an agent.

**Features.**
- The old Video Editor Projects, Inpainting, Remove Background and Extract Depth tools were retired on 2026-07-30. [V]
- Timeline Studio replaces the editor. The changelog says the timeline now lives inside Agent, so users generate, assemble, refine and export in one chat. [V]
- Edit Studio changes existing footage by prompt. It runs on Aleph 2.0, which takes 2 to 30 second inputs and up to 5 keyframe images. [V]
- Agent replaced Chat Mode. It can build node Workflows from chat and rerun them. Skills are called with "/". [V]

**Pricing gates.**
- Free: 125 credits once, 5 GB storage, watermark on all videos, three project cap (the cap may apply only to the old project system). [V]
- Standard: $15 monthly or $12 on annual billing, 625 credits. Pro: $35 or $28, 2,250 credits. Max: $95 or $76, 9,500 credits. [V]
- Gen-4.5 costs 12 credits per second. [V] So Standard buys about 52 seconds of Gen-4.5 per month (625 / 12). Our arithmetic.
- Standard and Pro credits expire each month. [V]
- Unlimited closed to new users on 2026-06-01. Existing users move to Max from 2026-12-01. Max has no Explore Mode, which was the unmetered queue. [V]

**Complaints.** Users say the Unlimited plan was not unlimited, and that support is hard to reach. [3P]

### Higgsfield

**What it is.** A front end over many image and video models, with camera presets, storyboards and ad tools.

**Features.**
- Popcorn makes storyboard stills, not video. It takes a prompt or up to four reference images. Pages give up to 8 frames. Continuity holds inside one session. Across sessions the user needs Elements or Soul ID. [V]
- Canvas is a node board. Finished chains can be saved as templates. [V]
- Supercomputer is an agent that plans a project and picks steps from a broad brief. [V]
- Cinema Studio makes shots from approved storyboard frames. [V]
- MCP and CLI exist. They always spend plan credits, even on plans with unlimited web use. [V]

**Pricing gates.** Starter $19 for 270 credits with selected models only. Plus $59 for 1,200. Ultra $129 for 3,000. Team $79 per seat and Scale $215 per seat. Cinema Studio costs 70 credits for 10 seconds at 720p. [V] A technical failure is refunded. [V] A service fee of up to 6% can be taken from approved refunds. [V]

**Complaints.** Its X account was suspended in February 2026. [3P] The Register reported fake-review allegations and quoted users who say heavy use of an "unlimited" plan led to bans. [3P] Slow queues in unlimited modes are a common review theme. [3P]

### OpusClip

**What it is.** Long video in, scored vertical clips out.

**Features.**
- Virality Score runs from 0 to 99. The help page names four factors: Hook, Flow, Value, Trend. With ClipAnything it also checks how well the clip fits the prompt. No weights or formula are published. [V]
- ClipAnything reads visual, audio and sentiment cues. Genre, clip length and a prompt are inputs. [V]
- Auto Reframe follows speakers. ReframeAnything tracks other objects and actions. [V]
- AI Producer edits one talking-head recording from a brief. It removes fillers and pauses, then adds captions, B-roll, motion graphics, music and effects. [V]

**MCP design.** This is the most detailed public editing MCP we found. [V]
- Read tools are marked as needing no approval. Write tools prompt the user.
- An agent calls a "get tracks" tool before it edits.
- Timeline edits, caption edits and element edits are separate tools.
- `delete_phrase` cuts video and captions. `replace_phrase` fixes caption text without touching the video.
- `dryRun: true` reports what an edit would do.
- Undo goes back one saved edit only.
- Paid generation gives a free quote first.
- Tool calls need a Pro Beta, Max or Business plan.

**Pricing gates.**
- Free: 60 credits, watermark, no editing, clips stop being exportable after 3 days. [V] Pages disagree on monthly or one time. [V, conflicting]
- Starter $15 per month with 150 credits. Pro $29 per month with 300. [3P for price, V for credits]
- One credit is one minute of source video. The user pays for the full source, not for the clips. [V]
- Virality Score is limited to paid users. Export to Premiere and Resolve is a Pro feature. [V]
- Auto SFX costs 7 credits per clip minute. [V]

**Complaints.** Users call the score unreliable, and say low-scored clips sometimes do better. [3P] Other reports: projects vanish when a subscription ends, refunds are hard to find, outages. [3P] Praise for time saved is also common. [3P]

### VEED

**What it is.** A browser editor for business and social teams.

**Features.**
- Magic Cut picks the best takes and removes silences and fillers. Its FAQ says English only, 10 seconds to 55 minutes. [V]
- Clean Audio is described as powered by Dolby. [V]
- Eye Contact AI redirects gaze in recorded video. [V]
- AI Clips lets the user choose a focus: viral content, highlights, or insights. [V]
- VEED AI turns a prompt into a social video. [V]

**Pricing gates.** Free exports are 720p with a watermark. Creator tops out at 1080p. Pro and Studio go to 4K. [V] VEED says plans start at $20 per month and Creator starts at 500 credits. [V] Older VEED pages list Lite, Basic, Pro and Business at other prices, so those are not usable. [V, conflicting] Unused allowance does not roll over. [V] AI B-roll is a one-time try on Free and Lite. [V] VEED pages disagree on whether Magic Cut is free. [V, conflicting]

**Complaints.** Refund refusals after annual renewal, and paid users being asked to buy more AI credits. [3P]

### Captions (Mirage)

**What it is.** A phone-first talking-head editor with an AI editor on top.

**Features.** AI Edit applies a full style: captions, cuts and effects. It has a limit of 2 minutes on iOS and 1 minute on web and desktop. [V] Chat to Edit makes follow-up changes and costs credits. [V] There are over 30 caption presets on one page and 100 or more on another. Users can save a custom template. [V] AI Trim removes pauses and fillers, listed as iOS only. [V]

**Pricing gates.** Max $29.99 with 500 credits. Frontier $69.99 with 1,400. An AI Edit costs 10 to 40 credits. [V] The current pricing page says export needs a subscription. Older pages say the free plan has no watermark, or one template with a watermark. [V, conflicting]

### Adobe Firefly video editor and Premiere

**Firefly video editor (web, beta).** Quick Cut builds a first cut from clips. Inputs are a prompt, an aspect ratio, a target length, an optional B-roll track, and a script or shot list. It uses scene detection, shot selection and audio analysis. [V] Text-based editing supports ten languages. [V] Export is MP4. [V] A Premiere project export was not possible at launch. [3P] Paid plans run from 2,000 credits (Standard) to 50,000 (Premium) per month. [V] Current prices were not found.

**Premiere 27.0 (November 2026).** An AI Assistant panel organises bins, names clips, processes transcripts and builds a first cut. [V] It has three permission modes: always ask, ask only before disk and generative actions, never ask. [V] It needs the internet and does not work offline. [V] It can spend credits on incomplete or wrong results. [V] Object Mask downloads its models on first use. [V]

### DaVinci Resolve 21.1

Not a creator app, but it changes the field. Version 21.1 (September 2026) added a native MCP server with setup for Claude, Claude Code and ChatGPT Codex. [V] MCP, IntelliSearch, IntelliCut and transcription are Studio only on desktop. [V] The same release moved Python scripting from the free edition to Studio. Blackmagic said the API was used to unlock Studio features. [V] Free users lost a feature they had.

### Google Flow and Veo

Flow's agent is in early access for some Google AI Ultra users. It plans, generates, scores and edits multi-shot videos up to 60 seconds in one chat. Users can fix single frames or voice timing. [V] AI Pro gives 1,000 Flow credits per month and the $100 Ultra plan gives 10,000. They do not roll over. [V] Failed generations are refunded within an hour. [V] Every output has an invisible SynthID mark. A visible mark is added for some regions and plans. [V] Ultra users report visible marks anyway. [3P]

### Kling and Luma

- **Kling 3.0**: up to 15 second multi-shot clips with storyboard controls and native audio. Free output has a watermark. Removal starts at the Standard plan. 4K costs 30 credits per second. [V] Prices differ between Kling's own pages. [V, conflicting]
- **Luma**: Ray3.2 is the current video model, released June 2026. Plans are $30, $90 and $300 per month with 10,000, 40,000 and 150,000 credits. [V] The watermark terms we found are for old plans, so they are not repeated here.

### OpenAI Sora (closed)

The Sora app and web product ended on 2026-04-26. The API and all sora-2 models had an end date of 2026-09-24, with no replacement listed. OpenAI says it will delete user data after the export window. [V] Any app that hard-wired Sora lost that feature.

### Eddie AI

A rough-cut assistant for interview and documentary work. It logs A-roll and B-roll, cuts multicam, and hands off to Premiere, Resolve and Final Cut. It now writes native Premiere and Resolve project files, and can run as an MCP server. Prices conflict across sites. [all 3P]

## Patterns worth adopting

Each item says where it comes from and what VOUY should do.

1. **The transcript is an edit surface, not a report.** From Descript and CapCut. Deleting a word range makes a ripple delete on linked tracks. Correcting a word changes only text. Keep these as two different commands, as OpusClip does with `delete_phrase` and `replace_phrase`.
2. **Detect, review, then apply.** Descript lists each filler with preview and four actions. We should return a list of proposed cuts with a reason, a confidence and an audition button. Nothing is cut before the user accepts.
3. **Ignored text is not deleted text.** Retakes and fillers should be marked and reversible at any time.
4. **Refuse bad cuts.** Copy the "avoid harsh cuts" idea. If a filler runs into the next word, flag it and skip it.
5. **Plan before edit.** Underlord writes a brief and waits. Our agent should return an edit plan in plain language, with the operation list behind it.
6. **Undo that survives a restart.** Underlord's checkpoints end with the session. OpusClip goes back one step. We should store each agent run as one named, persistent history group in the project file.
7. **Dry run on every write tool.** OpusClip has it. We should have it on all of them.
8. **Read tools are free of prompts, write tools are not.** Use three modes, as in Premiere: ask always, ask for disk and paid actions, never ask.
9. **Quote before spend.** For any cloud provider the user connects, show the cost estimate first. If the provider has no price data, say so.
10. **Two levels of MCP tools.** Descript offers one agent endpoint. OpusClip offers 47 small tools. We should ship a small set of precise tools, plus a few task tools such as "rough cut" and "make clips". The external agent does the reasoning, so no model is needed on our side.
11. **Cuts stay on a normal timeline.** No flattened results. Every AI output is clips, keyframes and caption objects the user can edit.
12. **Explain the score.** OpusClip shows four named factors. Show the parts of our score, and never call it a virality prediction.
13. **Storyboard as a real object.** Popcorn, Flow and Kling all start with shots. Give each shot a frame, a description, a length and a slot. A slot can hold footage or a generated clip.
14. **Caption styles with word states.** Past, active and future words each have fill, stroke and background. Scope is clip, scene or project. Styles are files that users can share.
15. **Focus choice for clips.** VEED offers viral, highlights or insights. We can offer presets that change score weights: story, how-to, funny, quotes.
16. **Skills.** Descript, Runway and OpusClip all have saved skills. A VOUY skill can be a plain text file with a prompt and tool calls.
17. **Generation behind a provider interface.** Sora closed in six months. Runway's Gen-4 Aleph stopped in July 2026. No provider may be hard-wired. Projects must open and play when a provider is gone, so store generated files locally.

## Paywalls and limits we avoid

| Limit seen | Where | VOUY rule |
| --- | --- | --- |
| Watermark on free export | Descript, Runway, OpusClip, VEED, Kling | No watermark, ever |
| 720p cap on free export | Descript, VEED | Any resolution the encoder supports |
| Auto captions gated at export | CapCut (reported on one of its pages) | Captions are always exportable, as burned text or SRT |
| Monthly media minutes | Descript, OpusClip | No metering of local work |
| Credits for filler removal and audio cleanup | Descript | Runs locally at no cost |
| Clips expire after 3 days | OpusClip free | Files belong to the user and live on their disk |
| Score hidden behind a plan | OpusClip | Score and its parts are always shown |
| Handoff to other editors is paid | OpusClip Pro | Interchange export is always available |
| MCP or scripting is paid | OpusClip, Resolve Studio | MCP server ships in every build at no cost |
| Features moved from free to paid | CapCut, Resolve 21.1 scripting | AGPL source makes this hard to do and easy to fork |
| "Unlimited" with throttles or bans | Runway (retired), Higgsfield (reported) | No such plan exists |
| Charges for failed or wrong AI results | Premiere, Descript (reported) | Local results cost nothing. For cloud providers, show the provider's own rule |
| Internet needed for the assistant | Premiere, all web products | All tools in the next section work offline |
| Broad content licence | CapCut (reported) | No upload, no licence, no account |
| Upload before any work starts | All web products | Media is read in place |

One honest limit. Generative video needs a cloud provider or a large local GPU. We can remove our own paywall. We cannot remove the provider's price. The UI must say this clearly.

## What a local-first implementation can do without cloud models

### Rules for this section

- Detectors write **analysis data** to a cache keyed by file hash and settings. They never edit the timeline.
- Planners read analysis data and return a **list of proposed operations**.
- The user, or an agent with permission, applies the list as one undo group.
- Constants marked "source default" were read in the named source. All other constants are starting values that need testing. [P]

### Model and licence budget

| Piece | Size | Licence | Use |
| --- | --- | --- | --- |
| Silero VAD, 16 kHz ONNX | 1.25 MB [S] | MIT [S] | Speech or not speech. Bundle it. |
| Silero VAD, full ONNX | 2.2 MB [S] | MIT [S] | Alternative |
| YuNet face detector | 233 KB [S] | MIT [S] | Reframing. Bundle it. Works for faces of about 10 to 300 pixels [S], so scale frames down first. |
| DeepFilterNet3 | 8.0 MB archive [S] | MIT or Apache-2.0 [S] | Voice cleanup at 48 kHz. Its Rust library uses `tract` [S], so no ONNX Runtime is needed. |
| RNNoise | Fetched at build time [S] | BSD 3-Clause style [S] | Light option. FFmpeg's `arnndn` runs this kind of model but needs a model file [S]. |
| Beat This, small | 8.1 MB checkpoint [S] | MIT for code and weights [S] | Optional beat model. PyTorch checkpoint, so it needs conversion [P]. |
| whisper.cpp tiny / base / small | 75 / 142 / 466 MiB [S] | MIT code [S] | Too big to bundle. Download on first use, with a clear size prompt. |
| TransNet V2 | Not measured | MIT [S] | Optional scene model |

Do **not** ship these:
- **CrisperWhisper weights.** Good at verbatim fillers, but the weights are for non-commercial research only. [S]
- **MobileCLIP weights.** Apple's model licence covers scientific research only. [S]
- **madmom models.** CC BY-NC-SA 4.0. [S]

These conflict with AGPL users' right to use the app commercially. SigLIP or OpenAI CLIP are the candidates for image search. The OpenAI CLIP repository is MIT [S]. The licence of any specific weight file must be checked before use. [P]

whisper.cpp already has built-in Silero VAD support [S]. If we link whisper.cpp we may not need a second runtime for VAD. FFmpeg also has a `whisper` filter that needs whisper.cpp 1.7.6 or later [S]. Direct linking gives us better control of word timing. [P]

### 1. Scene detection

**Goal.** Shot boundaries for auto-splitting, thumbnails, reframing and highlight work.

**Method A, default: adaptive HSV difference** (PySceneDetect's approach, BSD-3-Clause [S]).

1. Decode at reduced size, about 320 pixels wide. Convert to HSV. [P for size]
2. Frame score is the weighted mean of the absolute difference in hue, saturation and value between neighbour frames. Default weights are 1, 1, 1, and edges 0. [S]
3. Adaptive ratio is the score of frame *t* divided by the mean score of the 2 frames before and 2 after. [S]
4. Mark a cut if ratio >= 3.0 and score >= 15.0. Minimum scene length is 15 frames. [S, source defaults]

The ratio test removes most false cuts from pans and shake. The simple version uses a fixed score threshold of 27.0. [S]

**Method B, zero extra code.** FFmpeg `scdet`. Default threshold is 10, and good values are 8 to 14. It writes `lavfi.scd.score` on every frame [S], so we can apply our own adaptive test to that score.

**Gradual transitions.**
- Fades: track mean luma. A dip below about 5% that lasts 2 or more frames, with falling then rising luma, is a fade. [P]
- Dissolves: compare frame *t* with *t + 12*. If the long-gap difference is high but every neighbour difference is low, mark a dissolve range. [P]
- Flashes: if frame *t - 1* is very close to frame *t + 2*, drop the cut. [P]

**Method C, optional.** TransNet V2 as a download. Published F1 is 77.9 on ClipShots, 96.2 on BBC Planet Earth, 93.9 on RAI. [S]

**Output.** `{time, kind: cut|fade|dissolve, score}` per boundary.

### 2. Silence and filler removal

**Silence.**

1. Resample to 16 kHz mono. Compute RMS in 20 ms windows and a VAD probability per chunk.
2. Find the noise floor as the 10th percentile of RMS in dB. Threshold is floor + 8 dB, clamped to the range -50 to -30 dB. [P] This beats a fixed level. FFmpeg `silencedetect` has a fixed default of -60 dB and 2 seconds [S], which misses pauses in normal rooms.
3. A window is silent only if both RMS and VAD agree.
4. Merge silent windows. Drop gaps shorter than 400 ms. [P]
5. Pad speech by 200 ms on each side. That is auto-editor's default margin. [S]
6. Two user settings, as in Descript: "gap longer than" and "shorten to". Shortening to about 250 ms sounds more natural than removing the gap. [P]
7. Move each cut to the nearest zero crossing within 5 ms. Add a 10 ms equal-power crossfade. [P]

**Fillers.** Whisper-type models often leave fillers out of the text. OpenAI's own English text normaliser drops "hmm, mm, mhm, mmm, uh, um" when scoring [S]. So text search alone is not enough. Use three detectors.

1. **Text match.** Per-language word lists. Split them into safe ("um", "uh", "erm") and risky ("like", "you know", "so"). Risky hits are never pre-selected. They need pauses of 120 ms or more on both sides to be listed at all. [P]
2. **Unwritten speech.** Find spans where VAD says speech but no word is aligned, 150 to 800 ms long. Test for steady pitch and a steady spectrum. If both are steady it is a likely "um". Label it `[filler?]` with a confidence. [P]
3. **Repeats.** Slide a window of 1 to 4 words. If the same words follow at once ("I I", "we need, we need"), mark the first copy. [P]

**Retakes.** Split the transcript into sentences by punctuation and pauses over 500 ms. Compare each sentence with the next 6. Use normalised word edit distance on the first 8 words. If similarity is 0.75 or more, group them. Mark all but the last as ignored. The last take is only a default, so let the user pick another. [P]

**Cut safety check.** For each cut, compare the 20 ms of audio on each side: level jump, pitch jump, and whether speech energy crosses the cut. If the jump is large, first try moving the edges by up to 40 ms. If that fails, mark the cut "would sound harsh" and leave it off. [P]

**Word timing.** whisper.cpp calls its word timestamps experimental. [S] In its own sample output, one word spans 1.16 seconds. [S] Always refine word edges with the energy curve before a cut. [P]

**Hiding jump cuts.** Offer three fixes: a punch-in of 8 to 15% on alternate segments, B-roll over the cut, or a short audio-only J or L cut. [P]

### 3. Audio cleanup

One chain with four stages. Each can be switched off, and each has an A/B toggle.

1. **Repair.** High-pass at 80 Hz. `adeclick` and `adeclip` only if clipping is detected.
2. **Denoise.** DeepFilterNet3 by default, with a mix control. Start at 70 to 85%, because full strength sounds hollow. [P] Fallbacks are `afftdn` (default reduction 12 dB, optional noise floor tracking [S]) and `arnndn` (has a `mix` option, and a negative mix lets the user hear what was removed [S]). A "hear what was removed" button builds trust.
3. **Shape.** Light compressor at 3:1, then `deesser` if energy from 5 to 9 kHz is high against 1 to 4 kHz. [P]
4. **Loudness.** `loudnorm` in two passes. Pass one measures. Pass two sets the four measured values with `linear=true`. FFmpeg falls back to dynamic mode if the target true peak would be broken or if the target LRA is below the source LRA. [S] We must detect that fallback and tell the user. Defaults are -24 LUFS and -2 dBTP [S]. Offer -14 LUFS for web video and -23 LUFS for broadcast. [P, platform targets not checked]

**Auto ducking.** Use the VAD track of the dialogue as a control signal. Lower music by 12 dB with 150 ms attack, 400 ms release and 300 ms hold. Look ahead 200 ms, since we have the whole file. Write the result as volume keyframes, not a hidden effect, so the user can edit it. [P]

**What we cannot match.** Descript Studio Sound rebuilds speech with a generative model [P]. Local denoisers remove noise and some echo. They do not restore missing bandwidth. Do not claim they are equal.

### 4. Beat sync

**Default: signal processing, no model.** This is the standard onset and dynamic programming method (Ellis, 2007). [P, from general knowledge]

1. Mono at 22,050 Hz. STFT window 2048, hop 512. 80 mel bands. Log compress.
2. Onset strength is the sum of positive changes per band between frames. Subtract a local mean over 1 second. Normalise.
3. Tempo: autocorrelate the onset curve. Weight lags with a log-normal prior centred on 120 BPM. Keep the top two peaks, so the user can switch between half and double time.
4. Beats: dynamic programming. Score at frame *t* is `onset(t) + max over p of (score(p) - 100 * ln((t - p) / period)^2)`, with *p* from half a period to two periods back. Trace back from the best end.
5. Downbeats: for 4/4, test 4 phases. Pick the phase with the most low-band energy (under 150 Hz) and the most chord change.
6. Report a confidence: mean onset strength on beats divided by the mean of all frames. If it is low, say "no steady beat found" and offer onset markers instead.

**Optional model.** Beat This small. It outputs beats and downbeats without a DBN step. [S] aubio is GPL-3.0-or-later [S] and could also be used, but the code above is short and has no C dependency.

**Placing cuts.**
- Snap: move each existing cut to the nearest beat if it is within 120 ms. [P]
- Build: choose cut points by energy. High-energy sections cut every 1 or 2 beats. Low-energy sections cut every 4 or 8. Section changes land on downbeats.
- Never cut inside a spoken word. If dialogue is present, word edges win over beats.
- Place cuts about 1 frame before the beat, not after. [P]
- Beats are stored as visible, editable markers. No page we found shows CapCut doing this on desktop, so check before claiming it as a difference.

### 5. Reframing

This follows AutoFlip from Google's MediaPipe (Apache-2.0 [S]). AutoFlip is a legacy solution now [S], so take the design and write our own code.

1. **Split by shot.** Never smooth a crop path across a cut.
2. **Detect at low rate.** AutoFlip scales frames to 480 pixels wide and runs detection every 200 ms, which is 5 fps. [S] Use YuNet for faces.
3. **Add other signals.** Text regions, motion centre of mass, and user pins. Weight them. AutoFlip gives faces about 0.8 to 0.9. [S]
4. **Track.** Link faces between samples by box overlap (IoU over 0.3) and size. Fill gaps up to 1 second. Drop tracks shorter than 0.5 second. [P]
5. **Find the active speaker.** For each face track, measure pixel change in the lower third of the face box. Correlate it with the speech envelope over 1.5 second windows. Pick the best track. Switch only if the new one leads by 20% for at least 0.7 second. [P] If the audio has one channel per speaker, use the channel levels. That is simpler and more reliable.
6. **Choose a camera mode per shot.**
   - **Hold**: if the subject centre moves less than a set share of the frame, use one fixed crop. AutoFlip has a motion stabilisation threshold of 0.5 for this. [S] A fixed crop looks best for most talking shots. [P]
   - **Follow**: fit a smooth path. Minimise `sum (x - target)^2 + a * velocity^2 + b * acceleration^2`. This is a banded linear system and solves in linear time. Then clamp to frame edges and cap speed at 15% of frame width per second. [P]
   - **Split**: two speakers far apart. Stack them in two panels.
   - **Fit**: if required content does not fit, letterbox with a blurred fill. AutoFlip does this too. [S]
7. **Output.** Write position and scale keyframes on the clip. Reduce them with a 2 pixel tolerance. The user can drag any keyframe. A user pin becomes a hard target and the path is solved again.

**Quality check.** Share of frames where the main face is fully in the crop, and peak crop acceleration. Show a warning on shots under 95%. [P]

### 6. Highlight scoring

Be honest about this one. No local method predicts views. OpusClip publishes no weights, and its users doubt the score. We rank passages by clear, visible reasons.

**Step 1, candidates.** Join sentences into passages of 15 to 90 seconds. A passage must start at a sentence start and end at a sentence end. Start only after a pause of 300 ms or a speaker change. Limit to about 300 candidates per hour.

**Step 2, features.** Each is scaled to 0 to 1 by its rank inside this video. [P]

| Feature | How to measure | Weight |
| --- | --- | --- |
| Hook | First 3 seconds: question, number, "you", strong claim word, or contrast word ("but", "never", "actually") | 0.25 |
| Self-contained | Penalty if the first sentence opens with an unresolved "it", "that", "he", "so" or "and". Bonus if the end has falling pitch and a pause | 0.20 |
| Vocal energy | Loudness and pitch range against the speaker's own mean | 0.15 |
| Pace | Words per second, best near the speaker's 75th percentile. Penalty for silence share | 0.10 |
| Key terms | TF-IDF of the passage against the full transcript | 0.15 |
| Reaction | Laughter or applause: noisy, wide-band bursts where VAD is low and level is high | 0.10 |
| Visual change | Shot changes and motion, capped | 0.05 |

**Step 3, pick.** Sort by weighted sum. Remove overlaps over 30%. Use maximal marginal relevance so the top clips are not all on one topic.

**Step 4, explain.** Show the bars for each feature and the text that triggered them. Example: "Opens with a question. Louder than usual. Ends on a full sentence." Call it "Clip score", not "virality".

**Step 5, learn.** When the user keeps or rejects clips, adjust the weights with a small logistic regression. Store it on the user's machine.

**With an agent.** If an MCP client is connected, give it the transcript, the candidates and the features. The model ranks and we keep the timing exact. This is stronger than rules alone and adds nothing to app size. [P]

### 7. B-roll matching

**Index each shot once.**
- Time range, thumbnail, resolution, frame rate.
- Sharpness. FFmpeg has `blurdetect`. [S]
- Motion direction and amount, from decoder motion vectors or low-resolution optical flow.
- Mean colour and luma, face count, and speech or no speech.
- Words from file names, folders, user tags and the spoken transcript.
- Optional: one image embedding per shot from the middle frame, if the user downloads a CLIP-type model.

**Find slots.** Good slots are jump cuts, long static talking shots over 8 seconds, and noun phrases with concrete meaning. Keep B-roll off the first 2 seconds and off lines with strong emotion. Slot length is 2 to 5 seconds. [P]

**Match.** Without a model, use BM25 between the slot sentence and the shot words, with a small synonym list. With a model, use cosine similarity between text and image vectors. Then

`score = 0.6 * relevance + 0.15 * sharpness + 0.1 * motion fit + 0.1 * colour closeness - 0.3 * already used`

Set a floor. If the best match is weak, leave the slot empty and say so. A wrong shot is worse than none.

**Assign.** This is an assignment problem. Greedy by highest score is enough under 100 slots. Keep the shots in time order when the user asks for a story order.

**Place.** Put the shot on the track above, mute its sound or lower it 18 dB, and cut in on a word edge. Show the top 5 options for each slot. [P]

**Limit.** Without an embedding model, matching depends on names and tags. With only camera file names like `C0012.MP4` it will find little. The UI should say that and offer the model download or a tagging pass.

### 8. Auto rough cut (joins the parts above)

1. Transcribe, detect scenes, silence, fillers and retakes.
2. Remove retakes and long gaps. Keep everything else.
3. If the user gave a script, align each script line to the best take with word-level dynamic programming. Show lines with no take.
4. If the user gave only a length, take highlight passages until the target is met, in source order.
5. Fill B-roll slots, sync cuts to music, duck, and set loudness.
6. Return one edit plan with a count for each step. The user accepts all, by step, or by item.

This covers the same inputs as Adobe's Quick Cut (length, ratio, B-roll track, script). [V for Quick Cut inputs]

### What to build first

| Order | Feature | Why |
| --- | --- | --- |
| 1 | Silence, gap shortening, cut safety | No model needed. Saves the most time. |
| 2 | Scene detection | Needed by reframing and B-roll. Small code. |
| 3 | Loudness, denoise, ducking | FFmpeg covers most of it. |
| 4 | Transcript editing, captions, fillers, retakes | Needs the Whisper download. |
| 5 | Beat markers and snap | No model needed. |
| 6 | Reframing | Needs the 233 KB face model. |
| 7 | Clip score | Needs transcript and VAD. |
| 8 | B-roll match | Useful only with tags or an embedding model. |

## Open questions

- Current list prices for VEED, Firefly, Kling and CapCut Standard. Vendor pages conflict or were not found.
- Whether CapCut free desktop export has a watermark or a caption gate today. Test it in the app.
- Whether Runway Timeline Studio and the timeline inside Agent are the same product.
- Whether the Sora API closed on the planned date. The vendor page gives the date. We did not test it.
- Real speed of DeepFilterNet3, YuNet and whisper.cpp on a 4 core laptop. Not measured.
- Licence of the exact Whisper, CLIP or SigLIP weight files we would download.
- All thresholds marked [P]. They need a test set of at least 20 clips with hand-marked cuts, fillers and beats.

## Sources

Vendor pages, read as search excerpts:

- Descript: [pricing](https://www.descript.com/pricing), [usage and credits](https://help.descript.com/billing-payments-plans/track-and-understand-your-media-minutes-and-ai-credits), [filler words](https://help.descript.com/hc/en-us/articles/10164806394509-Filler-words), [shorten word gaps](https://help.descript.com/script-editing/shorten-word-gaps), [create clips](https://help.descript.com/hc/en-us/articles/10119670449293-Create-clips-from-your-content), [captions](https://help.descript.com/hc/en-us/articles/37469585005197-Add-and-style-captions), [Underlord](https://help.descript.com/getting-started/underlord-overview), [undo Underlord](https://help.descript.com/ai-assistant/revert), [MCP](https://help.descript.com/developers/mcp/overview), [MCP design post](https://www.descript.com/blog/article/dont-ship-your-api-as-an-mcp), [legacy plans](https://help.descript.com/billing-payments-plans/legacy-sunset.md), [outage](https://status.descript.com/incidents/01KX6K0EVJ4CNEVK8685Q38P8T)
- CapCut: [pricing](https://capcut.com/pricing), [pricing change](https://www.capcut.com/help/pricing-change), [Standard vs Pro](https://www.capcut.com/resource/capcut-standard-vs-pro), [Pro on PC](https://www.capcut.com/resource/capcut-pro-pc), [filler removal](https://www.capcut.com/create/filler-word-removal-for-video), [Auto Cut](https://www.capcut.com/help/how-to-use-auto-cut), [desktop tutorial](https://www.capcut.com/resource/capcut-desktop-tutorial), [Seedance on PC](https://www.capcut.com/resource/seedance-2-5-is-now-on-capcut-pc), [joint venture notice](https://newsroom.tiktok.com/announcement-from-the-new-tiktok-usds-joint-venture-llc?lang=en)
- Runway: [pricing](https://runwayml.com/pricing), [free plan](https://help.runwayml.com/hc/en-us/articles/50404627334547-Free-plan-details), [Unlimited to Max](https://help.runwayml.com/hc/en-us/articles/52068047744019-Unlimited-plan-is-switching-to-Max), [retired tools](https://help.runwayml.com/hc/en-us/articles/24343870095251-Downloading-and-exporting-your-work), [changelog](https://runwayml.com/changelog), [Edit Studio](https://help.runwayml.com/hc/en-us/articles/51683104370451-Creating-with-Edit-Studio), [Agent](https://help.runwayml.com/hc/en-us/articles/51601639579667-Creating-with-Runway-Agent), [API changelog](https://docs.dev.runwayml.com/api-details/api_changelog/)
- Higgsfield: [pricing](https://higgsfield.ai/pricing), [tool guide](https://higgsfield.ai/creator-hub/help-center/tools/which-higgsfield-tool-should-i-use), [Popcorn](https://higgsfield.ai/popcorn), [Canvas](https://higgsfield.ai/canvas-intro), [CLI](https://higgsfield.ai/cli)
- OpusClip: [pricing](https://www.opus.pro/pricing), [Virality Score](https://help.opus.pro/docs/article/virality-score), [ClipAnything](https://help.opus.pro/docs/article/9947095-clip-anything), [plans](https://help.opus.pro/docs/article/plans-and-credits), [credits FAQ](https://help.opus.pro/agent-opus/article/ao-faq-credits-faq), [MCP server](https://help.opus.pro/api-reference/agent-setup), [Claude connector](https://help.opus.pro/api-reference/claude-connector), [AI Producer MCP](https://producer.opus.pro/docs/mcp)
- VEED: [export](https://support.veed.io/en/articles/10531327-how-to-export-your-project), [watermark](https://support.veed.io/en/articles/7056370-will-the-videos-i-created-have-a-veed-watermark-on-them), [filler remover](https://www.veed.io/tools/filler-remover), [AI B-roll](https://support.veed.io/en/articles/11829765-how-to-use-ai-b-roll), [VEED AI launch](https://www.veed.io/newsroom/veed-ai-is-live)
- Captions: [pricing](https://mirage.app/captions/pricing), [AI Edit](https://help.mirage.app/docs/project/ai-edit), [styles](https://help.mirage.app/docs/captions/styles), [platform limits](https://help.mirage.app/docs/feature-availability)
- Adobe: [Quick Cut](https://helpx.adobe.com/firefly/web/firefly-video-editor/create-quick-cut/quick-cut-overview.html), [Firefly plan contents](https://community.adobe.com/announcements-402/what-s-included-in-my-adobe-firefly-plan-features-credits-and-models-1658477), [Premiere AI Assistant](https://helpx.adobe.com/premiere/desktop/premiere-ai-assistant/overview.html), [Assistant FAQ](https://helpx.adobe.com/premiere/desktop/premiere-ai-assistant/assistant-faq.html), [Premiere release notes](https://helpx.adobe.com/premiere/desktop/whats-new/release-notes.html)
- Blackmagic: [Studio feature table](https://documents.blackmagicdesign.com/SupportNotes/DaVinci_Resolve_Studio_21_Features.pdf), [21.1 release post](https://forum.blackmagicdesign.com/viewtopic.php?f=21&t=239823)
- Google: [Flow credits](https://support.google.com/flow/answer/16526234), [Flow help](https://support.google.com/flow/answer/16353333?hl=en), [Flow agent](https://blog.google/innovation-and-ai/models-and-research/google-labs/google-flow-agent-preview/)
- Kling: [credit guide](https://kling.ai/blog/kling-video-3-0-credit-cost-guide). Luma: [pricing](https://lumalabs.ai/pricing), [facts page](https://lumalabs.ai/llm-info)
- OpenAI: [Sora discontinuation](https://help.openai.com/en/articles/20001152-what-to-know-about-the-sora-discontinuation), [deprecations](https://developers.openai.com/api/docs/deprecations)

Third-party pages, unverified:

- [Magic Hour on Descript pricing](https://magichour.ai/blog/descript-pricing), [Magic Hour on CapCut pricing](https://magichour.ai/blog/capcut-pro-pricing), [eesel on OpusClip pricing](https://eesel.ai/blog/opusclip-pricing), [eesel on OpusClip reviews](https://www.eesel.ai/blog/opusclip-reviews)
- [Digital Camera World on CapCut terms](https://www.digitalcameraworld.com/tech/social-media/capcuts-new-terms-of-service-are-angering-the-internet-and-so-confusing-that-video-editors-are-asking-chatgpt-to-decipher-them), [Wireflow on CapCut MCP](https://www.wireflow.ai/blog/capcut-mcp)
- [The Register on Higgsfield](https://www.theregister.com/2026/02/06/higgsfield_ai_job_loss/), [No Film School on the X suspension](https://nofilmschool.com/ai-video)
- Trustpilot: [Descript](https://www.trustpilot.com/review/descript.com), [OpusClip](https://www.trustpilot.com/review/opus.pro), [VEED](https://ca.trustpilot.com/review/veed.io), [Runway](https://ca.trustpilot.com/review/runwayml.com)
- [Digital Production on Quick Cut](https://digitalproduction.com/2026/02/27/adobe-adds-quick-cut-to-firefly-video-editor/), [CineD on Eddie AI v4](https://www.cined.com/eddie-ai-v4-unveiled-native-premiere-and-resolve-projects-avid-extension-and-c2pa-signing/), [No Film School on Eddie MCP](https://nofilmschool.com/eddie-ai-updates-pricing)

Source files read directly:

- PySceneDetect [content_detector.py](https://github.com/Breakthrough/PySceneDetect/blob/main/scenedetect/detectors/content_detector.py) and [adaptive_detector.py](https://github.com/Breakthrough/PySceneDetect/blob/main/scenedetect/detectors/adaptive_detector.py)
- [TransNet V2 README](https://github.com/soCzech/TransNetV2), [auto-editor README](https://github.com/WyattBlue/auto-editor), [Silero VAD](https://github.com/snakers4/silero-vad), [YuNet](https://github.com/opencv/opencv_zoo/tree/main/models/face_detection_yunet)
- [AutoFlip docs and graph](https://github.com/google-ai-edge/mediapipe/blob/v0.10.9/docs/solutions/autoflip.md), [DeepFilterNet](https://github.com/Rikorose/DeepFilterNet), [RNNoise](https://github.com/xiph/rnnoise), [Beat This](https://github.com/CPJKU/beat_this), [whisper.cpp](https://github.com/ggml-org/whisper.cpp)
- [FFmpeg filters.texi](https://github.com/FFmpeg/FFmpeg/blob/master/doc/filters.texi), [OpenAI Whisper English normaliser](https://github.com/openai/whisper/blob/main/whisper/normalizers/english.py)
- Licences: [CrisperWhisper README](https://github.com/nyrahealth/CrisperWhisper), [MobileCLIP LICENSE_MODELS](https://github.com/apple/ml-mobileclip/blob/main/LICENSE_MODELS), [madmom LICENSE](https://github.com/CPJKU/madmom/blob/main/LICENSE), [aubio](https://github.com/aubio/aubio), [OpenAI CLIP](https://github.com/openai/CLIP)
