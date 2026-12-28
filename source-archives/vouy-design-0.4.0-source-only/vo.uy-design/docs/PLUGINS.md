# Plugins

A plugin is one text file that ends in `.vouyplugin`. Add it under File, Plugins. It is a script in a
small language of its own, not JavaScript.

```
// name: Round positions
// about: Rounds the place of the selected layers to whole numbers.
for id in selection() {
  let l = layer(id);
  update({ids: [id], x: round(l.x), y: round(l.y)});
}
```

## What a plugin can reach

It can read and change the open design. It cannot use the network or start programs, and there is no
function for either. It reaches files only when the first lines ask for it and you allow one folder:

```
// wants: read files
// wants: change files
```

A script that is changed or added again has to be allowed again.

One run is one undo step. When it fails, nothing changes. A run stops after 5 seconds, after 5 million
steps, or when it holds too much memory, and can make at most 2000 changes and add 20,000 layers. The
window waits while a plugin runs.

## The language

`let`, `if`, `else`, `for x in list`, `while`, `break`, `continue`, lists `[1, 2]`, maps `{a: 1}`,
`+ - * / %`, comparisons, `&& || !` and `//` comments. There are no functions of your own.

Built in: `print`, `len`, `push(list, value)`, `range`, `round`, `floor`, `ceil`, `abs`, `min`, `max`,
`str`, `num`, `contains`, `split`, `join`, `upper`, `lower`, `trim`.

For the design: `selection()`, `page()`, `pages_list()`, `layers()`, `layers(id)`, `layer(id)`.

Changes use the operations of the tools in [TOOLS.md](TOOLS.md), each with one map of the same fields,
and return the ids of the layers: `add`, `update`, `arrange`, `style`, `component`, `pages`,
`variables`, `prototype`, `motion`, `find`, `guides`, `export_settings`, `site`, `repeat`, `colors`,
`arrows`. A plugin cannot set where a website form sends its answers.

With a folder allowed: `read_file(name)` (txt, csv, json, md, svg) and, to change files,
`write_file(name, text)` (txt, csv, json, md). Files are at most 1 MB.
