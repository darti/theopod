"""Full-int8 TFLite export with a JSON sidecar of classes and probes."""

import argparse
import json
from pathlib import Path

import numpy as np
import tensorflow as tf
import keras

from ink_train import classes
from ink_train.model import INPUT, build_model

MARGIN_LSB = 3
"""Minimum gap between consecutive top-four probe scores, in output steps."""


def export_tflite(model, representative, path, sidecar_path, probes, commit,
                  datasets=None, metrics=None, probe_groups=None):
    """Quantise `model` to int8, write it and its sidecar.

    `representative` and `probes` are uint8 arrays of shape (n, 28, 28).
    Probes whose top four scores are not `MARGIN_LSB` steps apart are
    dropped: their top three could change between TFLite and MicroFlow.
    With `probe_groups` (one key per probe), only the first surviving
    probe of each group is kept. Returns the number of probes kept.
    """

    def rep():
        for r in representative:
            yield [r.reshape(1, INPUT, INPUT, 1).astype(np.float32) / 255.0]

    # A fixed batch of one keeps Reshape static (no SHAPE op, which
    # MicroFlow lacks).
    # The board only ranks scores, so the trailing softmax is dropped: int8
    # logits keep the low candidates apart where an int8 softmax rounds
    # every probability under 1/256 to the same zero.
    if isinstance(model.layers[-1], keras.layers.Softmax):
        model = keras.Model(model.input, model.layers[-2].output)
    fixed_in = keras.Input((INPUT, INPUT, 1), batch_size=1)
    fixed = keras.Model(fixed_in, model(fixed_in))
    conv = tf.lite.TFLiteConverter.from_keras_model(fixed)
    conv.optimizations = [tf.lite.Optimize.DEFAULT]
    conv.representative_dataset = rep
    conv.target_spec.supported_ops = [tf.lite.OpsSet.TFLITE_BUILTINS_INT8]
    conv.inference_input_type = tf.int8
    conv.inference_output_type = tf.int8
    conv._experimental_disable_per_channel_quantization_for_dense_layers = True
    blob = conv.convert()
    Path(path).write_bytes(blob)

    kept = []
    groups = set()
    for i, p in enumerate(probes):
        group = probe_groups[i] if probe_groups is not None else i
        if group in groups:
            continue
        scores = run_tflite(blob, p)
        top = np.sort(scores)[::-1][:4]
        step = _output_scale(blob)
        if np.all(top[:-1] - top[1:] >= MARGIN_LSB * step):
            groups.add(group)
            kept.append({"input": [int(v) for v in p.reshape(-1)],
                         "scores": [float(s) for s in scores]})
    sidecar = {
        "classes": classes.CLASSES,
        "modes": classes.MODES,
        "commit": commit,
        "datasets": datasets or {},
        "metrics": metrics or {},
        "output_scale": float(_output_scale(blob)),
        "probes": kept,
    }
    Path(sidecar_path).write_text(json.dumps(sidecar, indent=1) + "\n")
    # The board bench has no JSON parser: per probe, 784 raster bytes then
    # the expected argmax.
    Path(sidecar_path).with_name("probes.bin").write_bytes(b"".join(
        bytes(p["input"]) + bytes([int(np.argmax(p["scores"]))]) for p in kept))
    return len(kept)


def _interpreter(blob):
    it = tf.lite.Interpreter(model_content=blob)
    it.allocate_tensors()
    return it


def _output_scale(blob):
    it = _interpreter(blob)
    return it.get_output_details()[0]["quantization"][0]


def run_tflite(blob, raster):
    """Run the int8 model on a uint8 raster; return dequantised scores."""
    it = _interpreter(blob)
    i = it.get_input_details()[0]
    o = it.get_output_details()[0]
    scale, zero = i["quantization"]
    x = np.round(raster.astype(np.float32) / 255.0 / scale + zero)
    x = np.clip(x, -128, 127).astype(np.int8).reshape(i["shape"])
    it.set_tensor(i["index"], x)
    it.invoke()
    oscale, ozero = o["quantization"]
    return (it.get_tensor(o["index"]).astype(np.float32).reshape(-1) - ozero) * oscale


def quantised_tensors(path):
    """Return the constant tensors (weights, biases) of a TFLite file by name."""
    it = tf.lite.Interpreter(model_path=str(path))
    it.allocate_tensors()
    produced = {d["index"] for d in it.get_input_details()}
    for op in it._get_ops_details():
        produced.update(op["outputs"])
    out = {}
    for t in it.get_tensor_details():
        if t["index"] in produced:
            continue
        try:
            out[t["name"]] = np.array(it.get_tensor(t["index"]))
        except ValueError:
            continue
    return out


def probe_rasters():
    """Blank, vertical bar, horizontal bar and ring, as uint8 28x28."""
    blank = np.zeros((INPUT, INPUT), np.uint8)
    vbar = blank.copy()
    vbar[4:24, 13:15] = 255
    hbar = blank.copy()
    hbar[13:15, 4:24] = 255
    yy, xx = np.mgrid[0:INPUT, 0:INPUT]
    r = np.hypot(yy - 13.5, xx - 13.5)
    ring = np.where(np.abs(r - 8) < 1.2, 255, 0).astype(np.uint8)
    return np.stack([blank, vbar, hbar, ring])


# Each probe's top three classes in the dummy model, best first.
_DUMMY_TARGETS = [("a", "b", "c"), ("|", "/", "tick"), ("dash", "=", "~"), ("o", "0", "q")]
_DUMMY_LOGITS = (7.0, 5.0, 3.5)


def dummy_model():
    """Returns an untrained model whose probes have known, distinct argmaxes.

    Convolutions keep their seeded random weights; the dense layer is
    solved so each probe's features map to `_DUMMY_TARGETS`. Returns
    (model, representative rasters, probe rasters).
    """
    keras.utils.set_random_seed(0)
    tf.config.experimental.enable_op_determinism()
    model = build_model(len(classes.CLASSES))
    probes = probe_rasters()
    dense = next(l for l in model.layers if isinstance(l, keras.layers.Dense))
    features = keras.Model(model.input, dense.input)
    f = features.predict(probes.reshape(-1, INPUT, INPUT, 1).astype(np.float32) / 255.0,
                         verbose=0)
    target = np.zeros((len(probes), len(classes.CLASSES)), np.float32)
    for row, names in enumerate(_DUMMY_TARGETS):
        for logit, name in zip(_DUMMY_LOGITS, names):
            target[row, classes.CLASSES.index(name)] = logit
    # Blank features are all zero (no ink, zero biases): the bias carries it.
    bias = target[0].copy()
    w, *_ = np.linalg.lstsq(f[1:], target[1:] - bias, rcond=None)
    dense.set_weights([w.astype(np.float32), bias])
    rng = np.random.default_rng(0)
    noise = (rng.random((64, INPUT, INPUT)) < 0.15).astype(np.uint8) * 255
    return model, np.concatenate([noise, probes]), probes


def export_dummy(path, sidecar_path):
    """Exports `dummy_model` with its probes."""
    model, representative, probes = dummy_model()
    return export_tflite(model, representative, path, sidecar_path, probes, "dummy")


def main():
    ap = argparse.ArgumentParser(description=__doc__)
    ap.add_argument("--dummy", action="store_true", help="export the untrained dummy model")
    ap.add_argument("--out", type=Path, required=True, help="directory for ink.tflite and ink.json")
    args = ap.parse_args()
    if not args.dummy:
        ap.error("only --dummy is available; train with ink_train.train")
    kept = export_dummy(args.out / "ink.tflite", args.out / "ink.json")
    print(f"wrote {args.out / 'ink.tflite'} with {kept} probes")


if __name__ == "__main__":
    main()
