#!/usr/bin/env python3
"""Makes the model in `language.onnx.tight`, which tells which language is spoken, from the published Whisper tiny files.

Usage: prepare_language.py <tiny-encoder.onnx> <tiny-decoder.onnx> <language.onnx>
The two files are the full precision ones of sherpa-onnx-whisper-tiny.tar.bz2. Needs `onnx` and `numpy`. The app never runs this.
The test `packs_a_file` in src/models/tight.rs then packs the result.

Whisper names the language with the first token after the start token. So only one step of the decoder is kept, with the 99 rows of
the word list that stand for languages. What depends on the start token alone is worked out here. Weights are stored as few steps of
8-bit integers, a scale for every column, so that they pack well. How many steps each kind of weight needs was found by comparing the
answers with those of the full model.
"""
import sys

import numpy as np
import onnx
from onnx import TensorProto, helper, numpy_helper

HEADS = 6
WIDTH = 384
STEPS = {"ear": 47, "attention": 63, "layers": 31, "words": 23, "languages": 47}


def weights(path):
    """Weights in the order the graph uses them, with the operator and node that take them."""
    m = onnx.load(path)
    data = {t.name: numpy_helper.to_array(t) for t in m.graph.initializer}
    used = [(n.op_type, n.name, data[i]) for n in m.graph.node for i in n.input if i in data and data[i].size > 1]
    return used, {p.key: p.value for p in m.metadata_props}, data


def linear(used, name):
    """Weight and bias of the layer whose node names hold `name`."""
    w = next(a for op, n, a in used if op == "MatMul" and n == f"{name}/MatMul")
    b = next((a for op, n, a in used if op == "Add" and n == f"{name}/Add"), None)
    return w, b


def norm(used, name):
    return next(a for op, n, a in used if n == f"{name}/Mul"), next(a for op, n, a in used if n == f"{name}/Add_1")


class Graph:
    def __init__(self):
        self.nodes, self.data, self.n = [], [], 0

    def name(self):
        self.n += 1
        return f"t{self.n}"

    def op(self, kind, *inputs, **attributes):
        out = self.name()
        self.nodes.append(helper.make_node(kind, list(inputs), [out], **attributes))
        return out

    def half(self, a):
        """A small weight, or a plain integer."""
        n = self.name()
        a = np.asarray(a)
        self.data.append(numpy_helper.from_array(a.astype(np.float16) if a.dtype.kind == "f" else a, n))
        return n

    def packed(self, w, axis, kind):
        """A large weight as a few steps to each side of zero. `axis` has a scale of its own for every place."""
        steps = STEPS[kind]
        other = tuple(i for i in range(w.ndim) if i != axis)
        # A little of the largest weights is cut off, which makes the steps finer for all others.
        best = None
        for cut in (1.0, 0.9, 0.8, 0.7, 0.6, 0.5):
            scale = np.maximum(np.abs(w).max(axis=other, keepdims=True), 1e-8) * cut / steps
            q = np.clip(np.round(w / scale), -steps, steps)
            error = ((q * scale - w) ** 2).sum(axis=other, keepdims=True)
            if best is None:
                best = [error, scale, q]
            else:
                better = error < best[0]
                best = [np.where(better, a, b) for a, b in zip((error, scale, q), best)]
        q, s, z = self.name(), self.name(), self.name()
        self.data.append(numpy_helper.from_array(best[2].astype(np.int8), q))
        self.data.append(numpy_helper.from_array(best[1].reshape(-1).astype(np.float32), s))
        self.data.append(numpy_helper.from_array(np.zeros(w.shape[axis], np.int8), z))
        return self.op("DequantizeLinear", q, s, z, axis=axis)

    def layer(self, x, w, b=None, kind="words"):
        x = self.op("MatMul", x, self.packed(w, 1, kind))
        return x if b is None else self.op("Add", x, self.half(b))

    def norm(self, x, weight, bias):
        return self.op("LayerNormalization", x, self.half(weight), self.half(bias), axis=-1, epsilon=1e-5)

    def split(self, x):
        return self.op("Transpose", self.op("Reshape", x, self.half(np.array([1, -1, HEADS, WIDTH // HEADS]))), perm=[0, 2, 1, 3])

    def attend(self, q, k, v):
        k = self.op("Transpose", k, perm=[0, 1, 3, 2])
        s = self.op("Mul", self.op("MatMul", q, k), self.half(np.array((WIDTH / HEADS) ** -0.5, np.float32)))
        x = self.op("Transpose", self.op("MatMul", self.op("Softmax", s, axis=-1), v), perm=[0, 2, 1, 3])
        return self.op("Reshape", x, self.half(np.array([1, -1, WIDTH])))


def main():
    enc, meta, data = weights(sys.argv[1])
    dec, _, words = weights(sys.argv[2])
    codes = meta["all_language_codes"].split(",")
    rows = [int(t) for t in meta["all_language_tokens"].split(",")]
    g = Graph()
    x = "mel"
    for i, stride in ((1, 1), (2, 2)):
        w, b = [a for op, n, a in enc if n == f"/audioEncoder/conv{i}/Conv"]
        x = g.op("Conv", x, g.packed(w, 0, "ear"), g.half(b), kernel_shape=[3], pads=[1, 1], strides=[stride])
        x = g.op("Gelu", x)
    x = g.op("Transpose", x, perm=[0, 2, 1])
    # The places follow a formula, so the app works them out.
    x = g.op("Add", x, "places")
    for i in range(4):
        at = f"/audioEncoder/blocks.{i}"
        y = g.norm(x, *norm(enc, f"{at}/attn_ln"))
        q, k, v = (g.split(g.layer(y, *linear(enc, f"{at}/attn/{n}"), "attention")) for n in ("query", "key", "value"))
        x = g.op("Add", x, g.layer(g.attend(q, k, v), *linear(enc, f"{at}/attn/out"), "attention"))
        y = g.norm(x, *norm(enc, f"{at}/mlp_ln"))
        x = g.op("Add", x, g.layer(g.op("Gelu", g.layer(y, *linear(enc, f"{at}/mlp/mlp.0"), "layers")), *linear(enc, f"{at}/mlp/mlp.2"), "layers"))
    sound = g.norm(x, *norm(enc, "/audioEncoder/ln_post"))

    # One token: attention to the text so far is a plain layer, and all of it is known before the first look at the sound.
    tail = lambda n: f"_{n}" if n else ""
    start = words["textDecoder.token_embedding.weight"][int(meta["sot"])] + words["textDecoder.positional_embedding"][0]
    known = True
    x = start[None, None]
    for i in range(4):
        def alone(x):
            m, a = norm(dec, f"/attn_ln{tail(i)}")
            y = (x - x.mean(-1, keepdims=True)) / np.sqrt(x.var(-1, keepdims=True) + 1e-5) * m + a
            w, b = linear(dec, f"/value{tail(i)}")
            o, c = linear(dec, f"/out{tail(2 * i)}")
            return (y @ w + b) @ o + c
        if known:
            x = x + alone(x)
            x = g.half(x)
            known = False
        else:
            w, b = linear(dec, f"/value{tail(i)}")
            o, c = linear(dec, f"/out{tail(2 * i)}")
            x = g.op("Add", x, g.layer(g.norm(x, *norm(dec, f"/attn_ln{tail(i)}")), w @ o, b @ o + c))
        y = g.norm(x, *norm(dec, f"/cross_attn_ln{tail(i)}"))
        q = g.split(g.layer(y, *linear(dec, f"/query_{2 * i + 1}")))
        k, v = (g.split(g.layer(sound, *linear(enc, f"/{n}{tail(i)}"))) for n in ("key", "value"))
        x = g.op("Add", x, g.layer(g.attend(q, k, v), *linear(dec, f"/out_{2 * i + 1}")))
        y = g.norm(x, *norm(dec, f"/mlp_ln{tail(i)}"))
        x = g.op("Add", x, g.layer(g.op("Gelu", g.layer(y, *linear(dec, f"/mlp/mlp.0{tail(i)}"))), *linear(dec, f"/mlp/mlp.2{tail(i)}")))
    x = g.norm(x, *norm(dec, "/ln"))
    x = g.op("MatMul", x, g.packed(words["textDecoder.token_embedding.weight"][rows].T, 1, "languages"))
    g.nodes.append(helper.make_node("Softmax", [x], ["chances"], axis=-1))
    f = lambda n, s: helper.make_tensor_value_info(n, TensorProto.FLOAT, s)
    used = {i for n in g.nodes for i in n.input}
    graph = helper.make_graph(g.nodes, "language", [f("mel", [1, 80, "frames"]), f("places", ["half", WIDTH])], [f("chances", [1, 1, len(rows)])], [t for t in g.data if t.name in used])
    model = helper.make_model(graph, opset_imports=[helper.make_opsetid("", 20)], ir_version=9)
    p = model.metadata_props.add()
    p.key, p.value = "languages", ",".join(codes)
    raw = model.SerializeToString()
    open(sys.argv[3], "wb").write(raw)
    print(f"{len(raw)} bytes, {len(codes)} languages")


if __name__ == "__main__":
    main()
