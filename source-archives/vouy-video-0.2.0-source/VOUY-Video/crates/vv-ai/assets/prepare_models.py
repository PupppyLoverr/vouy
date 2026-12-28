#!/usr/bin/env python3
"""Turns the published ONNX files into the small ones in this folder.

Usage: prepare_models.py <folder with the downloads> <this folder>
Needs the `onnx` package. The app never runs this.

Weights are stored as 16-bit floats without cast nodes. rten widens them when it loads a file. ONNX Runtime
will not open the results, so check changes with `cargo test -p vv-ai`.
"""
import sys
from pathlib import Path

import numpy as np
import onnx
from onnx import TensorProto, helper, numpy_helper

SMALL = 16


def half(t):
    if t.data_type != TensorProto.FLOAT:
        return
    a = numpy_helper.to_array(t)
    if a.size < SMALL:
        return
    h = a.astype(np.float16)
    if not np.isfinite(h).all():
        return
    t.CopyFrom(numpy_helper.from_array(h, t.name))


def shrink(graph):
    names = {t.name for t in graph.initializer}
    keep = [i for i in graph.input if i.name not in names]
    del graph.input[:]
    graph.input.extend(keep)
    del graph.value_info[:]
    graph.doc_string = ""
    for t in graph.initializer:
        half(t)
    for n in graph.node:
        n.doc_string = ""
        for a in n.attribute:
            if a.name == "value" and a.HasField("t"):
                half(a.t)


def dead(graph):
    """Removes nodes and weights that no output needs."""
    need = {o.name for o in graph.output}
    nodes = []
    for n in reversed(graph.node):
        if any(o in need for o in n.output):
            need.update(n.input)
            nodes.append(n)
    del graph.node[:]
    graph.node.extend(reversed(nodes))
    weights = [t for t in graph.initializer if t.name in need]
    del graph.initializer[:]
    graph.initializer.extend(weights)


def free_size(value, dims):
    for d, name in zip(value.type.tensor_type.shape.dim, dims):
        if name:
            d.dim_param = name


def convert(source, target, outputs=None, dims=None):
    m = onnx.load(source)
    g = m.graph
    if outputs:
        keep = [o for o in g.output if o.name in outputs]
        del g.output[:]
        g.output.extend(keep)
        dead(g)
    if dims:
        free_size(g.input[0], dims)
        for o in g.output:
            free_size(o, dims)
    shrink(g)
    m.doc_string = ""
    onnx.save(m, target)
    print(f"{Path(target).name}: {Path(source).stat().st_size} -> {Path(target).stat().st_size} bytes")


if __name__ == "__main__":
    src, out = Path(sys.argv[1]), Path(sys.argv[2])
    convert(src / "silero_vad_16k_op15.onnx", out / "silero-vad.onnx")
    convert(src / "yunet_2023mar.onnx", out / "yunet.onnx", dims=[None, None, "h", "w"])
    convert(src / "u2netp.onnx", out / "u2netp.onnx", outputs=["1959"], dims=[None, None, "h", "w"])
    convert(src / "gtcrn_simple.onnx", out / "gtcrn.onnx")
