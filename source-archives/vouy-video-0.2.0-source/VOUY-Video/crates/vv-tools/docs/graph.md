# Effect graphs

A clip normally runs its effects from top to bottom. A graph replaces that stack with nodes, for work such as a glow that only touches the bright parts, or a keyed layer over a blurred copy.

```json
{
  "nodes": [
    {"id": 1, "kind": "source", "position": [0, 0]},
    {"id": 2, "kind": {"effect": "gaussian_blur"}, "params": {"radius": 40}, "inputs": [1], "position": [200, 80]},
    {"id": 3, "kind": "matte", "params": {"channel": "luma"}, "inputs": [1], "position": [200, 160]},
    {"id": 4, "kind": "merge", "params": {"mode": "screen", "mix": 100}, "inputs": [1, 2, 3], "position": [400, 40]}
  ],
  "output": 4
}
```

| Kind | Inputs | What it does |
| --- | --- | --- |
| `source` | none | The picture of the clip |
| `backdrop` | none | Everything below the clip |
| `{"effect": kind}` | picture | Any kind from `catalog` effects |
| `{"generator": kind}` | none | Any kind from `catalog` generators |
| `merge` | base, layer, matte | Puts the layer over the base. `mode` is a blend mode, `mix` is 0 to 100. The matte is optional |
| `matte` | picture | Makes a matte from `channel`: alpha, luma, red, green or blue. `invert` turns it around |

Node ids only need to be different from each other. `position` is where the node sits in the graph view. A graph must not form a loop.
