# Changelog

## 0.6.1

- Pictures added to a request show as small previews in the box and in the chat. Other files are chips with their kind and size. A click opens a picture, a design or a text large
- A request can be only files, without words
- Agents get the content of added texts, such as a brief, a table or code. The app says when a file is of a kind that they cannot read
- The page stays in view when the chat moves to the side, and new screens of an agent come into view unless you moved the canvas since you asked
- Parts of the canvas that are still being drawn have the color of the page
- Tips go away with a click, also those that were still to come

## 0.6.0

- The chat with agents can stand at the side: a Chat tab in the right panel, 320 to 560 wide. A button in the chat or `Ctrl+Shift+B` moves it there and back, with its text and running agents. The app remembers the place and the width
- The chat and its box are one card over the canvas. Finished steps fold into one line that says how long the work took
- Small pictures under an answer show the frames an agent made. A click goes to one
- The selection can be left out of a request
- New start screen: ask for a design right there, or start with a size, a recent file or a template. The last files are listed by folder at the left
- A page with all templates, by kind. The search finds templates too

## 0.5.0

- Design with AI: a button at the end of the tools opens a bar for requests. Agents draw in the open design, also in work that is not saved yet, while you can go on
- The tools move to the side of the canvas while the bar is open
- Picks for the model, its thinking level, its options and the number of agents, with favorites and search
- Works with Claude Code, Codex, Cursor, OpenCode, Pi, Oh My Pi, Muse, Devin, Grok, fx, Hermes, Antigravity and Vouy, and others from the registry of the Agent Client Protocol. Each keeps its own sign-in
- Claude Code, Codex, OpenCode, Pi and Grok get the design tools and nothing else. The others are off until you allow them
- Chats belong to a design, get their title from the agent, fold to one line and are there after a restart. Each request can be undone from the chat
- Several agents can work side by side, each on its own frames, with named cursors that say what they do. Click one to follow or stop it
- Agents have guides for layout, type, color, components, websites and checks of their own work
- Text fields can have several lines

## 0.4.0

- New glass lens that never folds the picture behind it, with a thinner color fringe, inner light, a tint and a legibility setting. Presets Pill and Dark are new. Merge glass turns several shapes into one piece of glass
- Tiles are drawn on every core, and the coarsest drafts are drawn in blocks
- A large file is read on two threads, and a large design is saved in the background
- A window that is not in use gives memory back after a second
- Ready gradients, mesh gradients, grain and textures
- Auto layout can be a grid of columns
- Offset path, live corners, width profiles, image trace and text along a path. New tool design_shapes
- 105 ready blocks and 31 whole designs
- Handles on the canvas for gradients, shadows, padding and gap
- A search field over the Design tab
- Keyboard shortcuts can be changed, with a preset of Figma keys
- More names for screen readers, also in the merge dialogs
- Start from a screenshot is on the start screen
- Prototypes react to views, scrolling, the pointer position, value changes, long press, swipe, pinch and focus. Layers can be dragged with limits and snap points
- Form fields that can be typed into, with a check that shows errors
- Timelines can follow the scroll position, and the web page of a prototype now plays timelines
- Hover, pressed, focus and disabled states for a component in one step
- A phone on the same network can open the prototype, after you turn that on
- Design files have format version 2. Files of version 1 open as before. Version 0.3.0 does not open files of version 2
- Websites can start as a page, blog, docs, portfolio, store front or link page. Stores link to a payment page of a provider
- Search, filter buttons, pages of a list, tags, larger pictures on click and lists of headings on websites
- Translations of pages, hiding a page from search engines, a setting for where the tablet style starts, and more effects on scroll and hover
- Narrower copies of large pictures and smaller fonts on websites
- A speed and accessibility report before export, a preview of three widths side by side, and publishing to GitHub Pages through Git after a question
- Screenshot rebuild takes apart round gradients and two shadows, makes vector layers of small one color marks and auto layout of even rows and columns, and tries weights, sizes and places of texts
- One design system from several screens, applied to other layers, and variations of a frame. New tool design_system
- Code with components as React or Tailwind, and SwiftUI
- Plugins: scripts in a small language of their own that change the design. No network, and files only in a folder you allow
- Editing one design together on a local network, encrypted, with an invite code

## 0.3.0

- Rebuild a screenshot as a design: an agent measures the picture, gets a draft with real layers, fits the texts and compares both until they no longer get closer. New tools design_replicate and design_compare
- Recreate a screenshot in the app: pick, paste or right click a picture and get a frame of its size, with the original to lay over the design, a match in percent and a request to copy for an agent
- Agents can propose changes to the file you have open. Look at before and after, then accept or reject. Several agents can do so at once. New tool design_propose
- Agents see which page and layers are selected in the open window, and can list comments that contain @agent
- Paste layers copied in Figma. On Linux with Wayland it depends on the desktop
- Import a folder of Figma and SVG files. Designs that exist are kept
- Web pages open as designs: .html files with the CSS and pictures in their folder become layers with auto layout. No script runs and nothing is loaded from the web
- Animations can be saved as MP4 and WebM with ffmpeg, when it is installed
- PDF files hold vectors, and text that can be selected
- Websites can have collections of entries from CSV or Markdown, a page for each entry, an RSS feed, and forms
- Design tokens in and out as W3C JSON and CSS, and out as a Tailwind 4 theme or a DESIGN.md page. New tool design_tokens
- Compare and merge design files in the app, on the command line and with Git. New tool design_diff
- Pick a color from the canvas with I
- WebP and GIF pictures can be placed. A GIF gives its first frame
- Space between paragraphs, text direction, first layer on top, and where a variable is offered
- The review finds numbers that were typed although a variable has the same value

## 0.2.1

- Designs with many layers take much less memory. Copies of a layer are shared, and parts a layer does not use take no room
- On Linux only one graphics driver is loaded in place of two
- Shadows, glass and laid out text are freed too when nothing happens for a few seconds

## 0.2.0

- The window is calmer: the header holds the menu, the file, the switch between Design, Animate and Website in the middle, zoom, present and Export. Undo, redo and search are on the dock
- The right panel shows only what a layer has. One row of buttons adds a fill, stroke, effect, layout grid or export
- Rare settings open with one button per section, sections fold with a click on their title, and both are remembered
- Pages fold into one line, and layers inside a selected layer are tinted
- The start screen has a search field, larger pictures of recent files and the time they were saved. Right click takes a file off the list
- Search with Ctrl+K starts with the commands used last and those that fit the selection
- On a page with few layers, a short line above the dock says what the tool in hand does
- The right click menu is shorter and keeps the rest under More. View settings such as rulers and snapping are in the zoom menu
- Narrow windows show the three modes as icons
- Animate mode has a timeline with keyframes, clips, scrubbing, snapping, zoom and loop
- Moving or changing a layer at a moment writes keyframes, and the resting design stays as it was
- 41 ready animations to enter, stress, loop and exit, with small moving previews and a delay between several layers
- Curves and springs for each animation, with a graph to drag
- The path of an animated layer is shown on the canvas
- Animations can be copied to other layers
- Export of an animation as GIF, PNG pictures, moving SVG and CSS keyframes
- Prototypes play the timeline of a frame each time it is shown. Restart also starts delays again
- New tool design_motion lets an AI agent animate layers and see several moments in one picture
- Website mode: frames become pages of a site, with addresses, titles, links and settings for phones
- Export site writes HTML, one style sheet, pictures and fonts into a folder. It asks before it replaces files
- Preview opens the site in your browser
- Start a page with a few sections, and add a header, opening, features, picture, quote, prices, questions, call to action or footer
- Layers can appear on scroll, react to the pointer, move against the scrolling or run by as a band
- A list shows what is missing on the site and leads to the layer
- New tool design_site for agents, and the command vouy-design site FILE FOLDER
- Write whole screens from short markup with design_write, and read any layer as markup with design_markup
- Review the page: a list of problems with contrast, cut off text, touch targets, alignment, colors and leftovers. Repair one or all of them in one step
- 21 ready blocks for apps and websites in the assets panel, with light and dark variables. Click or drag to place them
- Six templates on the start screen: phone app, landing page, dashboard, portfolio, pitch deck and social posts
- New tools for agents: design_guide, design_write, design_markup, design_blocks and design_review
- Repeat grid: turn a layer into a grid of copies and drag its handles for more
- Fill with data: put a pasted list, spreadsheet cells, a CSV or JSON file, or sample words into all copies at once
- The color picker shows shades of a color, the contrast of a text and a button that fixes it, and the main colors of a picture
- See the canvas without red, green or blue, or in gray
- Remove a plain background from a picture, on your computer
- Versions: earlier versions of a file are kept on your computer. Name one, look at it and go back to it
- Join layers with arrows that stay attached, with a label and different ends
- Sections: named areas on a page around frames
- Type +20, *2 or /2 in a number field to change each selected layer from its own value
- A pasted CSS color fills the selected layers
- Agents: new tools design_repeat, design_colors and design_arrows, and sections in design_arrange
- Moving and editing layers in documents with tens of thousands of layers no longer slows down with the size of the document
- Canvas tiles and decoded pictures are kept in memory once, and the canvas keeps only what the window needs
- Memory that is not needed is given back when nothing happens for a few seconds
- Undo keeps up to 500 steps and about 96 MB, but never fewer than 20 steps
- New window: header and panels form one quiet frame around a canvas with round corners, with the tools in a round dock on it
- Buttons in the header show and hide each side panel
- Start screen with common sizes drawn in their real proportions, and recent files with pictures
- Command palette for commands, layers, pages and files
- Bar with the most used actions above the selection
- Five icons at the left for layers, assets, variables, find and comments. Design, Prototype and Inspect at the right
- Names on all buttons, fields and lists for screen readers
- Assets tab with pictures of the components, placed by click or drag
- Search in the layer list
- Variables tab: collections with modes as columns, folders, and values that follow other variables
- Fields and colors in the inspector take a variable, and a page or layer chooses its mode
- Find and replace in texts and layer names, renaming of many layers, and commands that select what is alike
- Comments: pins on the canvas with answers, and a list of them
- Numbers change by dragging their label; sliders and an angle dial
- Windows program, installer and portable zip, built on Linux
- A message when the window can not be opened, instead of a program that runs without one
- Short animation when the view jumps, off when the system asks for less motion
- Variants with properties and values, component properties for visibility, text and swapped instances
- A list of what an instance changed, reset of single changes, and pushing changes to the main component
- Design files as libraries, with updates
- Glass with light, refraction, depth, dispersion, frost and splay, and six presets
- Blurs that grow from one point to another
- Code names the variables that layers follow
- Prototype links with overlays, scrolling, smart animate, springs and conditions
- Points and curves can be edited in any shape; masks, scaling, and more settings for text and pictures
- Guides, layout grids and equal gaps
- Inspect tab with sizes, colors, fonts and variables, and code as CSS, Tailwind, HTML and React
- Export settings on layers with format, size and suffix, and "Export all"
- Figma files open from the start screen, the menu and by dropping them. A sheet lists what was changed or left out and the fonts that are missing
- Tools for agents: `design_variables`, `design_prototype`, `design_find`, `design_guides`, `design_export_settings` and `design_export_all`; glass and blurs; variants and properties in `design_component`; code as HTML and React with Tailwind; variables as CSS and JSON
- A drag under a large glass follows the pointer. What moves is less sharp until it stops
- A new link between frames dissolves instead of jumping
- The CSS of a vector shape names its fill and stroke in place of a background
- Geist and Geist Mono can be used in designs
- SVG masks with black parts over white ones are cut out, and other masks that look different are noted
- Presenting leaves out main components when it steps through the frames
- The tools for agents say which fonts are missing also when they read or export
- Code looks like the design in more cases: turned layers, line heights, gradient texts, strokes outside, ovals and several fills. The pictures it needs can be exported with it
- A component that takes the place of another one has its own size
- Menus on the start screen, dialogs and the panels can be used with the keyboard. Tab goes through the controls and stays inside a dialog, and the layer list has arrows
- A thin bar shows where a menu, a panel or a list scrolls
- Search finds the start sizes, and says in which frame a layer is
- An instance from a library that was removed names the library
- Saving while you type in a text keeps the text open
- Open menus and the color picker have the keyboard: arrows and Tab move, Enter picks, and the layer behind stays as it is
- Number fields take whole sums such as `10+20*3` and leave the old value when they can not read the new one
- A hex color with alpha sets the opacity
- A drag with the Text tool makes a box of that size
- A copy by dragging with Alt is one undo step, and a click with Alt makes none
- Undo shows the page and the selection of the change. The name of the design can be undone too
- A design that is loaded again from disk is one undo step, and folded layers stay as they were
- The recovery window keeps the other designs on offer and asks before it deletes one. "Recover unsaved work" opens it again
- The status says when no copies of unsaved work can be written
- Styles can be renamed
- Guides and comments scale with their frame
- Faster with thousands of layers, wide shadows and long texts
- SVG files that multiply without end are refused, and numbers that can not be drawn are put into range when a file opens
- The window buttons stay in reach while a dialog is open
- Fixed: keys changed the layer behind an open list when a field had the keyboard
- Fixed: rows of the app menu and the canvas menu that did nothing when clicked
- Fixed: a frame stayed marked after a component was dropped, and dropped components stood between pixels
- Small grey text and the names of components have more contrast
- Fixed: a switch showed off for instances that differ
- Fixed: Escape in an open menu also dropped the selection
- Fixed: gradients in code had another angle than on the canvas when their handles were not square to each other
- Fixed: code for a vector shape put its fill as a box behind the picture
- Fixed: React code placed layers in the wrong spot when they sat in a layer without a position
- Fixed: a harmless edit of a main component could change its instances or undo changes made to them
- Linux packages: a single file installer (.run) and an rpm, next to the deb, AppImage and tar.gz, which now has its own install script
- A window without a system title bar can be moved while a dialog is open
- Without a desktop, with one that does not answer, or without a usable graphics driver the app says so and ends
- The build warns when the program will need a new glibc, and removing the app on Linux takes the note for vo.uy with it
- Tools name files on Windows without `\\?\` in front
- Windows: saving tries again for up to a second when another program reads the file
- A layer draws at most 32 effects, so a file with thousands of wide shadows cannot stop the window
- Lists open directly under their field, and above it when there is no room below
- In Website mode, Export and the play button in the header work on the site
- The app menu is shorter, with the rarer exports under Other exports
- Exported pages keep layers and animations where they were drawn, keep the menu button on the screen on phones, and follow dark mode while they move
- Saving an animation as a GIF needs much less memory
- A key of the data fills only the layer with its name, and large grids fill faster
- Blocks choose readable colors for the accent of a file, and use its light and dark
- The review finds text that leaves its card or button
- Fixed: edits at a moment of an animation could move the design itself, and copies made there could stay invisible
- Fixed: arrows and animations inside a component were missing in its instances
- Fixed: a file was marked as saved after going back to an earlier version
- Fixed: the file name could be drawn over the mode switch in a narrow window

## 0.1.0

First version.

- Canvas with pages, frames, groups, shapes, paths, text and images
- Layers, inspector, auto layout, components and styles
- Undo, atomic saves, recovery after a crash and a warning when a file changed on disk
- SVG and image import; SVG, PNG, JPEG and PDF export
- Figma files: `.fig` and REST `.json` open as new documents, with a list of what could not be kept
- Prototype links, flows and a player in the core, and `vouy-design prototype` to write one as a web page
- MCP server with tools for agents
- Opens from vo.uy and returns exports to the project
