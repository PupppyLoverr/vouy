# Competitive feature matrix

Date: 23 December 2026. 97 features, 13 products, and the target for V-O-U-Y VIDEO.

## How to read it

| Mark | Meaning |
| --- | --- |
| Y | A vendor page, manual, PDF or SDK supports it |
| partial | It exists with a limit: a paid tier, one part only, or one platform |
| N | A source says it is absent or blocked |
| ? | Our research did not verify it. It does not mean the product lacks it |
| ~ | Added to Y, partial or N when the support is a third party, a forum or general knowledge. Treat as unverified |
| n/a | The question does not apply |

Limits of the evidence:

- Vendor sites could not be opened during this research. Most Y marks rest on search excerpts of official pages. Nobody tested the products.
- 792 of 1261 product cells (63 percent) are "?". 77 more carry "~". Do not use this table in public copy without a check in the app.
- A "?" for a well known tool is often a gap in our search. Do not claim that a rival lacks something because of a "?".
- The cells come from `nle.md`, `ai-editors.md`, `motion-vfx.md`, `providers.md` and the extra searches listed at the end.

Target column. This is a plan, not the state of the code.

- **P0** (58 rows): the first release must have it.
- **P1** (35 rows): needed to compete. Build it when P0 is stable.
- **P2** (4 rows): later.

## Editing

| Feature | Resolve | Premiere | Final Cut | Avid | After Effects | Blender | CapCut | Descript | Runway | Higgsfield | OpusClip | Filmora | VEED | VOUY Video target |
| --- | --- | --- | --- | --- | --- | --- | --- | --- | --- | --- | --- | --- | --- | --- |
| Multi-track timeline | Y | Y | partial | Y | partial | Y | Y | partial | partial | ? | partial | Y | partial | P0 |
| Insert and overwrite edits with their own keys | Y~ | Y | Y | Y~ | ? | ? | ? | ? | ? | ? | ? | ? | ? | P0 |
| Three-point and four-point editing | ? | ? | ? | ? | ? | ? | ? | ? | ? | ? | ? | ? | ? | P0 |
| Ripple, roll, slip and slide trims | Y~ | Y | Y~ | Y~ | ? | ? | ? | ? | ? | ? | ? | ? | ? | P0 |
| One trim tool that picks the trim from the pointer | Y~ | N | Y | partial~ | ? | ? | ? | ? | ? | ? | ? | ? | ? | P0 |
| Trim start or end to playhead with one key | Y~ | Y | Y | ? | ? | ? | ? | ? | ? | ? | ? | Y | ? | P0 |
| Two-up view of both frames while trimming | ? | ? | Y~ | ? | ? | ? | ? | ? | ? | ? | ? | ? | ? | P1 |
| Ripple delete and close gap | Y | Y~ | Y | Y~ | ? | ? | ? | partial | ? | ? | ? | Y | ? | P0 |
| Magnetic timeline with connected clips | ? | partial | Y | ? | ? | ? | ? | ? | ? | ? | ? | partial | ? | P1 |
| Multicam editing | Y | Y | Y | Y | ? | partial | Y | partial | ? | ? | ? | Y | ? | P1 |
| Nested sequences or compound clips | ? | Y | Y | ? | ? | Y | Y | ? | ? | ? | ? | ? | ? | P0 |
| Adjustment layers | ? | Y | ? | ? | ? | Y | ? | ? | ? | ? | ? | ? | ? | P0 |
| Speed ramps with a curve | Y | Y | Y | ? | Y | partial | Y | ? | ? | ? | ? | Y | ? | P0 |
| Optical flow slow motion | Y | Y | Y | ? | ? | ? | ? | ? | ? | ? | ? | Y | ? | P1 |
| Proxy media | Y | Y | Y | Y | ? | Y | Y | ? | ? | ? | ? | Y | ? | P1 |
| Lower preview quality for smooth playback | ? | Y | Y | Y | ? | ? | ? | ? | ? | ? | ? | ? | ? | P0 |
| Edit video by editing the transcript | partial | Y | partial | Y | ? | ? | partial | Y | ? | ? | Y | ? | partial | P0 |
| Search footage by what is said or shown | partial | Y | Y | partial | ? | ? | ? | ? | ? | ? | ? | Y | ? | P1 |
| Undo history that survives a restart | ? | ? | ? | ? | ? | ? | ? | partial | ? | ? | N | ? | ? | P0 |
| Shortcut editor with presets from other editors | partial~ | partial | partial~ | partial~ | ? | ? | ? | ? | ? | ? | ? | Y | ? | P0 |
| FCP7 XML or FCPXML export | Y~ | Y | Y | ? | ? | ? | ? | partial | ? | ? | partial | Y | ? | P0 |
| OTIO import and export | Y~ | Y | ? | partial~ | ? | partial | ? | ? | ? | ? | ? | ? | ? | P1 |
| EDL or AAF export | Y~ | Y | ? | partial~ | ? | ? | ? | partial | ? | ? | ? | ? | ? | P2 |
| Report of what an export format will lose | ? | ? | ? | ? | ? | ? | ? | partial | ? | ? | ? | ? | ? | P1 |

Notes

- Final Cut has no fixed tracks. Clips sit on a storyline or connect to it. Holding the grave accent key suspends the connection. Filmora has the magnetic part as a switch. After Effects stacks layers in a composition.
- Resolve transcript editing and content search are in the paid Studio edition.
- Final Cut has transcript search. Editing by transcript was not found.
- Multicam sync by audio is confirmed for CapCut, Filmora and Blender only.
- CapCut marks part of its transcript editing with a Pro badge.
- Descript timeline export (XML, AAF, EDL) needs a Creator, Business or Enterprise plan. OpusClip XML needs Pro. Descript publishes a chart of what does not export.
- OpusClip undo goes back one saved edit. Descript has Version History, but the per-response revert ends with the session.
- Three-point editing is standard in professional editors by general knowledge. No source was found, so the row stays at ?.
- The Blender manual lists limits for OTIO. Retiming keys are not exported.

## Animation and VFX

| Feature | Resolve | Premiere | Final Cut | Avid | After Effects | Blender | CapCut | Descript | Runway | Higgsfield | OpusClip | Filmora | VEED | VOUY Video target |
| --- | --- | --- | --- | --- | --- | --- | --- | --- | --- | --- | --- | --- | --- | --- |
| Keyframes on position, scale, rotation and opacity | Y | Y | Y | partial | Y | Y | Y | Y | ? | ? | ? | Y | ? | P0 |
| Value graph with bezier handles | Y~ | partial | partial | ? | Y | Y | partial | ? | ? | ? | ? | ? | ? | P0 |
| Expressions | ? | ? | ? | ? | Y | ? | ? | ? | ? | ? | ? | ? | ? | P1 |
| Shape and pen masks with feather | ? | ? | Y | ? | Y | Y | Y | ? | ? | ? | ? | Y | ? | P0 |
| AI subject mask that follows the subject | partial~ | Y | Y | ? | Y | ? | partial | partial | ? | ? | ? | Y | partial | P1 |
| Green screen key with spill control | Y~ | Y | Y | Y | Y | Y | partial | partial | ? | ? | ? | partial | partial | P0 |
| Blend modes and track mattes | ? | ? | ? | ? | Y | ? | partial | ? | ? | ? | ? | ? | ? | P0 |
| Point or object tracking | ? | ? | Y | ? | Y | ? | Y | ? | ? | ? | ? | Y | ? | P1 |
| Stabiliser | ? | Y | Y | ? | Y | ? | Y | ? | ? | ? | ? | ? | ? | P1 |
| 2.5D camera with depth of field | ? | ? | ? | ? | Y | ? | ? | ? | ? | ? | ? | ? | ? | P1 |
| Particles | Y~ | ? | ? | ? | partial | ? | ? | ? | ? | ? | ? | ? | ? | P1 |
| Node graph for compositing | Y~ | ? | ? | ? | ? | Y | ? | ? | N | N | ? | ? | ? | P1 |
| Text animation by letter, word or line | ? | ? | ? | ? | Y~ | ? | ? | ? | ? | ? | ? | ? | partial | P0 |
| Title templates with editable fields | Y | ? | ? | ? | Y | partial | partial | ? | ? | ? | partial | partial | ? | P1 |
| Motion blur on animated layers | ? | ? | ? | ? | ? | ? | ? | ? | ? | ? | ? | Y | ? | P1 |

Notes

- Runway Workflows and Higgsfield Canvas are node boards for generation. They are not compositors.
- Resolve Magic Mask is reported by forum users as Studio only.
- CapCut, Descript, Filmora and VEED have a chroma key. Spill control was not confirmed.
- After Effects lists simulation effects. A particle effect was not confirmed. It has a four point corner pin and a speed graph. Blender 5.2 can build a transition from node inputs.
- Avid keyframes are confirmed for colour corrections only. Track mattes are confirmed for After Effects only. CapCut has blend modes.

## Colour

| Feature | Resolve | Premiere | Final Cut | Avid | After Effects | Blender | CapCut | Descript | Runway | Higgsfield | OpusClip | Filmora | VEED | VOUY Video target |
| --- | --- | --- | --- | --- | --- | --- | --- | --- | --- | --- | --- | --- | --- | --- |
| Lift, gamma and gain wheels | Y | ? | Y | ? | partial | Y | ? | ? | ? | ? | ? | Y | ? | P0 |
| RGB curves and hue curves | partial | ? | Y | ? | ? | Y | ? | ? | ? | ? | ? | partial | ? | P0 |
| Qualifier for one colour range | Y | ? | ? | partial | ? | ? | ? | ? | ? | ? | ? | Y | ? | P1 |
| Scopes: waveform, parade, vectorscope, histogram | Y | Y | partial | ? | ? | partial | ? | ? | ? | ? | ? | ? | ? | P0 |
| LUT import (.cube) | ? | ? | Y | ? | ? | ? | ? | ? | ? | ? | ? | ? | ? | P0 |
| Match colour to a reference shot | ? | ? | Y~ | ? | ? | ? | ? | ? | ? | ? | ? | ? | ? | P1 |
| Managed colour and HDR output (PQ, HLG) | Y | Y | Y | partial | ? | partial | ? | ? | ? | ? | ? | ? | ? | P1 |

Notes

- Premiere 27.0 replaced the Lumetri panel with Color Mode. The notes do not say whether it has wheels or curves.
- After Effects has the Lumetri effect. Its controls were not checked.
- Avid secondary correction is listed with the Symphony option.
- Final Cut lists waveform, vectorscope and histogram. Parade was not confirmed. Blender 5.2 scopes support HDR.
- Premiere 27.0 has a Clip Grid to filter, sort and copy grades. Filmora and Final Cut can limit a grade with an AI mask.
- Avid lists Rec.2020 and P3 colour management. HDR output was not checked.

## Audio

| Feature | Resolve | Premiere | Final Cut | Avid | After Effects | Blender | CapCut | Descript | Runway | Higgsfield | OpusClip | Filmora | VEED | VOUY Video target |
| --- | --- | --- | --- | --- | --- | --- | --- | --- | --- | --- | --- | --- | --- | --- |
| Mixer with tracks and buses | Y | ? | ? | ? | ? | ? | ? | ? | ? | ? | ? | ? | ? | P0 |
| EQ, compressor, gate and limiter | partial~ | ? | ? | ? | partial | ? | ? | ? | ? | ? | ? | ? | ? | P0 |
| Noise removal for speech | partial | Y | Y | ? | ? | ? | ? | Y | ? | ? | partial | Y | Y | P0 |
| Automatic ducking | Y | Y | ? | ? | ? | ? | ? | ? | ? | ? | ? | Y | ? | P0 |
| Loudness meter and normalise with a true peak limit | partial | partial | ? | ? | ? | ? | ? | ? | ? | ? | ? | partial | ? | P0 |
| Beat detection and cut to beat | ? | ? | partial | ? | ? | ? | Y | ? | ? | ? | ? | Y | ? | P1 |
| Silence and gap removal | ? | Y | ? | ? | ? | ? | Y | Y | ? | ? | Y | ? | Y | P0 |

Notes

- Resolve Voice Isolation is Studio only. OpusClip limits speech enhancement to 10 uses per day on Pro.
- Final Cut 12.0 detects beats. Cutting to them was not checked.
- VEED Magic Cut says English only, 10 seconds to 55 minutes.
- Premiere writes ducking as gain keyframes, which the user can edit.
- Resolve and Premiere have loudness metering. Filmora has loudness normalisation. A true peak limit was not confirmed for any of them.
- Resolve lists immersive audio tools. Surround is not in the target list.

## AI

| Feature | Resolve | Premiere | Final Cut | Avid | After Effects | Blender | CapCut | Descript | Runway | Higgsfield | OpusClip | Filmora | VEED | VOUY Video target |
| --- | --- | --- | --- | --- | --- | --- | --- | --- | --- | --- | --- | --- | --- | --- |
| Speech to text | partial | Y | Y | Y | ? | ? | Y | Y | ? | ? | Y | Y | Y | P0 |
| Captions with past, active and future word styles | ? | ? | ? | ? | ? | ? | ? | Y | ? | ? | partial | ? | ? | P0 |
| Caption translation | ? | Y | ? | partial | ? | ? | Y | Y | ? | ? | ? | Y | Y | P2 |
| Filler word removal with review before the cut | ? | Y | ? | ? | ? | ? | Y | Y | ? | ? | Y | ? | ? | P0 |
| Retake detection | ? | ? | ? | ? | ? | ? | ? | Y | ? | ? | ? | ? | partial | P1 |
| Shot detection | ? | Y | Y~ | ? | ? | ? | ? | ? | ? | ? | ? | ? | ? | P0 |
| Reframe to vertical or square that follows the subject | ? | Y | ? | ? | ? | ? | Y | partial | ? | partial | Y | partial | ? | P1 |
| Speaker-based multicam cut | Y | ? | ? | Y | ? | ? | ? | Y | ? | ? | ? | ? | ? | P1 |
| Long video to short clips | ? | ? | ? | ? | ? | ? | partial | Y | ? | ? | Y | partial | Y | P1 |
| Clip score with its reasons shown | ? | ? | ? | ? | ? | ? | ? | ? | ? | ? | partial | ? | ? | P1 |
| Rough cut from a prompt, script or length | partial | Y | ? | partial~ | ? | ? | partial | Y | partial | partial | Y | partial | partial | P1 |
| B-roll placement | ? | ? | ? | ? | ? | ? | ? | ? | ? | ? | partial | ? | partial | P1 |
| Plan shown and approved before the edit | ? | ? | ? | ? | ? | ? | ? | Y | ? | partial | ? | ? | ? | P0 |
| One undo step for each AI run | ? | ? | ? | ? | ? | ? | ? | partial | ? | ? | partial | ? | ? | P0 |
| AI tools work without internet | ? | N | ? | ? | ? | ? | ? | N | N | N | N | ? | N | P0 |
| Generated video, image or sound | ? | Y | ? | ? | ? | ? | Y | ? | Y | Y | Y | Y | Y | P1 |
| Text to speech | Y | ? | ? | ? | ? | ? | Y | Y | Y | Y | Y | Y | Y | P1 |
| Voice cloning with recorded consent | ? | ? | ? | ? | ? | ? | ? | Y | Y | ? | partial | partial | partial | P2 |
| Lip sync | ? | ? | ? | ? | ? | ? | ? | Y | Y | Y | ? | Y | partial | P2 |

Notes

- Resolve speech to text is Studio only. IntelliScript builds a timeline from a script.
- Premiere's Assistant has three permission modes and needs the internet. The N is for the Assistant. Other Premiere tools were not checked.
- Descript's Underlord can write a brief and wait. Each response has a Revert button that lasts for the session.
- OpusClip names four score factors but publishes no weights. The score is for paid users.
- Filmora AI camera tracking keeps a subject framed. A change of aspect ratio was not confirmed.
- OpusClip, Filmora and VEED clone voices. Their consent step was not checked. VEED lists lip sync in its API.
- Higgsfield Popcorn makes storyboard stills. A storyboard object in our timeline is a later idea, not in the target list.
- For Premiere, Descript and the web products, the N for offline use covers their AI tools only.
- Generation needs a cloud provider or a large GPU. Our P1 covers adapters that use the user's own key or MCP login.

## Libraries

| Feature | Resolve | Premiere | Final Cut | Avid | After Effects | Blender | CapCut | Descript | Runway | Higgsfield | OpusClip | Filmora | VEED | VOUY Video target |
| --- | --- | --- | --- | --- | --- | --- | --- | --- | --- | --- | --- | --- | --- | --- |
| Built-in effects and transitions | Y | Y | Y | ? | Y | Y | partial | ? | ? | ? | partial | Y | Y | P0 |
| Built-in sound effects | ? | ? | ? | ? | ? | ? | ? | ? | ? | ? | partial | partial | partial | P0 |
| Stock footage, images or music | ? | ? | partial~ | ? | ? | ? | partial | Y | ? | ? | partial | Y | partial | P1 |
| Licence and source kept with every asset | ? | ? | ? | ? | ? | ? | ? | ? | ? | ? | ? | ? | ? | P0 |
| Style and brand templates the user can save | ? | ? | ? | ? | ? | ? | ? | ? | ? | ? | partial | ? | Y | P1 |
| Saved agent skills | partial~ | ? | ? | ? | ? | ? | ? | Y | Y | ? | Y | ? | ? | P1 |

Notes

- CapCut premium stock adds a watermark path for free users. VEED stock access is on paid plans. OpusClip brand templates are limited by plan.
- Final Cut keeps some premium content for subscribers.
- Our sound effects are the CC0 Wyzowl kit. Do not bundle Mixkit, Pixabay or Pexels files.

## MCP and automation

| Feature | Resolve | Premiere | Final Cut | Avid | After Effects | Blender | CapCut | Descript | Runway | Higgsfield | OpusClip | Filmora | VEED | VOUY Video target |
| --- | --- | --- | --- | --- | --- | --- | --- | --- | --- | --- | --- | --- | --- | --- |
| Official MCP server | partial | N~ | ? | ? | partial | Y~ | N~ | Y | Y | Y | Y | ? | Y | P0 |
| Agent can edit an existing timeline over MCP | partial | N~ | ? | ? | ? | partial~ | N~ | Y | ? | ? | Y | ? | ? | P0 |
| MCP server without a paid plan or credits | N | N~ | ? | ? | N | Y~ | N~ | ? | N | N | N | ? | N | P0 |
| Dry run on write tools | ? | ? | ? | ? | ? | ? | ? | ? | ? | ? | Y | ? | ? | P0 |
| Agent can see rendered frames | Y~ | ? | ? | ? | ? | partial~ | ? | ? | ? | ? | ? | ? | ? | P0 |
| Separate permission for reading and writing | ? | Y | ? | ? | ? | ? | ? | ? | ? | ? | Y | ? | ? | P0 |
| MCP client that connects to other servers | ? | ? | ? | ? | ? | ? | ? | ? | ? | ? | ? | ? | ? | P0 |
| Cost shown before a paid job | ? | ? | ? | ? | ? | ? | ? | ? | partial | ? | Y | ? | ? | P1 |
| Public API, scripting or command line | partial | partial~ | ? | partial~ | Y | Y | N~ | Y | Y | Y | Y | ? | partial | P1 |

Notes

- Resolve MCP and external scripting are Studio only since 21.1.
- Adobe has a Run-Workflow MCP. It renders from After Effects projects and needs an organisation admin's key. It is not an editor for an open timeline. The N for Premiere comes from third-party pages.
- The official Blender Lab server came out in April 2026, according to directories and blogs. It works through the Python API.
- VEED's page and directories describe MCP for generation. Timeline editing was not confirmed.
- Runway returns an estimated credit cost in its API. OpusClip gives a free quote first.
- Client P0 means stdio and static headers. OAuth and SSE are P1, but Runway, Higgsfield, Kling and ElevenLabs need OAuth.

## Platform and pricing

| Feature | Resolve | Premiere | Final Cut | Avid | After Effects | Blender | CapCut | Descript | Runway | Higgsfield | OpusClip | Filmora | VEED | VOUY Video target |
| --- | --- | --- | --- | --- | --- | --- | --- | --- | --- | --- | --- | --- | --- | --- |
| Windows and macOS app | Y~ | Y | N | Y | Y | Y~ | Y~ | Y~ | N | N | N | Y | N | P0 |
| Native Linux app | partial~ | N | N | ? | N | Y~ | ? | ? | N | N | N | N | N | P0 |
| Free version | Y | N | N~ | Y~ | N~ | Y~ | Y | Y | Y | ? | Y | Y~ | Y | P0 |
| No watermark on free export | ? | n/a | n/a | ? | n/a | Y~ | ? | N | N | ? | N | N~ | N | P0 |
| Free export above 1080p | partial~ | n/a | n/a | partial~ | n/a | Y~ | ? | N | ? | ? | N | ? | N | P0 |
| AI tools without credits | ? | N | ? | ? | N~ | ? | N | N | N | N | N | N | N | P0 |
| Media stays on the user's disk | ? | partial | ? | ? | ? | ? | ? | partial | N | N | N | ? | N | P0 |
| Starts on weak hardware with a CPU fallback | ? | N | ? | ? | ? | ? | n/a | n/a | n/a | n/a | n/a | ? | n/a | P0 |
| Open source | N~ | N~ | N~ | N~ | N~ | Y | N~ | N~ | N~ | N~ | N~ | N~ | N~ | P0 |
| Install under 50 MB | ? | N~ | ? | ? | N~ | ? | ? | ? | n/a | n/a | n/a | N~ | n/a | P0 |

Notes

- Final Cut runs on Mac and iPad only. OpusClip and VEED also have mobile apps.
- Resolve on Linux: forum users report no H.264 or H.265 GPU decode and no AAC in the free edition.
- CapCut pages disagree on the watermark and on 4K, so both stay at ?.
- Resolve Studio and Filmora can be bought once. Premiere is subscription only.
- Adobe lists 8 GB of free disk for Premiere 27.0 and After Effects 27.0. Filmora lists 10 GB. These are space requirements, not download sizes, so the N in the 50 MB row is our inference.
- Adobe lists 4 GB of GPU memory as the minimum on Windows for both apps. Premiere no longer starts below its minimum. That was not checked for After Effects.
- Prices seen: Resolve Studio $295 once. Final Cut $299.99 once, or $12.99 a month. Media Composer Standard $259.99 a year. Runway Standard $15 a month. OpusClip Starter $15 a month. All need a recheck before public use. See nle.md and ai-editors.md.

## What the table tells us

1. **No product was confirmed for these P0 rows:** an undo history that survives a restart, AI tools that work offline, one lasting undo step per AI run, licence data on every asset, and an MCP client. These are openings, not proven gaps. Three-point editing, dynamics and loudness normalise also have no Y, but there the likely reason is our search.
2. **Free MCP editing is rare.** Resolve puts it in Studio. OpusClip needs a paid plan. Only Blender appears to offer a free one, and that is unverified.
3. **The strong editors and the strong AI tools are different products.** Resolve, Premiere, Final Cut and Avid lead on trims. Descript and OpusClip lead on plans, review and dry runs. VOUY should join the two.
4. **The basics decide quality.** Trims, multicam, retiming and interchange are where the four professional editors have the most Y marks. AI features will not cover for weak trims.
5. **Web products cannot match local work.** They need an upload, an account and credits.

## Corrections to the other notes

- `ai-editors.md` says external agent access for VEED was not checked. VEED has a page for its own MCP server. Reports on sign-in conflict.
- `nle.md` says Adobe has no official MCP server, from third-party pages. That may hold for the Premiere timeline. Adobe does document a Run-Workflow MCP for Firefly creative production, and an MCP server for Illustrator.
- `ai-editors.md` says to check before we claim visible beat markers as a difference. CapCut desktop has a Beat Sync option and Filmora has Auto Beat Sync. Whether they show editable beat markers was not checked. Do not claim cut to beat as unique.
- `motion-vfx.md` lists Blender 5.2 LTS as current. Manual pages for 5.3 are online. Whether 5.3 has shipped was not checked.

## Extra sources used for this table

All were read as search excerpts on 23 December 2026. None was opened in full.

- Resolve: https://www.blackmagicdesign.com/products/davinciresolve/edit , https://documents.blackmagicdesign.com/SupportNotes/DaVinci_Resolve_21_New_Features_Guide.pdf , https://documents.blackmagicdesign.com/SupportNotes/DaVinci_Resolve_20_New_Features_Guide.pdf , https://forum.blackmagicdesign.com/viewtopic.php?f=21&t=216212
- Premiere: https://helpx.adobe.com/premiere/desktop/organize-media/ingest-proxy-workflow/create-proxies.html , https://helpx.adobe.com/premiere/desktop/edit-projects/change-clip-speed/change-clip-speed-and-duration-using-time-remapping.html , https://helpx.adobe.com/premiere/desktop/add-video-effects/apply-video-effects/create-adjustment-layers.html , https://helpx.adobe.com/premiere/desktop/edit-projects/edit-video-using-text-based-editing/overview-of-text-based-editing.html , https://helpx.adobe.com/premiere/desktop/add-video-effects/commonly-used-effects/auto-reframe-overview.html , https://helpx.adobe.com/au/premiere-pro/using/auto-ducking.html , https://helpx.adobe.com/premiere/desktop/add-text-images/insert-captions/translate-captions.html , https://helpx.adobe.com/premiere/desktop/get-started/technical-requirements/adobe-premiere-pro-technical-requirements.html
- Final Cut Pro: https://support.apple.com/guide/final-cut-pro/create-optimized-and-proxy-files-verb8e5f6fd/mac , https://support.apple.com/guide/final-cut-pro/how-does-object-tracking-work-vere9b794f29/mac , https://support.apple.com/guide/final-cut-pro/use-auto-mask-or-magnetic-mask-ver574fc632c/mac , https://support.apple.com/guide/final-cut-pro/use-the-green-screen-keyer-effect-ver40b003bc/mac , https://support.apple.com/guide/final-cut-pro/enhance-audio-verc1fab873/mac , https://support.apple.com/en-us/102825
- Media Composer: https://www.avid.com/media-composer , https://www.avid.com/media-composer/text-based-editing , https://resources.avid.com/SupportFiles/attach/Media_Composer/2026/2026.8/Media_Composer_v2026.8_ReadMe.pdf
- After Effects and Adobe MCP: https://helpx.adobe.com/after-effects/desktop/get-started/technical-requirements/system-requirements.html , https://helpx.adobe.com/firefly/web/work-with-enterprise-features/creative-production/run-workflow-mcp-overview.html , https://helpx.adobe.com/illustrator/desktop/connect-with-other-apps-and-tools/about-using-ai-tools-with-illustrator.html
- Blender: https://docs.blender.org/manual/en/latest/video_editing/edit/montage/editing.html , https://docs.blender.org/manual/en/latest/video_editing/edit/montage/meta.html , https://docs.blender.org/manual/en/dev/video_editing/edit/montage/modifiers/color_balance.html , https://projects.blender.org/blender/blender-manual/commit/2ec3593488a6486bf600e11dc8a4d2d11f931ff8 . Third party on MCP: https://claude.com/connectors/blender , https://mcpplaygroundonline.com/blog/blender-mcp-server
- CapCut: https://www.capcut.com/resource/capcut-desktop-tutorial , https://www.capcut.com/resource/multicam-editing , https://www.capcut.com/resource/how-to-use-ease-out-in-capcut-keyframes , https://www.capcut.com/resource/translate-a-video
- Descript: https://help.descript.com/export-and-share/timeline-exports , https://help.descript.com/hc/en-us/articles/10255972601485-Apply-and-adjust-animations , https://help.descript.com/hc/en-us/articles/10119641262221-Creating-a-new-AI-Speaker , https://help.descript.com/repurpose/translate-overview
- Runway: https://help.runwayml.com/hc/en-us/articles/51601639579667-Creating-with-Runway-Agent , https://help.runwayml.com/hc/en-us/articles/23859696734611-Generating-speech-from-text
- Higgsfield: https://higgsfield.ai/creator-hub/help-center/ai-models/how-do-i-use-lipsync-voiceover-and-aspect-ratios , https://higgsfield.ai/creator-hub/help-center/tools/how-do-i-use-upscale
- OpusClip: https://www.opus.pro/pricing , https://www.opus.pro/tools/opusclip-captions , https://www.opus.pro/mcp
- Filmora: https://filmora.wondershare.com/filmora-features.html , https://filmora.wondershare.com/tech-spec.html , https://filmora.wondershare.com/guide-mac/ai-voice-cloning.html , https://support.wondershare.com/how-tos/filmora/about-os-of-computer-en.html
- VEED: https://www.veed.io/tools/veed-mcp , https://www.veed.io/tools/green-screen-editor , https://api.veed.io/docs , https://support.veed.io/en/articles/11653155-how-to-remove-background-from-your-videos
