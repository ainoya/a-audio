#!/usr/bin/env python3
"""Produce a 16 kHz-only, control-flow-free Silero VAD ONNX for tract.

The stock model is essentially one `If` node keyed on `sr` (8k vs 16k); each branch is
the full conv/LSTM network as a subgraph. tract cannot analyse the `If`. We inline the
branch that executes at sr=16000 into the main graph, dropping the `If`/`Equal`/`sr`.

  .venv-onnx/bin/python native/fold_silero.py models/silero_vad.onnx models/silero_vad_16k.onnx
"""
import sys
from collections import Counter

import onnx
from onnx import helper, numpy_helper


def op_counts(model):
    return dict(Counter(n.op_type for n in model.graph.node))


def main():
    src, dst = sys.argv[1], sys.argv[2]
    model = onnx.load(src)
    g = model.graph
    print("before:", op_counts(model), "inputs:", [i.name for i in g.input], flush=True)

    if_node = next(n for n in g.node if n.op_type == "If")
    equal_node = next(n for n in g.node if n.op_type == "Equal")

    # Value that `sr` is compared against -> decides which branch runs at sr=16000.
    const_name = next(i for i in equal_node.input if i != "sr")
    const_val = int(numpy_helper.to_array(next(i for i in g.initializer if i.name == const_name)))
    take_then = (16000 == const_val)
    branch = next(a.g for a in if_node.attribute if a.name == ("then_branch" if take_then else "else_branch"))
    print(f"sr compared to {const_val}; inlining {'then' if take_then else 'else'} branch", flush=True)

    # Map branch outputs -> the If node's outputs (kept downstream via existing Identity).
    bridges = [
        helper.make_node("Identity", [b_out.name], [if_out])
        for b_out, if_out in zip(branch.output, if_node.output)
    ]

    # Rebuild the node list: branch body + bridges replace Equal + If (kept before the
    # trailing Identity nodes that map to the graph outputs).
    remaining = [n for n in g.node if n not in (if_node, equal_node)]
    insert_at = min(i for i, n in enumerate(remaining) if n.op_type == "Identity")
    new_nodes = remaining[:insert_at] + list(branch.node) + bridges + remaining[insert_at:]
    del g.node[:]
    g.node.extend(new_nodes)

    g.initializer.extend(branch.initializer)

    # Drop the now-unused sr input and its comparison constant.
    keep_inputs = [i for i in g.input if i.name != "sr"]
    del g.input[:]
    g.input.extend(keep_inputs)
    keep_inits = [i for i in g.initializer if i.name != const_name]
    del g.initializer[:]
    g.initializer.extend(keep_inits)

    model = onnx.shape_inference.infer_shapes(model)
    onnx.checker.check_model(model)
    print("inlined:", op_counts(model), "inputs:", [i.name for i in model.graph.input], flush=True)

    # The 16k branch still has nested `If`s keyed on shape/size. With the input shapes
    # pinned they become constant, so onnxsim's constant folding eliminates them,
    # leaving a plain conv/LSTM graph that tract can analyse.
    from onnxsim import simplify
    simp, ok = simplify(model, overwrite_input_shapes={"input": [1, 512], "state": [2, 1, 128]})
    assert ok, "onnxsim failed"
    counts = op_counts(simp)
    print("folded: ", counts, flush=True)
    assert "If" not in counts and "Equal" not in counts, f"control flow still present: {counts}"

    onnx.save(simp, dst)
    print("saved", dst, flush=True)


if __name__ == "__main__":
    main()
