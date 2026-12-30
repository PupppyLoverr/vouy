# Tools for agents

`vouy-design mcp` serves these tools over MCP on standard input and output. They work on `.vouydesign` files directly. No window is needed, and nothing is kept between calls except the undo states.

## Setup

```sh
vouy mcp add --global vouy-design -- /full/path/to/vouy-design mcp --root /full/path/to/designs
```

Or add this to `~/.vouy/mcp.json`:

```json
{
  "mcpServers": {
    "vouy-design": {
      "command": "/full/path/to/vouy-design",
      "args": ["mcp", "--root", "/full/path/to/designs"],
      "env": {}
    }
  }
}
```

- `--root DIR` can be given several times. The folders must exist, and `~` is not expanded here.
- Without `--root` the tools use the current folder. If that is the home folder or a whole disk, they use `Documents/vo.uy Design`, which is made with the first file.
- Undo states are kept in the app's data folder. If you set `VOUY_DESIGN_HOME` for the app, set it under `env` too.

## Rules for all tools

- `file` is the path of the design, absolute or relative to the first root. Paths must stay inside the roots, also after links are followed, and must not contain `..`.
- Designs end in `.vouydesign`, exports in `.svg`, `.png`, `.jpg` or `.pdf`, pictures to import in `.svg`, `.png`, `.jpg`, `.webp` or `.gif`, Figma files in `.fig` or `.json`, web pages in `.html` or `.htm`, layers copied in Figma in `.html` or `.htm`.
- Every answer has a `revision`. Pass it as `expect_revision` to stop when the file is another one by now. A change that lands while a tool works is always noticed, and nothing is saved.
- `proposal` is the number of a proposal. With it a tool works on a copy, and the file stays as it is. See Proposals below.
- Unknown fields and values out of range are errors that name the field. A tool that fails changes nothing.
- Sizes are in page units. `x` and `y` are relative to the parent, and `y` grows downwards. In lists of layers the first one is at the back.
- Ids are numbers. They stay the same as long as the layer exists.

## Tools

| Tool | What it does | Own fields |
| --- | --- | --- |
| `design_guide` | The markup with an example, and which tool does what. The best thing to read first | |
| `design_write` | Makes or changes whole screens from markup | `markup`, `page`, `parent`, `index`, `replace`, `patch`, `preview` |
| `design_markup` | Shows a layer or a page as markup with ids | `id` or `page`, `depth`, `ids` |
| `design_blocks` | Ready parts and whole designs | `action`: `list`, or `place` with `block`, `page` or `parent`, `index`, `preview` |
| `design_review` | Finds problems and repairs them | `action`: `list`, `fix`. `page` or `id`, `kinds`, `numbers` |
| `design_compare` | Compares a frame with a picture of the original, and fits texts and layers to it | `action`, see below |
| `design_tokens` | Takes variables and styles out as design tokens, and brings them in | `action`: `export`, `compare`, `import`. `format`, `to`, `overwrite`, `source`, `text`, `collection`, `mode` |
| `design_create` | New file with one page. Never replaces a file. | `name`, `page`, `background` |
| `design_import` | New file from a web page, a Figma `.fig` file, or the JSON of Figma's REST API, or from layers copied in Figma. Never replaces a file. A web page is read as it looks in a window of `width` (1440), with the CSS and pictures in its folder. No script runs and nothing is loaded from the web. `notes` in the answer says what is missing or different. | `source`, `width` or `clipboard_html`, `page` |
| `design_read` | Pages, and an outline of the layers | `page` or `root`, `kind`, `name`, `text`, `depth`, `offset`, `limit` |
| `design_inspect` | All properties of up to 100 layers | `ids` |
| `design_add` | One new layer | `kind`, `parent`, `index`, and properties |
| `design_update` | Changes properties | `ids`, and properties |
| `design_arrange` | Place, order, groups and auto layout | `action`, `ids`, see below |
| `design_style` | Shared styles | `action`: `create` with a `property` (`fill`, `stroke`, `text`, `effect`), `apply`, `list` |
| `design_component` | Components, variants, properties and instances | `action`, see below |
| `design_variables` | Collections, modes and variables, and the layers that follow them | `action`, see below |
| `design_prototype` | Links between frames, scrolling, starting points and the device | `action`, see below |
| `design_motion` | Ready animations, keyframes, the timeline, and pictures of an animation | `action`, see below |
| `design_replicate` | Measures a screenshot or design picture and makes layers from it | `action`, see below |
| `design_system` | One design system from several screens, applying it, and variations of a frame | `action`: `extract`, `apply`, `variations`, `ids`, `kinds` |
| `design_find` | Finds and replaces words, renames layers | `action`: `find`, `replace`, `rename` |
| `design_site` | Makes a website out of frames | `action`, see below |
| `design_guides` | Guides and layout grids | `action`, see below |
| `design_pages` | Pages | `action`: `add`, `rename`, `remove`, `move`, `background`, `list` |
| `design_batch` | Up to 200 changes as one | `steps` |
| `design_undo` | Takes back the last change of a tool | |
| `design_propose` | Changes that a person accepts or rejects in the app | `action`: `begin` with a `title`, `finish`, `reopen` and `withdraw` with a `number`, `list`, `requests` |
| `design_export` | Pictures, PDF and code | `page` or `ids`, `format`, `to`, `scale`, `overwrite`, `preview` |
| `design_export_settings` | The files each layer is exported to | `action`: `add`, `set`, `remove`, `list` |
| `design_repeat` | Grids of copies, and rows of data that fill them | `action`, see below |
| `design_colors` | Tints and shades, contrast, the colors of a picture | `action`, see below |
| `design_arrows` | Arrows that join layers and follow them | `action`, see below |
| `design_shapes` | Offset paths, live corners, width profiles, image trace, text along a path | `action`, see below |
| `design_export_all` | Writes the files of all export settings into a folder | `to`, `page` or `ids`, `overwrite` |
| `design_diff` | What changed since an earlier version of the file, which is in another file | `before`, `page`, `offset`, `limit` |

`kind` in `design_read` is `frame`, `group`, `section`, `rectangle`, `ellipse`, `line`, `polygon`, `star`, `path`, `text`, `boolean`, `component`, `component_set`, `instance`, `arrow` or `other`.

`design_import` takes layers copied in Figma as `clipboard_html`. That is the `text/html` that Figma puts on the clipboard, with a `data-buffer` in it. `source` can also be an `.html` file with this text, which suits large copies better. With `page`, the id or name of a page, the layers are added to that page of a file that exists, as one change that `design_undo` takes back. Figma does not copy the bytes of pictures.

`design_read` returns 200 layers unless `limit` says otherwise. If there are more, `next_offset` is the `offset` for the next call.

### Kinds of layers

| `kind` | Needs | May have |
| --- | --- | --- |
| `frame`, `rectangle`, `ellipse`, `line` | | |
| `polygon` | | `points` |
| `star` | | `points`, `inner_ratio` |
| `text` | `text` | |
| `path` | `d`, SVG path data in the coordinates of the parent | |
| `image` | `source`, a PNG, JPEG, WebP or GIF file. The first frame of a WebP or GIF file is stored as PNG | |
| `svg` | `source`, an SVG file, or `svg`, its markup | |

### Properties

`name`, `x`, `y`, `w`, `h`, `rotation`, `opacity`, `fill`, `stroke`, `stroke_width`, `stroke_align`, `corner_radius` (one number or four), `shadow`, `glass`, `grain`, `blur`, `background_blur`, `visible`, `locked`, `clip`, `constraints`. For text also `text`, `font_family`, `font_size`, `font_weight`, `italic`, `line_height`, `letter_spacing`, `paragraph_spacing`, `text_align` and `text_direction` (`auto`, `ltr` or `rtl`).

`fill` and `stroke` also take the name of a ready gradient: `Sunset`, `Ocean`, `Mint`, `Peach`, `Orchid`, `Graphite`, `Frost`, `Mesh dawn`, `Mesh lagoon`, `Mesh night`, `Grain sunset` or `Grain haze`. `grain` is `Fine grain`, `Film grain`, `Speckle`, `Paper`, `Rough edge` or `none`.

The fonts Inter, Geist and Geist Mono come with the app. `notes` in an answer names fonts that are not there, and says when an added SVG looks different.

`stroke_align` is `inside`, `center` or `outside`. `constraints` has `horizontal` (`left`, `right`, `center`, `stretch`, `scale`) and `vertical` (`top`, `bottom`, `center`, `stretch`, `scale`). A shadow has `color`, `x`, `y`, `blur`, `spread` and `inner`.

Colors are `#RGB`, `#RRGGBB` or `#RRGGBBAA`. A fill or stroke is a color, `"none"`, a gradient, or a list of these from back to front:

```json
{"type": "linear", "angle": 90, "stops": [{"at": 0, "color": "#1E90FF"}, {"at": 1, "color": "#FFFFFF"}]}
```

The types are `linear`, `radial`, `angular` and `diamond`. In place of `angle`, `from` and `to` set two points, where `[0, 0]` is the top left of the layer and `[1, 1]` the bottom right.

`glass` bends and blurs what is behind the layer. It is a preset (`Clear`, `Frosted`, `Thick`, `Bubble`, `Prism`, `Subtle`, `Pill` or `Dark`), `"none"`, or an object. The fill is painted on top, so use one that is mostly transparent. Fields that are left out keep their value, and `preset` in the object sets the values to start from:

| Field | Range | |
| --- | --- | --- |
| `light_angle` | 0 to 360 | Where the light comes from: 0 is right, 90 below, 225 the upper left |
| `light` | 0 to 1 | Strength of the light on the rim |
| `refraction` | 0 to 1 | How strongly the rim bends |
| `depth` | 0 to 1000 | Width of the bent rim |
| `dispersion` | 0 to 1 | How far the colors come apart |
| `frost` | 0 to 1000 | Blur of what is behind |
| `splay` | 0 to 1 | How far the light spreads from the rim |
| `adapt` | 0 to 1 | Keeps what is behind light enough for dark text, or with a dark tint dark enough for light text |
| `tint` | color | Color of the glass like `#0A0A0F59`, the last two digits its strength |

`blur` blurs the layer and `background_blur` what is behind it. A number is the same blur everywhere, and 0 takes it away. An object makes a blur that grows: `{"radius": 20, "start_radius": 0, "from": [0.5, 0], "to": [0.5, 1]}`.

`design_inspect` also shows `variables`, `properties`, `interactions`, `overflow`, `scroll_position`, `grids` and `export_settings` where a layer has them.

### Markup

`design_write` takes tags like those of a web page. One call makes a whole screen with its variables, components and links:

```html
<vars collection="Theme"><var name="bg" light="#FFFFFF" dark="#0F0F10"/><var name="ink" light="#111113" dark="#F5F5F6"/></vars>
<col name="Home" w=390 h=844 p=24 gap=16 fill=$bg>
  <text size=28 weight=700 color=$ink>Today</text>
  <button w=fill to="Details">Start</button>
</col>
```

- Tags: `frame`, `row`, `col`, `grid`, `group`, `section`, `text`, `rect`, `ellipse`, `line`, `polygon`, `star`, `path`, `svg`, `boolean`, `image`, `icon`, `button`, `input`, `divider`, `spacer`, `component`, `instance`, `vars`. `design_guide` lists the attributes and the icons.
- Without other fields the layers are new, on the page or in `parent` at `index`.
- `replace` puts the markup in place of one layer. Layers that keep the id from `design_markup` stay the same layers, with everything that markup does not show. The others are made or go away. An attribute that is left out goes back to its default.
- `patch: true` changes only the attributes that are written, in layers with an id. `remove` deletes a layer, and a tag without an id goes into the layer around it.
- `id="card"` on a new layer returns its number in `named`.
- An unknown tag, attribute or value is an error with its line and the nearest name. Then nothing is changed.
- At most 512 KB, 4,000 layers and 60 levels in one call. `src` of an `image` or `svg` names a file inside the roots.
- What markup cannot show stays as it is when layers keep their ids: layers of other kinds appear as `<other>`, and several shadows or fills in short form.

### Review

`design_review` with `list` returns numbered findings with the `kind`, the `ids`, the `problem` in words and, if there is one, a `fix`. `fix` repairs everything with a fix, or only the given `kinds`, or the given `numbers` of the last list together with its `revision` as `expect_revision`. It is one step.

| Kind | What is found |
| --- | --- |
| `contrast` | Text with a contrast below 4.5, or 3 for large text (WCAG AA). Text on pictures and gradients is not judged |
| `cut_off` | Text that is higher than its box or runs past an edge, and screens with content below their edge that do not scroll |
| `touch_target` | Buttons and links below 44 x 44 on frames of the size of a phone |
| `small_text` | Text below 11 |
| `off_screen` | Layers outside of their screen, except those that a prototype uses |
| `alignment`, `spacing` | Layers that are a few units away from a line or a gap that others share |
| `color` | A color that is a variable or a style, or almost |
| `token` | A corner radius, gap, padding or text size that was typed although one variable for it has the same number |
| `text_sizes` | More text sizes on a screen than it needs |
| `copy` | A frame that looks like a component and does not follow it |
| `empty`, `hidden` | Layers that show nothing, and hidden layers that nothing uses |
| `name` | Screens with a default name |

### Blocks

`design_blocks` places ready parts with real layers, auto layout and variables for light and dark. In a `row` or `col` a block takes the width that is there. Without `parent` it goes beside what is on the page.

| Kind | Names |
| --- | --- |
| Parts of an app | `app-bar`, `tab-bar`, `list`, `card`, `form`, `sign-in`, `settings`, `chat`, `dialog`, `empty`, `search-bar`, `segments`, `profile`, `stat-tiles`, `progress`, `notifications`, `calendar`, `player`, `product-grid`, `cart`, `order-status`, `welcome-ideas`, `welcome-share`, `welcome-safe`, `permission`, `toast`, `sheet`, `files`, `contacts`, `inbox`, `weather`, `activity`, `habits`, `recipe`, `event`, `review-form`, `upload`, `reset-password`, `verify-code`, `error-screen`, `success`, `no-results`, `plans-mobile`, `wallet`, `transactions`, `board-column`, `todo`, `poll`, `comments`, `stories`, `feed-post`, `booking`, `map-card`, `account-menu` |
| Parts of a website | `nav`, `hero-center`, `hero-split`, `hero-screen`, `features`, `steps`, `pricing`, `quote`, `faq`, `cta`, `footer`, `nav-centered`, `nav-pill`, `banner`, `hero-email`, `hero-stats`, `hero-app`, `hero-search`, `logo-strip`, `features-cards`, `feature-left`, `feature-right`, `bento`, `stats-band`, `testimonials`, `quote-big`, `team`, `blog-grid`, `blog-list`, `article`, `pricing-two`, `compare-table`, `faq-columns`, `contact`, `newsletter`, `cta-split`, `footer-simple`, `gallery`, `shop-grid`, `product-detail`, `changelog`, `roadmap`, `jobs`, `schedule`, `integrations`, `code-sample`, `docs-layout`, `link-page`, `waitlist`, `not-found`, `steps-numbers` |
| Whole designs | `phone-app`, `landing`, `dashboard`, `portfolio`, `pitch`, `social`, `saas-site`, `product-site`, `agency-site`, `blog-home`, `article-page`, `store-front`, `product-page`, `pricing-page`, `about-page`, `contact-page`, `careers-page`, `event-page`, `release-page`, `developer-page`, `coming-soon`, `course-site`, `shop-app`, `money-app`, `health-app`, `social-app`, `work-app`, `food-app`, `booking-app`, `welcome-flow`, `account-flow` |

### Actions of `design_repeat`

| `action` | Needs | May have | |
| --- | --- | --- | --- |
| `make` | `ids` | `across`, `down`, `gap`, `row_gap` | Puts the layers into a grid of copies, 2 by 2 if left out. Several layers become one card first. A main component stays where it is, and the grid holds instances of it |
| `set` | `ids`, `count` | `across` | Adds or removes copies at the end |
| `fill` | `ids` | `rows`, `columns`, `samples`, `one_each` | Fills the texts of the copies, row by row. After the last row it starts again |
| `fields` | `ids` | | Lists the names of the texts and pictures that each copy has. Changes nothing |

A grid is a frame with auto layout that wraps, so `design_arrange` changes its gaps and padding. It holds up to 1000 copies. `fill` also takes a list made by hand, or several layers that are built alike.

`rows` has up to 10,000 objects, lists or words. A key goes into the text layer with the same name; `columns` says which key belongs to which layer when the names differ: `{"Title": "name"}`. `samples` puts in sample words: `{"Title": "names"}`, with `names`, `emails`, `companies`, `cities`, `dates`, `prices`, `numbers` or `sentences`. With `one_each` there is one copy for each row, and a single layer becomes a grid:

```json
{"action": "fill", "ids": [12], "one_each": true, "rows": [{"Name": "Tea", "Price": "$3"}, {"Name": "Rice", "Price": "$2"}]}
```

### Actions of `design_colors`

| `action` | Needs | May have | |
| --- | --- | --- | --- |
| `add_scale` | `name`, `color` | | Eleven tints and shades as variables, `Brand/50` to `Brand/950`. The color itself is one of them |
| `add` | `colors` | | Up to 100 colors as variables: `{"Ink": "#111111"}` |
| `fix_contrast` | `ids` | `least` | Changes the lightness of texts until they can be read |
| `scale` | `color` | | The same tints and shades as a list. Changes nothing |
| `contrast` | | `page`, `least` | The texts of a page that are too faint, with a color that would do. Changes nothing |
| `palette` | `ids` | | The main colors of the first picture. Changes nothing |

Variables go into the collection `Colors`. `least` is a contrast from 1 to 21; without it texts need 4.5, and 3 from 24 px, or from 18.66 px in bold.

### Actions of `design_arrows`

| `action` | Needs | May have | |
| --- | --- | --- | --- |
| `join` | `ids` | `line`, `start`, `end`, `label` | Draws an arrow from each layer to the next. It stays attached when a layer moves |
| `set` | `ids` | `line`, `start`, `end`, `label` | Changes arrows |
| `turn` | `ids` | | Makes arrows point the other way |
| `list` | | `page` | The arrows of a page, with the layers they join. Changes nothing |

`line` is `elbow`, `straight` or `curved`. `start` and `end` are `none`, `arrow`, `triangle`, `circle` or `diamond`. An empty `label` removes the words.

### Actions of `design_shapes`

| `action` | Needs | Also takes | What it does |
|---|---|---|---|
| `offset` | `ids`, `distance` | | Grows or shrinks shapes |
| `corners` | `ids`, `radius` | `points` | Rounds points, the radius stays editable |
| `width_profile` | `ids`, `profile` | | Turns a stroke into a shape of changing width |
| `trace_image` | `ids` | `level` | Draws a vector shape around the dark parts of a picture |
| `text_on_path` | `ids`, `path` | `start` | Bends a text along another layer. The letters become shapes |

### Actions of `design_arrange`

| `action` | Fields |
| --- | --- |
| `align` | `edge`: `left`, `center`, `right`, `top`, `middle`, `bottom`. One layer lines up with its frame, several with each other |
| `distribute` | `axis` |
| `group`, `frame`, `ungroup`, `delete` | |
| `section` | A named area of the page around frames. Only for layers that lie on the page or in a section |
| `order` | `to`: `front`, `back`, `forward`, `backward` |
| `move` | `parent`, `index` |
| `duplicate` | `dx`, `dy` |
| `auto_layout` | `direction` (`none` turns it off), `gap`, `row_gap`, `padding` (one number, or top, right, bottom, left), `align` (`start`, `center`, `end`, `baseline`), `justify` (`start`, `center`, `end`, `space_between`), `wrap`, `first_on_top` (the first layer covers the next ones where they overlap), `width`, `height` |
| `sizing` | `width`, `height`: `fixed`, `hug`, `fill` |

### Actions of `design_component`

| `action` | Fields |
| --- | --- |
| `list` | `id`. All components with their variants and properties, or one of them, or an instance with its values and changes |
| `create` | `id`, `name` |
| `instance` | `component`, `parent`, `x`, `y`, `name` |
| `detach` | `ids` |
| `swap` | `ids`, `component` |
| `combine` | `ids`, `name`. Makes components the variants of one set |
| `add_variant`, `remove_variant` | `id` |
| `set_variant`, `add_variant_property` | `id`, `property`, `value` |
| `add_property` | `id` of a layer in the component, `field` (`visible`, `text`, `component`), `property` for its name |
| `bind_property` | `id`, `field`, `property`. Ties one more layer to a property |
| `rename_property`, `delete_property` | `id`, `property`, and `name` to rename |
| `set_property` | `ids`, `property`, `value`. The value of instances, or the default of components |
| `reset` | `ids`, and `property` for only that one |
| `push` | `id` of an instance. Writes its changes to the main component |
| `describe` | `id`, `description`, `link` |

### Actions of `design_variables`

Collections, modes and variables are named by id or by name. A name that several have is an error.

| `action` | Fields |
| --- | --- |
| `list` | `collection` |
| `add_collection` | `name`, `modes` (names, the first is the default) |
| `add_mode`, `default_mode` | `collection`, and `name` or `mode` |
| `add` | `collection`, `name`, `type` (`color`, `number`, `text`, `boolean`), `value`, `values`, `scopes` |
| `set` | `variable`, and `value` with `mode`, `values` or `scopes` |
| `rename` | `name`, and `variable`, or `collection` with or without `mode` |
| `delete` | `variable`, or `collection` with or without `mode`. Layers keep what they show |
| `bind` | `ids`, `property`, `variable` |
| `unbind` | `ids`, `property` |
| `use_mode` | `collection`, `ids` or `page`, `mode`. Without `mode` the layers use the one around them |

`values` is a list like `[{"mode": "Dark", "value": "#101010"}]`. A value of `{"alias": "brand/ink"}` follows another variable. The properties are `w`, `h`, `opacity` (in percent), `visible`, `stroke_width`, `corner_radius`, `radius_top_left`, `radius_top_right`, `radius_bottom_right`, `radius_bottom_left`, `gap`, `row_gap`, `padding`, `padding_top`, `padding_right`, `padding_bottom`, `padding_left`, `text`, `font_size`, `font_weight`, `line_height`, `letter_spacing`, `fill`, `fill_2`, `fill_3`, `stroke` and `stroke_2`.

`scopes` says for which properties the app offers a variable: `frame_fill`, `shape_fill`, `text_fill` and `stroke` for a color, and `size`, `corner_radius`, `gap`, `opacity`, `stroke_width`, `font_size`, `font_weight`, `line_height` and `letter_spacing` for a number. An empty list offers it everywhere. `list` shows the scopes of a variable that has some. `bind` works for every property.

### Actions of `design_prototype`

| `action` | Fields |
| --- | --- |
| `list` | `page` |
| `add` | `id`, `do`, and the fields below. The answer has the `index` |
| `set` | `id`, `index`, `do`, and the fields below. Replaces the interaction |
| `remove` | `id`, `index` |
| `clear` | `ids` |
| `scroll` | `ids`, `overflow`: `none`, `horizontal`, `vertical`, `both` |
| `stay` | `ids`, `position`: `scrolls`, `fixed`, `sticky` |
| `add_flow`, `rename_flow`, `remove_flow` | `id` of the frame, `name` |
| `device` | `device`, `background` |
| `drag` | `ids`, `min`, `max`, `snaps`: offsets as `[x, y]`. Without `min` and `max` dragging ends |
| `field` | `id`, `field`: `text`, `email`, `number`, `password` or `none`, with `required`, `min_length`, `error` |
| `scroll_link` | `ids` of frames, `on`: the timeline follows the scroll position |
| `states` | `id` of a component: makes Default, Hover, Pressed, Focus and Disabled variants and wires them |

`do` is `go_to`, `back`, `open_overlay`, `swap_overlay`, `close_overlay`, `scroll_to`, `open_url`, `change_to` or `check_form`. `check_form` stops what follows unless every form field of the frame is accepted. The ones that lead somewhere need `to`, `open_url` needs `url` with http or https.

- `trigger`: `click`, `drag`, `hover`, `press`, `mouse_enter`, `mouse_leave`, `mouse_down`, `mouse_up`, `after_delay`, `key`, `in_view`, `scroll_past` (with `at` in pixels), `pointer_past` (with `x_percent`, `y_percent`), `value_change` (with `variable`), `long_press`, `swipe` (with `way`), `pinch` (with `apart`) or `focus`. `after_delay`, `long_press` and the mouse triggers take `delay` in milliseconds, `key` takes `key`
- `transition`: `instant`, `dissolve`, `smart_animate`, `move_in`, `move_out`, `push`, `slide_in` or `slide_out`, with `direction`, `easing` and `duration`
- `easing`: `linear`, `ease_in`, `ease_out`, `ease_in_and_out`, `ease_in_back`, `ease_out_back`, `ease_in_and_out_back`, or the springs `gentle`, `quick`, `bouncy` and `slow`
- `keep_scroll` for `go_to`, and `overlay_at` (`center`, `top_left`, `top`, `top_right`, `bottom_left`, `bottom`, `bottom_right`), `close_on_click_outside` and `background` for `open_overlay`

A field that has no meaning with the others is an error. Interactions that set variables, change a mode or have a condition are shown, but the tools do not write them.

### Actions of `design_motion`

| `action` | Fields |
| --- | --- |
| `list` | `page`. The timeline, and the keyframes and clips of each animated layer |
| `preset` | `ids`, `preset`, `at`, `duration`, `stagger`. Adds a ready animation. `stagger` is the time between one layer of `ids` and the next |
| `keyframes` | `ids`, `property`, `keys`, `replace`. A key is `{"at": 600, "value": 0.5, "easing": "ease_out"}`. Without `value` it holds what is shown at that moment |
| `stagger` | `ids`, `step`. Moves the animations of the layers so that they start one after the other |
| `timeline` | `page`, `length`, `fps`, `loop` |
| `clear` | `ids`, `property`. Without `property` every animation of the layers |
| `preview` | `id` or `page`, `count`. One picture with 2 to 24 moments, to look at |
| `css` | `id`, `class`. Keyframes for a web page, for the layer and what is in it |
| `export` | `id`, `to` (`.gif`, `.mp4`, `.webm`, or `.svg` that moves), `fps`, `scale`, `transparent`, `overwrite` |

`.mp4` and `.webm` are made with an ffmpeg that is installed on the computer. Without it, or without its H.264 or VP9 encoder, the answer says what to install. A video has even sides, at most 4096 pixels on a side and 3600 pictures. `transparent` leaves out the background and is only for `.webm`. The answer comes when the file is complete, so a long or large video takes a while.

Times are in milliseconds, up to 10 minutes. The presets are:

- Basic: `Position`, `Scale`, `Rotation`, `Size`, `Opacity`
- Enter: `Burst`, `Ignite`, `Sweep`, `Slam`, `Descend`, `Magnify`, `Glide`, `Drop`, `Reveal`, `Rise`, `Tip`, `Feather`
- Loop: `Crank`, `Press`, `Pop`, `Scoot`, `Spin`, `Flip`, `Tick`, `Creep`, `Float`, `Orbit`, `Breathe`, `Pulse`
- Exit: `Launch`, `Vanish`, `Flick`, `Swipe`, `Poof`, `Deflate`, `Fling`, `Splat`, `Evaporate`, `Recede`, `Sink`, `Tumble`

The properties are `position` and `scale` with `[x, y]`, `rotation` in degrees clockwise, `w`, `h`, `opacity` from 0 to 1, `corner_radius`, `fill`, `stroke`, `stroke_width`, `shadow_x`, `shadow_y`, `shadow_blur`, `shadow_color` and `blur`.

`easing` is how the change to the next key goes: a name, four numbers as in CSS `cubic-bezier`, or the bounce of a spring from -0.8 to 0.9. The names are `hold`, `linear`, `ease_in`, `ease_out`, `ease_in_and_out`, `ease_in_back`, `ease_out_back`, `ease_in_and_out_back`, `gentle`, `quick`, `bouncy`, `slow`.

`preset`, `keyframes`, `stagger`, `timeline` and `clear` also work in `design_batch`, as `"op": "motion"`.

### Actions of `design_find`

| `action` | Fields |
| --- | --- |
| `find` | `text`, `in` (`texts`, `names`, `both`), `page` or `ids`, `match_case`, `whole_word`, `regex`, `limit` |
| `replace` | The same without `limit`, and `with`. `$1` is the first group of a `regex` |
| `rename` | `ids`, `to`, `start`. With `text` only that part of the name. In `to`, `{name}` is the old name, `{n}` counts up, `{nn}` with two digits, `{N}` counts down |

### Actions of `design_site`

Every frame on the first page is a page of the site until pages are chosen with `page` or `remove_page`. The frame named "Home", or the first one, is the start page. A frame named "Home / Phone" is the phone version of "Home".

| `action` | Fields |
| --- | --- |
| `list` | The settings, the pages with their addresses, and the layers with settings of their own |
| `check` | What is missing: pictures without a description, buttons that lead nowhere, two pages with one address |
| `settings` | `name`, `address`, `language`, `stack_at` (the width at which rows stack, 320 to 1200), `tablet_at` (where the tablet style starts, 480 to 1600, 900 if never set), `icon` (a layer) |
| `page` | `id`, `slug`, `title`, `description`, `language`, `share` (the layer for links in other apps), `tablet` and `phone` (frames for these screens), `noindex`, `translation_of` (the frame of the original page) |
| `remove_page` | `id` |
| `new_page` | `name`, `mode` (`page`, `blog`, `docs`, `portfolio`, `store`, `links`). Draws a starting page of that kind, to be changed |
| `translate` | `id` of a page, `language`. Copies the page beside itself as its translation, at the address `language/...` |
| `report` | The bytes each page loads, what makes it slow and who could have trouble with it |
| `add_section` | `id` of the page, `section` (`header`, `hero`, `features`, `picture`, `quote`, `prices`, `questions`, `call`, `form`, `footer`), `index` |
| `link` | `ids`, and one of `to_page`, `to_layer`, `url`, `contact` (`mailto:` or `tel:`). Without one the link is removed |
| `layer` | `ids`, `tag`, `alt`, `reveal`, `hover`, `press`, `marquee`, `parallax`, `narrow`, `tags`, `search`, `filters`, `per_page`, `zoom` |
| `collection` | `collection`, a name, and `source`, a CSV file or a folder with Markdown files. `template` is the frame that every entry has a page from, `slug` the address above these pages |
| `read_again` | `collection`. Reads its source again. Lists, pages and fields stay |
| `remove_collection` | `collection` |
| `entries` | `ids` of a frame with auto layout, `collection`, `sort` (a field), `descending`, `limit`. The first card in the frame repeats for each entry. Without `collection` the frame is no list any more |
| `bind` | `ids`, `text_field`, `picture_field`, `link_field`. An empty name takes a field away |
| `form` | `id` of a frame in a page, `send_to` (`https://` or `mailto:`), `method` (`post`, `get`, or `none` for a plain frame) |
| `field` | `id` of a drawn box in a form, `kind`, `label`, `required`, `placeholder`, `options`. What is left out is guessed from the words in the box and the text in front of it |
| `add_field` | `id` of the form, `label`, `kind`, `required`, `placeholder`, `options`. Draws a label with its box above the button |
| `export` | `to`, a folder, and `overwrite` |

`tag` is `auto`, `header`, `nav`, `section`, `article`, `aside`, `footer`, `list`, `button`, `h1`, `h2`, `h3`, `p` or `div`. `reveal` is `none`, `fade`, `rise`, `scale`, `slide`, `blur`, `drop`, `slide_left`, `shrink`, `wipe` or `flip`. `hover` is `none`, `lift`, `grow`, `dim`, `shadow`, `brighten` or `tilt`. `marquee` is the seconds of one round of a row that keeps moving, and `parallax` goes from -1 to 1. `narrow` says what a row does on a narrow screen: `auto`, `stack`, `reverse`, `wrap`, `pairs`, `scroll`, `keep`, `menu` (behind a menu button) or `hide`.

`search`, `filters` and `per_page` work on the layers directly in a frame, in the browser of the visitor, without a network. `tags` of a card, or a field `tags` of an entry, are what filters show. `zoom` opens a picture larger. A line `[toc]` in a `body` becomes a list of its headings. The stores of the `store` mode link to the page of a payment provider; the site never takes card data. Publishing with Git is only in the app, after a question.

The entries of a collection are stored in the document with their pictures, at most 500 for each collection. In a CSV file the first line has the names of the fields. In a Markdown file they stand between two lines of `---` at the top, such as `title: Hello` and `date: 2026-12-25`, and the text below is the field `body`. Files with `draft: true` are left out. Pictures are PNG or JPEG files next to the entries. A field named `body` shows as headings, paragraphs, lists, quotes, links, bold, italic, code and pictures, and HTML in it stays text. `link_field` takes a field with an address, or `page` for the page of the entry. A text or picture without a value is not shown. When the site has an address, `export` writes `feed.xml`, an RSS feed, above the pages of the entries.

`kind` of a field is `text`, `email`, `long`, `choice` (with `options`), `checkbox` or `none` for a plain layer. The label is the text in front of the box, or behind it for a checkbox.

`export` writes one HTML file for each page, `site.css`, the pictures and the fonts. A small `site.js` is only there when a menu needs it. The files load nothing from other places, and moving parts stand still for people who ask for less motion. If one of the files is there already it writes none, unless `overwrite` is true. `vouy-design site FILE FOLDER` does the same in a terminal.

### Actions of `design_replicate`

| `action` | Fields |
| --- | --- |
| `measure` | `source` or `data`. Needs no file and changes nothing |
| `draft` | `source` or `data`, `file`, `texts`, `original`, `name`, `page`, `x`, `y`, `preview` |
| `crop` | `source` or `data`, `file`, `at`, `name`, `page` or `parent`, `x`, `y`, `preview` |

- `source` is the path of a `.png`, `.jpg` or `.webp` picture inside the roots. `data` is the picture as base64. A picture has at most 24 million pixels.
- `measure` lists areas from back to front, texts, photos and icons. `at` is `[x, y, width, height]` in whole pixels of the picture, and `in` is the number of the area around it. Areas have a `fill`, and where there is one a `radius`, a `border` and a `shadow`. `scale` is a guess: 2 means that the picture has two pixels for each point.
- It does not read words. Look at the picture, then give `draft` the words in `texts`: `at` and `text` for each line or paragraph. `font_family`, `font_size`, `font_weight`, `italic`, `color` and `align` (`left`, `center`, `right`) are for what you know better. A size that is left out is fitted to the width in the picture. Sizes and weights are estimates, colours and boxes are exact in PNG pictures. In JPEG pictures they are only close, and faint cards can be missing.
- `draft` makes a frame of the size of the picture. Photos and icons become parts of the picture. `texts_without_words` lists the lines that have no words yet. `original` adds the picture as a hidden, locked layer named "Original".
- `crop` adds one part of the picture, at the same place in `parent` or on the page unless `x` and `y` say otherwise.
- Round gradients and up to two shadows on one area are taken apart. Small marks of one color become vector layers when they look the same, and other icons stay pictures. Rows and columns that are even get an auto layout.
- Shadows with a spread and text over photos are not taken apart. Text over a photo stays in the photo.
- For several screenshots, `draft` each one and then give the frames to `design_system` with `extract`.

### Actions of `design_system`

| `action` | Fields |
| --- | --- |
| `extract` | `ids`. Makes color variables, text styles and corner variables from what is used at least twice, and links the layers. Colors that are nearly the same become one |
| `apply` | `ids`. Links layers to the nearest color variables, text styles and corner variables of the file. What is far from all of them stays |
| `variations` | `ids` with one frame, `kinds`: `dark`, `accent`, `soft`. All three if left out. The copies stand to the right of the frame |

Each action is one step for `design_undo`.

### Actions of `design_guides`

| `action` | Fields |
| --- | --- |
| `list` | `page` |
| `add_guide` | `axis`: `vertical` or `horizontal`, `at`, `page`, `frame` |
| `move_guide` | `index`, `at`, `page` |
| `remove_guides` | `page`, `indices`. All of the page without them |
| `add_grid`, `set_grid` | `ids`, `grid`: `columns` or `rows` with `count`, `gutter`, `margin`, or `squares` with `size`. `color`. `set_grid` needs `index` |
| `remove_grid` | `ids`, `index` |

### Actions of `design_compare`

An agent that rebuilds a screenshot calls this until the numbers stop getting better. All actions need the `frame` that stands for the whole original, and the original itself: a PNG, JPEG or WebP file as a path in `source`, or as base64 in `data`. The original may have 32 million pixels, and the file 32 MB in `source` or 12 MB in `data`. `region` with `x`, `y`, `w` and `h` looks at one part only, in units of the frame, measured from its top left.

| `action` | Fields |
| --- | --- |
| `compare` | `count` (how many places to list, 8 if left out), `picture` (`false` leaves the picture out) |
| `fit_text` | `words`, `families`, `id`, `apply`. `region` is the box around the words. With the `id` of a text layer, `words` and `region` can be left out |
| `nudge` | `id`, `apply` |

- `compare` draws the frame with the pixels of the original. `identical_percent` counts pixels that are equal, `near_percent` those with a difference of at most 8 of 255 in every channel, `mean_difference` goes from 0 to 255, and `structure_percent` compares light and dark in small blocks. The percentages are cut and not rounded. `exact` is true only when every pixel and the size are equal.
- `regions` are the places that differ most, with their box, the share of the whole difference, the `layers` there and a `hint`, such as "Layer 12 is shifted by 2 px right." or "The color is #1A1A1C, should be #18181B." A shifted layer also has a `move` with the `dx` and `dy` to add to its place. Hints are guesses from the pixels.
- The picture shows the original, the design and the difference next to each other. What differs is red.
- `fit_text` tries the fonts in `families`, or all that are installed for about 6 seconds. It returns the best three in `fits` with font, weight, size, spacing, place, color and `match_percent`, and the line height and line breaks for several lines. It works for words in one style on an even background. `apply` sets the first one on the text layer `id`, without its color.
- `nudge` looks for a better place, size and solid fill for the layer `id` nearby. `better` has what it found, `before` and `after` the numbers around the layer. `apply` sets it.
- Without `apply` nothing is changed. With it the change is one step for `design_undo`.
- Screenshots of other programs rarely get to 100 percent, because each program smooths letters in its own way.

### Design tokens

`design_tokens` with `export` returns the text, or writes it to `to`. The `format` comes from the name in `to` if it is left out.

| `format` | |
| --- | --- |
| `json` | The JSON of the W3C Design Tokens Community Group, with variables and styles. This is the one that brings everything back |
| `css` | Custom properties, with a selector such as `[data-theme="dark"]` for each mode |
| `tailwind` | The same names in a `@theme` block for Tailwind 4, sorted into `color`, `spacing`, `radius`, `text` and so on |
| `design_md` | A page in Markdown that describes colors, sizes, type, effects and components. It is for reading and cannot be brought in |

`compare` and `import` take `source`, a `.json` or `.css` file in the folder, or the tokens themselves as `text`. Tokens Studio files and the custom properties of a style sheet can be read too. The answer lists what is `added`, what `changes`, what the tokens lack (`missing`) and how many are the `same`. `compare` changes nothing. `import` is one step.

- Variables are found by collection and name, and styles by name. They keep their ids, and the layers that follow them change too. Nothing is removed.
- In the JSON a collection is a group. Its modes are in `$extensions.vouy.modes` of each token, and `$value` has the default mode. The types `string` and `boolean` are not part of the W3C format.
- In CSS, a mode that the file has and that leaves out a property gives it the value from `:root`, as a browser does.
- For one file for each mode, give the name of the `mode`, and the `collection` if there are several.
- A token that has another type than the variable with its name is left out, and the answer says so. Tokens that follow each other in a circle are refused.
- Left out of the JSON: styles with pictures or several fills, and effects other than shadows. CSS leaves out on and off too, and the styles in it are not read back.
- A file has at most 4 MB, 10,000 tokens and 32 levels.

### Batches

Each step has an `op` (`add`, `update`, `arrange`, `style`, `component`, `variables`, `prototype`, `find`, `guides`, `site`, `motion`, `repeat`, `colors`, `arrows`, `shapes`, `export_settings` or `pages`) and the fields of that tool. Later steps can use the result of an earlier one in place of an id: `"$1"` is the first step, `"$card"` the one with `"as": "card"`. That also works for the `collection`, `mode` and `variable` that a step made. Actions that only read, like `list` and `find`, are not for batches. The whole batch is one step for `design_undo`.

```json
{
  "file": "card.vouydesign",
  "steps": [
    {"op": "add", "kind": "frame", "as": "card", "w": 320, "h": 200, "corner_radius": 12},
    {"op": "add", "kind": "text", "parent": "$card", "text": "Hello", "font_size": 28},
    {"op": "arrange", "action": "auto_layout", "ids": ["$card"], "direction": "vertical", "padding": 24}
  ]
}
```

### Undo

The states before the last 20 changes of each file are kept, at most 512 MB for each. `design_undo` can be repeated. It refuses when something other than a tool changed the file since.

### Export

- `svg`, `png`, `jpg` and `pdf` are written to `to`. `css`, `html`, `tailwind` (HTML with Tailwind classes), `react`, `react_tailwind`, `react_components`, `tailwind_components`, `swiftui`, and `svg` without `to`, come back as text.
- `react_components` and `tailwind_components` give one module with a function for every component that the layers use, with a property for each text or layer that instances change. An instance with other changes is written out. The variables come as `tokens_css`, which the module imports as `tokens.css`.
- `swiftui` gives one file with the variables, a `View` for every component and one for each layer. Pictures and shapes that are files are named as `Image` and belong in the asset catalog. Colors have the value of the default mode.
- `variables_css` and `variables_json` return all variables of the file. Code names a variable where a layer follows one.
- In code, shapes with a path, rings, arrows and the pictures of fills are files at `/assets/`. `assets` names a folder that they are written to, as SVG, PNG or JPG. A file that is there with other content is replaced only with `overwrite`.
- `css`, `html` and `tailwind` write instances out with all their layers. React names instances inside a layer as `<Name />`, and an instance that was asked for by itself is written out.
- Not in code: crops, quarter turns and colour changes of pictures. A diamond gradient becomes a radial one.
- `scale` goes from 0.1 to 8. Pictures have at most 64 million pixels and 16384 on a side.
- Several `ids` make one picture. A PDF gets a page for each frame. Layers outside frames go on a sheet with the background of the page. For a whole page that is one sheet after the frames, and a board is one sheet.
- A PDF has vectors, and text that can be selected and searched, with the fonts in the file. JPEG pictures keep their bytes. Web, mail and phone links and links to other frames in the file can be clicked. `notes` in the answer names the layers of which a part is a picture: shadows, glass, blurs, noise, textures, and angular and diamond gradients.
- `preview: true` returns a PNG in the answer, scaled down to at most 2048 pixels on a side.
- An export setting has a `format` (`png`, `jpg`, `svg`, `pdf`), one of `scale` (0.01 to 32), `width` and `height` for PNG and JPG, and a `suffix` for the file name. `set` and `remove` take the `index` that `list` shows.
- `design_export_all` makes the folder `to` if it does not exist. If one of the files is there already it writes none, unless `overwrite` is true.

### Proposals

When somebody has the file open, propose a change in place of making it.

1. `design_propose` with `begin` and a `title` answers with a `number`.
2. Pass that number as `proposal` to the other tools. They read and change a copy, and `design_undo` works there too. The file does not change.
3. `finish` shows the proposal in the window that has the file open. The person looks at before and after, and accepts or rejects it. The answer lists the changes as `new`, `changed` or `removed`.

`list` tells the state of each proposal: `open`, `ready`, `accepted`, `rejected` or `withdrawn`. A finished proposal cannot be changed. `reopen` goes on with it, also after it was rejected, or after it was accepted and taken back. `withdraw` ends it.

Accepting puts the changes into the document as one step for undo. The person still has to save the file. If the person changed the same layer meanwhile, the app names it and keeps the version of the person unless they choose the other one. Several agents can have proposals for one file. New layers, styles and variables get ids that no other proposal uses, so these ids can be large numbers.

A proposal belongs to the path of the file and lies in the data folder of the app. A file has at most 20 that nobody decided about. Those that nobody touched for a month are removed. A proposal of an agent that stopped stays `open`, and another agent can go on with it.

`requests` lists open comments with `@agent` in one of their messages: the `comment`, the page, the layer, the place and the `messages`.

`design_read` has a `window` in its answer while the app has the file open: the `page` and `page_name` it shows, the ids in `selection` (at most 200, `selected` is the number of all), the visible part in `view` and whether there is `unsaved` work, which is not in the file yet. It can be some seconds old.
