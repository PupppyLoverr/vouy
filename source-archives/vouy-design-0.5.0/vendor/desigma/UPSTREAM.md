# Where this code comes from

These seven crates are copies of crates from [desigma](https://github.com/deepfounder-ai/desigma), commit `f79d7cfb8559869a96b637f69c62e67b3086848e`, licensed MIT OR Apache-2.0.

| Here | Upstream |
| --- | --- |
| `doc` (`vds-doc`) | `crates/desigma-doc` |
| `engine` (`vds-engine`) | `crates/desigma-engine` |
| `render` (`vds-render`) | `crates/desigma-render` |
| `fonts` (`vds-fonts`) | `crates/desigma-fonts` |
| `svg` (`vds-svg`) | `crates/desigma-svg` |
| `export` (`vds-export`) | `crates/desigma-export` |
| `fig` (`vds-fig`) | `crates/desigma-fig` |

The crates were renamed because the desigma trademark policy asks forks to use another name.

## Changes

All crates
- New crate names, `publish = false`, and the variable `VDS_TILE_THREADS` in place of the desigma name.
- Clippy is off for them, so that the copies stay close to upstream.

`doc`
- Layers are kept in `Nodes`, a map with the interface of a `BTreeMap` that shares them between copies. `component`, `prototype`, `variables`, `dev` and `motion` of a layer are `Rare`, and its style links, bindings and modes are `Few`. The JSON is the same.
- `bound_values` gives a number for the values of the variables a layer is bound to.
- Image bytes are shared (`ImageBytes = Arc<Vec<u8>>`), so a copy of a document does not copy its pictures.
- Updating instances and tidying sets work on the layers themselves and take that back, in place of a copy of all layers.
- Undo keeps the last 500 steps, and at most about 96 MB of them, but never fewer than 20.
- `Command::property_targets`, `History::next_undo` and `History::next_redo` tell which layers a step changes.
- The search for the way of an elbow connector uses a heap. The routes are the same.
- A library that is disconnected leaves its name in `LibraryState::names`.
- `History` can join its last two steps into one, and take a step back for good, with or without what was undone before.
- A batch command that fails halfway puts back what it had changed.
- An instance update copies style links field by field, so the links of overridden fields stay.
- A nested instance that shows another component keeps its place, constraints and visibility.
- A nested instance that was detached in the copy is left alone. One that was detached in the main component becomes a frame in the copies too.
- Detaching keeps what the instance changed in its nested instances. An instance whose main component around it is gone keeps its size.
- `sync_instance` updates a single instance.
- New pages have the background E8E8E8.
- `Document::paint_order` gives the layers of a frame in the order they are drawn in, with `reverse_z` of its auto layout. The renderer and the SVG export use it.
- An instance update copies variable bindings property by property, so the bindings of overridden properties stay. An instance without a mode of its own uses that of its main component. When a variable is deleted, an instance in another mode keeps the value it shows.
- `binding_field`, `has_property`, `stored_property` and `stored_value` say how a bound property is kept in a layer, and `find::expand` is public. Binding the text of a layer only clears its runs when the text changes.
- Copies in instances do not take the export presets of the main component.
- A frame can have sticky children. The layers of an instance start without interactions of their own, so that they follow the main component.
- Picture paints have a crop, a tile size, quarter turns and colour changes (`ImageProps`, `ImageAdjust` in `picture.rs`), strokes have marks at their ends (`StrokeEnd`). Both have defaults, so older files load.
- The curve helpers of `vector` are public.
- Components have a description and a link. Instances of a variant go by the name of the set.
- Text and visibility bound to a property, in the main component or an instance, keep one source of truth: choices become changes when a property is deleted or unbound, and the other way round when it is bound. Properties move to the set when components are combined.
- Picking a variant by property swaps the component of the instance and falls back to the nearest variant.
- An instance that was swapped for a component which is gone keeps what it shows. Detaching keeps the property values of nested instances.
- Renaming, deleting and combining touch the bindings of a component's own layers, not those of nested instances.
- Library copies carry a fingerprint of their content, know the properties and nested components they need, and bring back the hidden page on undo.
- `Command::SetName` and `Command::SetDocument` make the name of the document, and a whole document from disk, one undo step. Hex colours may have four digits, the last one for the opacity.
- Documents and layers have settings for a website (`site.rs`, `SiteSettings`, `SiteProps`), left out of the file when they are empty, and `Command::SetSite`. They hold collections of entries, lists, bindings, forms and fields too. Copies in instances have none of their own, and a new instance is not a page.
- Connectors in an instance and in a copy of a layer join the copies, not the originals, also after an update of the instance and in components from a library.
- An instance update copies the animation of the layers. The instance itself keeps its own, and its path starts where it is placed. `NodeMotion::move_path` moves the places that keys hold.
- `Style` can be compared.

`engine`
- A commit works on the document itself and takes everything back when it fails, in place of a copy of the document.
- `Tx::property_targets` names the layers a transaction changed.
- Connectors also follow their layers in design files, once for each preview and commit. A commit also moves those that join what an instance update or a variable changed.
- `follow` moves the keyframes of a layer along with it, also in an instance update. It came from the app.
- `layout::relayout_inside` lays out one layer and what is in it, for changes to many layers at once.
- `util` is public.
- Auto layout respects the minimum and maximum sizes of layers and frames, aligns rows by baseline, and gives rotated layers the space they cover. Text whose width comes from the layout wraps. Boolean groups fit and scale like groups.
- A layer that is edited and then removed in one transaction comes back as it was before.
- Editing more than 16 components at once updates all their instances.
- Instances are laid out right after they are updated, in the same undo step, starting from the geometry of the main component. Sizes and places that a layout gave are not overrides. A size or turn set by hand is one, also inside auto layout.
- Auto layout solves again when a nested frame changed its height, and layers that fill take their contents along. The space is shared out in f64 and always comes to an end.
- Constraints respect turned, mirrored and very thin layers, scale vectors with their box, and switch a text to a fixed width when they stretch it.
- The values of bound properties are written to the layers, and what they move is laid out again, in the same undo step as the change of a variable, a mode or a parent. A bound property that is edited by hand loses its binding.
- `Edit::originals` is public.
- `Edit` also records variables, guides, comments and the screen of the prototype, so a live edit can change them.
- Relinking after a removal, the tidy up of sets and the update of instances run once for a whole transaction. Text, visibility and swaps of a bound layer set the property. The instance is laid out again after it is resized.
- A layer keeps the size it had when it gets an auto layout around it, is turned, or stops hugging, in an instance.
- A transaction keeps apart what a command did and what was edited, so an edit back to the old value is not lost.
- Instance updates and commits were adapted to the shared image bytes and to edits inside instances.
- What a change of a shared property alters in other variants is laid out again too.

`render`
- The snapshot that finds changed layers shares them with the document.
- `rest` frees all that drawing keeps.
- tiny-skia 0.12 in place of 0.11.
- A line height of zero no longer panics.
- The board gallery test and the examples were left out.
- Glass is new (`lens.rs`): a bevel from the distance field of the outline, refraction, dispersion and light, computed by `vouy-design-kernel`. It has a `splay` value. When the lens reads further than the picture being drawn, the layers below are drawn again at a smaller scale.
- Layer blur and background blur can grow from one point to another (`ProgressiveBlur`).
- Tiles know which part of each glass and blur is looked at, also through stacked ones, and a change behind them redraws the parts that show it.
- `render_backdrop` gives the glass or background blur of one layer as a picture.
- Picture paints follow `ImageProps`. Decoded pictures, also those with colour changes, are kept once for all threads, up to 128 MB (`cache.rs`). `trim_pictures` frees them, and the size of a picture is read without decoding it.
- End marks of lines and open vectors are drawn, count for the margin of a layer, and become part of an outlined stroke.
- `vectorops` gives the outline of end marks (`marked_lines`, `marked_outline`) and of smoothed or rounded shapes (`rounded_outline`).
- With `TileCache::hand_over` the caller gets the only copy of the pixels of a tile. `follow_view` bounds the tiles by the view, and `trim` drops those that are not shown.
- `TileCache::hint` names the layers that changed, so that only these are compared and only their part of the index is made again. Debug builds check it against a full comparison.
- With `TileCache::drafts`, tiles that cannot keep up with a change are drawn with fewer pixels until it stops.
- Shadows with a wide blur are drawn on a coarse grid, so their time does not grow with the blur. No blur is wider than `MAX_BLUR`, and a layer draws its first 32 visible effects.
- The time budget of tiles includes finding out what changed. A tile that cannot be drawn stays empty.
- A weight that a family does not have is drawn with its nearest one, not with another family.
- Text without a space that is longer than 1,000 bytes and not plain ASCII is shaped in pieces. They end after a space, or else between two whole letters or emoji. This needs `unicode-segmentation`.

`fonts`
- The cache folder is named `vouy-design`. The app builds this crate without its `net` feature, so it never downloads fonts.

- `parts.rs` draws single effects and paints, and `text/placed.rs` gives the glyphs of a text with their fonts and places. The PDF export uses both.

`svg`
- usvg and resvg 0.49 in place of 0.45. The blend mode `plus-lighter`, new in 0.49, becomes linear dodge.
- The text fixture of the fidelity test turns `font-optical-sizing` off, because resvg 0.49 applies it and this renderer does not.
- An SVG that stands for more than 200,000 elements when all copies are written out is refused. Names for shapes are added in one pass.
- Parts of a text that `dx` or `dy` moves become texts of their own. Pattern fills are noted.
- A test compares exported end marks, side widths, smoothed corners and placed pictures with resvg.

`export`
- `kit.rs` is new: React, Tailwind and SwiftUI code with one definition for each component.
- `pdf.rs` and the folder `pdf` are new. They write vectors, text with embedded fonts, links and bookmarks in place of one picture for each page.
- `scratch_doc` is public.
- CSS of a linear gradient follows its third handle.
- Code for a vector asset keeps only its place, because the picture has the look. The CSS of a vector shape names `fill` and `stroke` in place of `background` and `border`.
- `html_for` writes plain HTML with inline styles.
- Inline React styles make a layer `relative` when others are placed in it. Code for a layer that is hidden is not empty.
- Space between paragraphs becomes a block of that height in HTML, React and Tailwind code.
- A layer in a frame that draws its first layer on top gets a `z-index`.
- Animation, SwiftUI, Compose, Flutter and Vue output were left out, with the libraries and helper functions they needed.
- Names of fonts, pictures and layers are escaped in CSS, Tailwind and React code.
- SVG embeds glass, background blur and progressive blurs as pictures. CSS and Tailwind get a backdrop blur and inset shadows for glass.
- Turned layers are placed by their unturned box. Flips and skews are a `matrix`.
- Rings, arcs and lines with end marks are pictures in code. `Assets` gives each picture a name of its own, and fills with a picture name a file in `/assets/`.
- HTML and React share one list of declarations, with `box-sizing`, `margin` and `white-space` where they matter. React writes line heights with `px`.
- An instance that is asked for by itself is written out, and no component has the name of one inside it. Properties that React keeps for itself get another name.
- The bounds of a stroked shape include its sharp points. Lines and wrapped rows keep their place in code.
- Tailwind as plain HTML writes instances out. In React it still names the component.
- Tailwind keeps gradient texts, strokes outside, ovals, both gaps, all fills and the automatic line height.
- Diamond and angular gradients in SVG cover the whole shape.
- SVG has end marks, caps of single points, crops, turns, tile sizes and colour changes of pictures, smoothed corners, and rounded polygons and stars. Side widths follow the alignment of the stroke.

`fig`
- The REST client and its `net` feature were left out. This crate reads bytes and never opens a connection.
- Adapted to the shared image bytes.
- Limits for unpacked sizes, zip entries, schema fields, decoded values, layers, copied content and work, so that a small hostile file cannot use up memory or time. What is over a limit is left out.
- `import_fig_report` and `import_rest_json_report` also return what was left out.
- Glass, noise and texture effects are read under more field names. `FIELDS.md` says which names are not confirmed.
- Progressive blurs, the splay of glass, marks at the ends of lines, sticky layers, and the crop, turns, tile size and colour changes of pictures are read and written.
- Slides become frames, and slide rows, slide grids and transform groups become groups.
- Geist and Geist Mono are embedded beside Inter. The app draws its interface with the same files.
- SVG masks that draw black over white become the shape that is left. Other dark parts over light ones are noted in `SvgNodes::notes`.
- `doc` prototype: more triggers (in view, scrolled, pointer position, value change, long press, swipe, pinch, focus), drag rules, form fields with a check action, and timelines that follow scrolling. `fig` export leaves out what Figma has no word for.

To see every change, compare a folder with the upstream folder at that commit.
