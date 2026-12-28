# Professional NLEs: research notes

Date of research: 23 December 2026. Track: DaVinci Resolve, Adobe Premiere, Final Cut Pro, Avid Media Composer, Filmora.

## How to read the evidence tags

The research session could not open vendor sites. Requests to blackmagicdesign.com, helpx.adobe.com, support.apple.com, avid.com and filmora.wondershare.com failed at the network layer. Almost everything below comes from search results that summarise those pages. No vendor page was read in full. Check any item in the app or on the vendor page before you depend on it.

| Tag | Meaning |
| --- | --- |
| [O] | Official vendor page, seen only through a search summary |
| [S] | Trade press, reseller or third-party guide, seen only through a search summary |
| [F] | Individual user posts or reviews. Anecdotes, not measurements |
| [R] | Page opened and read directly |
| [U] | Unverified. No source found in this session, or sources conflict |

Prices are US dollars. Vendors change prices and run promotions often.

## 1. DaVinci Resolve (Blackmagic Design)

**Version.** 21.0 was announced in April 2026 and released in June 2026 [O][S]. 21.1 came in September, 21.2 in early November, 21.2.1 in early December, and 21.2.2 around 14 December 2026 [S]. Current: 21.2.2.

**Price.** Free edition, plus Studio at $295 one time [S]. Older comparisons say the free edition stops at UHD 60 fps, uses one GPU, and has no Neural Engine tools [S]. The free edition's 10-bit limit is unclear for 2026 [U].

**Layout.** One app split into full-screen pages, each for one job: Media, Cut, Edit, Fusion, Color, Fairlight, Deliver. 21.0 added a Photo page [O]. The exact page order is from general knowledge [U].

**Timeline model.** Track-based, on the Edit page. Tools are modes:
- A is selection, T is trim, B is blade [S].
- Trim mode covers ripple, roll, slip and slide in one tool. The part of the clip under the pointer decides which one runs [S for the four trims, U for the pointer detail].
- W turns on dynamic trim, which trims with J, K and L [S].
- Insert, overwrite, replace, place on top and ripple overwrite each have a key [S]. Fit to fill and append also exist [U].
- The Cut page is a second, faster editing view with smart bins added in 21.0 [S].

**Multicam.** 21.1 improved multicam controls. A copy of the release notes mentions keys to switch or cut up to 25 angles. The scripting API can now create and flatten multicam clips and run SmartSwitch [S].

**Proxies.** Built-in proxy media and a separate Proxy Generator app [U]. No current source found in this session.

**Colour.** Node-based grading on its own page [U]. 21.0 added a MultiMaster trim manager that makes several HDR and SDR deliverables from one timeline [S].

**Audio.** Fairlight page. 21.0 added folder tracks [S]. 21.2.1 raised the limit to 2048 audio buses and added ambisonic microphone support [S].

**AI, 2025-2026.**
- 21.0: IntelliSearch, Speech Generator, CineFocus, Blemish Removal, UltraSharpen, Motion Deblur, and others [S].
- 21.1: a native MCP server, so assistants such as Claude or ChatGPT can organise media, cut and render [O][S].
- 21.2: assistants can export frames, order thumbnails as a grid, and do more in Color and Fusion [S].
- 21.2.1: MCP support for skills [S].
- The MCP server and all external scripting are Studio only [S][F].

**Interchange.** AAF, FCP7 XML, FCPXML 1.8 to 1.10, EDL, OTIO and native DRT, as listed by a community MCP project [R]. The manual does not say which FCPXML versions are written [S].

**Common complaints.**
- 21.1 removed Python and external scripting from the free edition. Free plugins broke. Some users rolled back to 21.0.4 [S][F].
- Projects opened in 21.1 cannot be opened in 20.3.2 [S].
- "GPU memory is full" errors and crashes, mostly in Linux threads [F].
- On Linux the free edition lacks H.264 and H.265 GPU decode, and AAC audio does not work [F].
- Linux install is hard. Many users run it in a container [F].

## 2. Adobe Premiere

**Version.** The product is now called "Adobe Premiere", not "Premiere Pro" [O]. 26.0 shipped January 2026, 26.2 April, 26.3 June, 26.5 September, 27.0 November 2026. 27.0.1 is a bug-fix release [O].

**Price.** Subscription only. The current single-app price was not confirmed [U].

**Layout.** One window of dockable panels with saved workspaces [U]. 26.0 added two dark themes, a light theme and a high-contrast mode [O]. 27.0 adds Color Mode, which swaps the timeline for a Clip Grid to filter, sort and copy grades [O].

**Timeline model.** Track-based, with a separate tool per operation:
- Selection, Track Select, Ripple Edit, Rolling Edit, Rate Stretch, Razor, Slip, Slide, Pen, Hand [O].
- Insert and overwrite use comma and period. Lift and extract use semicolon and apostrophe [O].
- Q and W ripple-trim the previous or next edit to the playhead. This is the fast rough-cut method [O].
- 27.0 adds a Live Ripple Edit preference [O].
- Source patching and track targeting are separate controls on the track headers [U].

**Multicam.** Select clips, create a multi-camera source sequence, pick a sync method, then cut with number keys 1 to 9 during playback. Cuts are adjusted afterwards with the rolling tool. Audio can follow Camera 1 or unmute up to 32 channels [O].

**Proxies.** Ingest-time and attached proxies with a toggle button [U].

**Colour.** 27.0 retired the Lumetri Color panel. The Lumetri effect stays in the Effects panel. Adobe advises finishing Lumetri-heavy projects in 26.x first [O].

**Audio.** Essential Sound style panels and a track mixer [U]. No new source found.

**AI, 2025-2026.**
- 26.0: AI Object Mask [O].
- 26.2: footage search by content, called media intelligence [O].
- 26.5: Generative Media Tool for video and sound effects from text, and Paper Edit, which builds a sequence from selected transcript lines [O].
- 27.0: AI Assistant panel that reads the project and does edits from plain language [O].
- Adobe has no official MCP server, according to two third-party pages from November and December 2026. Several community servers exist that use CEP or UXP panels [S].

**Interchange.** Exports AAF, EDL (CMX3600), OMF and Final Cut Pro XML [O]. OTIO import and export shipped in 26.5 [O]. A 2026 fix covered XML exports that turned every transition into a cut [O].

**Common complaints.**
- Crashes and freezes through all of 2026, with users going back to the 2025 version [F].
- 27.0 Color Mode is reported as slow, lacking numeric entry, and unwanted by people who liked Lumetri. Others like it [F].
- One user reported 120 GB of memory use on a simple project in 27.0 [F].
- Computers below a minimum GPU memory can no longer launch the app [O]. It is not clear from the summary which version began this [U].
- Cancellation fees. Adobe agreed to a $150 million settlement with the US government in 2026 over early termination fees. Adobe denies wrongdoing [S].

## 3. Final Cut Pro (Apple)

**Version.** 12.0 on 28 January 2026, 12.2 on 9 April, 12.3 on 30 June, 12.4 on 29 September 2026 [O][S]. Mac and iPad only.

**Price.** $299.99 one time on the Mac, or as part of Apple Creator Studio at $12.99 a month or $129 a year. The iPad app is subscription only. Some premium content is for subscribers only [S].

**Layout.** One window: browser, viewer, inspector, timeline [U]. Few modes and few floating panels.

**Timeline model.** The magnetic timeline has no fixed tracks.
- Clips in the primary storyline close gaps by themselves [O].
- Other clips connect to a primary clip and move or delete with it [O].
- Hold the grave accent key to keep connected clips in place while you edit the primary clip [O].
- The Position tool (P) turns magnetism off. It overwrites what it lands on and leaves a gap clip behind [O].
- The Trim tool (T) does ripple, roll, slip and slide [O for the tool, U for the full list].
- Append, insert, connect and overwrite are E, W, Q and D [O].
- Roles replace tracks for sorting. Audio lanes group sound by role on screen only. They do not change the project [O].
- 12.4 adds a two-up display that stays on while trimming, and a shortcut to swap primary clips [S].

**Multicam.** Angles may mix formats and frame rates. The angle viewer shows banks of 2, 4, 9 or 16. Apple advises proxy playback for many angles. The often quoted 64-angle limit was not confirmed [O][U].

**Proxies.** Built in, with a playback setting. 12.4 generates HEVC proxies instead of H.264 [S].

**Colour.** 12.4 adds Auto Mask and a new Match Color tool [S].

**Audio.** Beat detection arrived in 12.0 [O].

**AI, 2025-2026.** Transcript Search and Visual Search in 12.0, on Apple silicon only [O]. Generate Captions (US English) and Edit Detection in 12.4 [S].

**Interchange.** Native format is FCPXML. File > Export XML is a menu item [F]. No native AAF or OTIO export was confirmed [U].

**Common complaints.**
- 12.3 bugs: stuck playhead, failed scrubbing, failed exports [F].
- Library or render-file corruption. Users fix it by exporting XML into a new library, or by deleting render files [F].
- Colour tools and cross-platform support are seen as weak in reviews [F].
- New features and content split between buyers and subscribers [S].
- Minimum macOS rises quickly. Sources disagree on what 12.4 needs [U].

## 4. Avid Media Composer

**Version.** 2026.8, around 1 September 2026 [O][S].

**Price.** Media Composer First is free. Standard is $259.99 a year or $39.99 a month. Ultimate is $539.99 a year or $79.99 a month. Enterprise is reported as $899.99 a year by one source and unpublished by others [S].

**Layout.** Bins, a Source/Record monitor pair and a timeline, with workspaces [U]. Reviews call the interface dated [F].

**Timeline model.** Track-based and strict about sync.
- Splice-in (insert) and overwrite are separate from the source side [S].
- Segment mode has two tools: red Lift/Overwrite and yellow Extract/Splice-in. Both on together make the Smart Tool. The top half of a track gives red, the bottom half gives yellow [S].
- Trim mode (U) works on the outgoing side, the incoming side, or both. M and slash trim about ten frames, comma and period trim one [S].
- Removed material leaves filler, not empty space [S].
- Sync locks and track selectors protect other tracks [U].

**Multicam.** Group clips with split views [U]. New in 2026.8: PhraseFindAI Multicam Auto Cut makes an editable first pass that follows the speaker in the transcript, with cuts on speech boundaries [O][S].

**Proxies.** Supported [U]. No current source found.

**Colour and audio.** Built-in colour correction and mixing [U]. Audio usually moves to Pro Tools by AAF [U].

**AI, 2025-2026.** ScriptSync and PhraseFind, reported as Ultimate and Enterprise only [S]. Editable AI transcripts [S]. "Ready to Edit" content preparation, and a preview of a Google Gemini panel [S].

**Interchange.** AAF is the usual route [U]. 2026.8 updates the OTIO adapter to 2.0. The API and SDK gained OTIO import and export [S].

**Free tier.** First is reported to lose its track and resolution limits in 2026.8 [S].

**Common complaints.**
- 2026.8 blocks the unsupported way some third-party storage imitated NEXIS. Bin locking now needs Avid NEXIS or the Enterprise tier [S].
- Price rises and paid add-ons [F].
- Old interface and slow onboarding [F].

## 5. Wondershare Filmora

**Version.** Filmora 16. Vendor pages give September 2026. The press release is dated 9 October 2026. A 16.1 section exists on the What's New page, without a confirmed date [O].

**Price.** Vendor pages conflict. The product facts page lists Basic at $49.99 a year on Windows and $69.99 on Mac, Advanced at $59.99 a year on Windows, and a perpetual licence at $79.99 on Windows and $99.99 on Mac. The perpetual licence includes 1,000 AI credits. Extra credits are $9.99 a month for 2,000 [O].

**Layout.** One window: media and effects library, preview, properties, timeline [U].

**Timeline model.** Track-based with an optional magnetic timeline that snaps clips and closes gaps [O]. Auto Ripple is a separate setting [O]. Version 15 added two timelines at once [S]. Roll, slip and slide tools were not found in the shortcut pages [U].

**Multicam.** Up to 16 angles. Sync by audio, first frame or first marker. Click an angle during playback to cut [O].

**Proxies.** Supported, aimed at slower computers [O].

**Colour.** Presets, HSL and three-way colour wheels [O]. 16.0 adds Color Mask. 16.1 adds gradient and feather [O].

**Audio.** Ducking [O]. Version 15 added a 32-bit audio pipeline, audio gain and loudness normalisation [O][S].

**AI, 2025-2026.** AI Mate chat assistant and AI Extend in 15 [S]. Idea to Video agent in 15.6 [O]. AI Media Analysis in 16, which tags footage, finds highlights and flags unusable shots [O]. AI Smart Search in 16.1 [O].

**Interchange.** Vendor pages say it imports compatible timeline XML with relinking, and exports FCP7 XML for Premiere and Resolve [O].

**Common complaints.**
- Watermark on free exports. This is the top complaint in a Capterra summary of fewer than 40 comments [F].
- Auto-renewals people did not expect, slow or refused refunds [F].
- The best effects cost extra [F].
- AI features consume credits [O].

## Default shortcuts

Win is Windows, Mac is macOS. One key with no label means both. A dash means no source was found. The VOUY column is our proposal, not a fact about any product.

| Action | Resolve | Premiere | Final Cut Pro | Media Composer | Filmora | VOUY proposal |
| --- | --- | --- | --- | --- | --- | --- |
| Play reverse, stop, forward | J K L [U] | J K L [O] | J K L [U] | J K L [S] | - | J K L |
| Mark in, out | I, O [U] | I, O [S] | I, O [U] | I, O or E, R, sources conflict [U] | I, O [O] | I, O |
| Mark clip | X [U] | X [U] | X [U] | T [S] | - | X |
| Clear in and out | Alt/Opt+X [U] | - | Opt+X [U] | G [S] | - | Alt/Opt+X |
| Selection tool | A [S] | V [U] | A [O] | Shift+Tab toggles Smart Tools [S] | V [O] | V |
| Blade tool | B [S] | C [U] | B [O] | - | C [O] | C |
| Cut at playhead | Ctrl/Cmd+B [S] | Ctrl/Cmd+K [O] | Cmd+B [O] | - | Ctrl/Cmd+B [O] | Ctrl/Cmd+K |
| Cut all tracks | - | Ctrl/Cmd+Shift+K [O] | Shift+Cmd+B [O] | - | - | Ctrl/Cmd+Shift+K |
| Trim tool or mode | T [S] | Shift+T (Win) [O], Mac key conflicts [U] | T [O] | U [S] | - | T |
| Ripple tool | T [S] | B [O] | T [U] | Shift+F, conflicting [U] | - | B |
| Roll tool | T [S] | N [O] | T [U] | U, both sides [S] | - | N |
| Slip | T [S] | Y [O] | T [U] | inside trim mode [S] | - | Y |
| Slide | T [S] | U [O] | T [U] | inside trim mode [U] | - | U |
| Trim start to playhead | Shift+[ [S] | Q, ripple [O] | Opt+[ [O] | Top, key not found [U] | Alt/Opt+[ [O] | Q, ripple |
| Trim end to playhead | Shift+] [S] | W, ripple [O] | Opt+] [O] | Tail, key not found [U] | Alt/Opt+] [O] | W, ripple |
| Trim to playhead, no ripple | - | Ctrl+Alt+W or Opt+W for next edit [O] | - | - | - | Alt/Opt+Q, Alt/Opt+W |
| Extend edit to playhead | E [O, version 11 guide] | E [O] | Shift+X [O] | - | - | E |
| JKL trimming | W, dynamic trim [S] | in trim mode [O] | - | in trim mode [U] | - | in trim mode |
| Insert | F9 [S] | , [O] | W [O] | V [S] | - | , |
| Overwrite | F10 [S] | . [O] | D [O] | B [S] | - | . |
| Replace | F11 [S] | - | - | - | - | F11 |
| Place on top or connect | F12 [S] | - | Q [O] | - | - | F12 |
| Ripple overwrite | Shift+F10 [S] | - | - | - | - | Shift+F10 |
| Append | Shift+F12 [U] | - | E [O] | - | - | Shift+F12 |
| Lift | - | ; [O] | Opt+Cmd+Up, a different lift [O] | Z [S] | - | ; |
| Extract | - | ' [O] | - | X [S] | - | ' |
| Ripple delete | Shift+Delete [O, version 11 guide] | Shift+Delete [S] | Delete [U] | X on a marked range [S] | Shift+Delete [O] | Shift+Delete |
| Close gap | - | - | automatic [O] | - | Alt+Del Win, Opt+D Mac [O] | Alt/Opt+Delete |
| Position tool | - | - | P [O] | - | - | P |
| Range tool | - | - | R [O] | - | - | R |
| Snapping | N [O, version 11 guide] | S [U] | N [O] | - | - | S |
| Marker | M [S] | M [U] | M [U] | - | M [U] | M |
| Multicam angle 1 to 9 | number keys [U] | 1 to 9 [O] | 1 to 9 [U] | - | click in viewer [O] | 1 to 9 |
| Shortcut editor | Ctrl+Alt+K, Cmd+Opt+K [S] | Ctrl+Alt+K, Cmd+Opt+K [O] | Opt+Cmd+K [U] | Settings > Keyboard [S] | Ctrl+Alt+K [O] | Ctrl+Alt+K, Cmd+Opt+K |

Notes on conflicts:
- Resolve Shift+[ is described as "trim start" in some guides and "ripple start" in others.
- Media Composer ships more than one layout. The "MC English (United States)" preset is reported with marks on E and R. I and O also work there.
- The Filmora key lists date from versions 9 to 11. They may have changed in 16.
- The same key means different things in each app. B is blade in Resolve and Final Cut, ripple in Premiere, and overwrite in Media Composer. V is selection in Premiere and splice in Media Composer. Q and W are trims in Premiere, and connect and insert in Final Cut.

## Patterns worth adopting

1. **Shortcut presets as data.** Ship VOUY, Premiere, Resolve, Final Cut and Media Composer key maps as plain files. Filmora 16 offers Premiere and Final Cut presets [O]. Add a visual key map with search and conflict warnings. Fill the preset files from the real apps, not from the unverified cells above.
2. **Track timeline first, magnetic as an option.** Four of the five products are track-based. Filmora shows that magnetism can be a switch. Copy two Final Cut ideas: attached clips that follow a parent clip, and one held key that suspends the link.
3. **One trim tool plus separate tools.** Let T choose ripple, roll, slip or slide from the pointer position. Keep B, N, Y and U for people who want fixed tools. Every trim should call the same engine operation.
4. **Q and W ripple trims to the playhead.** This is the fastest way to rough cut.
5. **Two-up trim display.** Show the outgoing and incoming frames for the whole trim, as Final Cut 12.4 now does.
6. **Paper edit.** Build a sequence from selected transcript lines, as in Premiere 26.5. Run it on a local transcript.
7. **Speaker-based multicam first pass.** Avid cuts on speech boundaries and returns normal, editable cuts. Do the same, and never bake the result.
8. **Search by words and by picture.** Resolve, Premiere, Final Cut and Filmora all have a form of this now.
9. **MCP for everyone.** Resolve limits MCP to Studio. Adobe has none. A free, native MCP server is a clear difference for VOUY. Return frames and thumbnail grids so the assistant can see its work.
10. **Sync locks and visible sync offsets.** Show how many frames a linked pair has drifted.
11. **Roles or tags on clips.** Use them to sort, mute, colour and export stems without moving clips between tracks.
12. **Focused workspaces on one timeline.** Keep the timeline in reach in every workspace. Premiere's Clip Grid idea is useful for matching grades.
13. **Interchange with a loss report.** List what each export will drop before writing the file. Support FCP7 XML, FCPXML, OTIO, EDL and AAF, in that order of effort for value. The order is our judgement.

### Measured interchange losses

A community project tested round trips in Resolve Studio 19.1.3.7 [R]. It is one tool, one test timeline and an older version. It is still the best data found.

| Format | Relinks moved media | Transform kept | Item markers | Timeline markers | Other loss |
| --- | --- | --- | --- | --- | --- |
| DRT | no | yes | yes, but see note | yes | Resolve only |
| FCP7 XML | yes | all but FlipX | no | no | colours |
| AAF | yes | no, reset to defaults | no | yes | colours |
| FCPXML 1.10 | yes | yes | no | no | one audio track, colours |
| OTIO | no, import failed | yes | yes | yes | source data, colours, flags |
| EDL | no | not applicable | no | no | one video and one audio track only |

Note: the same page says a later test found clip markers missing from the exported DRT file.

Lesson for VOUY: test every exporter with a complex timeline, moved media and markers. A flat cut passes in every format and proves nothing.

## Complaints we should fix

| Complaint | Seen in | What VOUY should do |
| --- | --- | --- |
| Crashes and freezes during normal edits | Premiere, Final Cut, Resolve | Save every edit to a journal. Recover to the last edit. Run decoders and plugins so a failure cannot take down the UI. |
| Out of GPU memory | Resolve, Premiere | Set a memory budget. Drop preview quality before failing. Always keep a CPU path. |
| App refuses to launch on older hardware | Premiere | Start anyway with reduced preview, and say why. |
| Project cannot go back to the older version | Resolve | Version the file format. Keep a backup before migration. Open unknown fields without deleting them. |
| Library or cache corruption | Final Cut | Keep the project as small readable files. Keep caches separate and safe to delete. |
| Features moved behind a paywall | Resolve scripting, Avid bin locking, Final Cut content | No tiers. Scripting, MCP and export are the same for all users. |
| Subscriptions, renewals, cancellation fees | Premiere, Filmora | No account and no payment in the app. |
| Watermark on export | Filmora | Never add one. |
| Credits for AI | Filmora | Local models or the user's own key. Show the provider and any cost before a job runs. |
| Tool removed or replaced in an update | Premiere Lumetri | Keep old effects loading and editable. Offer the new way beside it. |
| Poor Linux support and missing codecs | Resolve | Test H.264, H.265 and AAC on Linux in every release. Check patent and licence terms for each codec. |
| Transitions or tracks lost in exchange files | Premiere, Resolve | Round-trip tests and the loss report above. |
| Hard to learn, old interface | Media Composer, Resolve | Good defaults, searchable commands, and tooltips that show the key. |

## Open points

- Vendor pages need a direct read. The network rules must allow the five vendor domains first.
- Default keys for Media Composer (Top, Tail, Extend, Add Edit) and Filmora (JKL, insert, overwrite) were not found.
- Current Premiere price was not confirmed.
- Final Cut 12.4 minimum macOS has conflicting reports.
- Track targeting, three-point and four-point editing were not covered by any source found. The usual rule is that three marks set the fourth, and four marks force a choice between speed change and trimming [U].

## Sources

DaVinci Resolve
- https://www.blackmagicdesign.com/media/partial/release/20260414-01
- https://www.blackmagicdesign.com/media/partial/release/20260908-03
- https://documents.blackmagicdesign.com/SupportNotes/DaVinci_Resolve_11_Mac_Keyboard_Shortcuts.pdf
- https://www.newsshooter.com/2026/09/07/blackmagic-design-davinci-resolve-21-1/
- https://www.newsshooter.com/2026/11/04/blackmagic-design-davinci-resolve-21-2/
- https://www.newsshooter.com/2026/12/02/blackmagic-design-davinci-resolve-21-2-1/
- https://www.newsshooter.com/2026/12/14/blackmagic-design-davinci-resolve-21-2-2/
- https://www.cined.com/davinci-resolve-21-1-released-ai-assistant-integration-via-mcp-individual-hdr-trims-and-python-scripting-moves-to-studio/
- https://www.videomaker.com/reviews/software/davinci-resolve-21-review-blackmagic-turns-its-editor-into-a-full-creative-hub/
- https://petapixel.com/2026/06/03/davinci-resolve-21-officially-released-with-new-photo-editing-ai-tools-and-much-more/
- https://forum.blackmagicdesign.com/viewtopic.php?f=21&t=240062
- https://forum.blackmagicdesign.com/viewtopic.php?f=44&t=239905
- https://xere.my/journal/davinci-resolve-21-1-free-python-scripting-removed-lua-benchmark/
- https://larryjordan.com/wp-content/uploads/2024/09/Resolve_shortcuts-1.pdf
- https://pixflow.net/blog/davinci-resolve-keyboard-shortcuts/
- https://bbs.archlinux.org/viewtopic.php?id=308492
- https://discuss.cachyos.org/t/davinci-resolve-crashes-randomly/33526
- https://github.com/samuelgursky/davinci-resolve-mcp/blob/main/docs/guides/headless-edit-loop.md (read directly)
- https://github.com/samuelgursky/davinci-resolve-mcp/blob/main/docs/kernels/timeline-conform-interchange-kernel.md (read directly, in part)

Adobe Premiere
- https://helpx.adobe.com/premiere/desktop/whats-new/release-notes.html
- https://helpx.adobe.com/premiere/desktop/whats-new/whats-new.html
- https://community.adobe.com/announcements-727/welcome-to-adobe-premiere-27-0-1655028
- https://helpx.adobe.com/premiere/desktop/correct-color/color-mode-fundamentals/lumetri-color.html
- https://helpx.adobe.com/premiere/desktop/get-started/keyboard-shortcuts/default-keyboard-shortcuts.html
- https://helpx.adobe.com/premiere/desktop/get-started/tour-the-workspace/tools-panel-and-options-panel.html
- https://helpx.adobe.com/premiere/desktop/edit-projects/set-up-multi-camera-sequences-for-editing/create-and-edit-a-multi-camera-target-sequence.html
- https://helpx.adobe.com/premiere-pro/using/formats-exported-directly-premiere-pro.html
- https://community.adobe.com/bug-reports-728/premiere-pro-constant-crashes-bugs-despite-paid-subscription-1621369
- https://community.adobe.com/bug-reports-728/color-mode-laggy-and-unresponsive-1657683
- https://community.adobe.com/bug-reports-728/premiere-pro-27-0-jumps-to-120-gb-of-memory-use-on-a-simple-project-then-crashes-every-time-1657292
- https://www.justice.gov/opa/pr/adobe-agrees-150-million-settlement-and-injunction-resolve-alleged-violations-restore-online
- https://www.premierecopilot.com/en/blog/premiere-pro-mcp
- https://chatcut.io/blog/premiere-pro-mcp

Final Cut Pro
- https://support.apple.com/102825
- https://support.apple.com/guide/final-cut-pro/keyboard-shortcuts-ver90ba5929/mac
- https://support.apple.com/guide/final-cut-pro/intro-to-the-magnetic-timeline-verb8fcfc133/mac
- https://support.apple.com/guide/final-cut-pro/arrange-clips-in-the-timeline-verc147f195/mac
- https://support.apple.com/guide/final-cut-pro/connect-clips-ver7a77ef9e/mac
- https://support.apple.com/guide/final-cut-pro/organize-the-timeline-with-audio-lanes-verb71cb913/mac
- https://support.apple.com/guide/final-cut-pro/multicam-editing-tips-verb1160b2d/mac
- https://larryjordan.com/articles/heres-whats-new-in-apple-final-cut-pro-v12-4-12-3/
- https://www.macrumors.com/2026/01/14/final-cut-pro-one-time-vs-creator-studio/
- https://macrumors.com/2026/01/28/apple-creator-studio-now-available
- https://discussions.apple.com/thread/256325757
- https://discussions.apple.com/thread/256367453

Avid Media Composer
- https://www.avid.com/resource-center/whats-new-avid-media-composer-2026-8
- https://www.avid.com/press-room/2026/08/avid-shows-the-future-of-agentic-editing-at-ibc2026
- https://www.cined.com/avid-media-composer-2026-8-coming-soon-ai-multicam-cutting-an-uncapped-free-tier-and-a-bin-locking-shake-up/
- https://www.redsharknews.com/avid-media-composer-2026-8-binning-bin-locking
- https://www.newscaststudio.com/2026/08/27/avid-media-composer-20068/
- https://shade.inc/blog/avid-media-composer-for-video-production
- https://www.editorskeys.com/blogs/news/avid-media-composer-keyboard-shortcuts-pdf-cheat-sheet
- https://shortcutposters.com/media-composer-mac-keyboard-shortcuts-poster/
- http://www.paul-sampson.ca/MyWebSiteStuff/PDF/TRIM%20MC.pdf

Filmora
- https://filmora.wondershare.com/product-facts.html
- https://filmora.wondershare.com/whats-new-in-filmora-video-editor.html
- https://support.wondershare.com/how-tos/filmora/whats-new-in-filmora-16.html
- https://www.prnewswire.com/news-releases/wondershare-filmora-16-launches-to-make-professional-video-creation-more-accessible-with-ai-302902469.html
- https://filmora.wondershare.com/guide/keyboard-shortcuts-on-windows.html
- https://filmora.wondershare.com/guide-mac/keyboard-shortcuts-for-mac.html
- https://filmora.wondershare.com/keyboard-shortcut-presets.html
- https://filmora.wondershare.com/multicam-editing.html
- https://filmora.wondershare.com/guide/magnetic-timeline.html
- https://filmora.wondershare.com/guide/proxy-video-editing.html
- https://www.capterra.com/p/186540/Filmora/
- https://ie.trustpilot.com/review/wondershare.net
