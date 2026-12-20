"""Tests for the model definition and the TFLite export."""

import json

import numpy as np
import pytest

from ink_train import classes, export, model


def test_build_model_output_has_one_score_per_class():
    m = model.build_model(len(classes.CLASSES))
    assert m.output_shape == (None, 65)


def test_modes_cover_68_emitted_characters():
    assert len(classes.CLASSES) == 65
    emitted = [c for mode in classes.EMITTED.values() for c in mode]
    assert len(emitted) == 68
    assert len(set(emitted)) == 68
    indices = [i for mode in classes.MODES.values() for i in mode]
    assert sorted(indices) == list(range(65))


@pytest.fixture(scope="module")
def dummy(tmp_path_factory):
    out = tmp_path_factory.mktemp("dummy")
    export.export_dummy(out / "ink.tflite", out / "ink.json")
    return out


def test_export_dummy_is_under_60_kb(dummy):
    assert (dummy / "ink.tflite").stat().st_size <= 60 * 1024


def test_export_dummy_probes_have_distinct_argmax_and_margin(dummy):
    sidecar = json.loads((dummy / "ink.json").read_text())
    probes = sidecar["probes"]
    assert len(probes) == 4
    argmaxes = [int(np.argmax(p["scores"])) for p in probes]
    assert len(set(argmaxes)) == 4
    for p in probes:
        assert len(p["input"]) == 784
        top = sorted(p["scores"], reverse=True)[:4]
        assert top[0] >= 0.5
        for a, b in zip(top, top[1:]):
            assert a - b >= 3 / 256


def test_export_dummy_weights_are_deterministic(dummy, tmp_path):
    export.export_dummy(tmp_path / "ink.tflite", tmp_path / "ink.json")
    a = export.quantised_tensors(dummy / "ink.tflite")
    b = export.quantised_tensors(tmp_path / "ink.tflite")
    assert a.keys() == b.keys()
    for name in a:
        np.testing.assert_array_equal(a[name], b[name])


def test_export_dummy_uses_only_microflow_ops(dummy):
    import tensorflow as tf

    it = tf.lite.Interpreter(model_path=str(dummy / "ink.tflite"))
    ops = {op["op_name"] for op in it._get_ops_details()}
    assert ops <= {"CONV_2D", "DEPTHWISE_CONV_2D", "AVERAGE_POOL_2D", "FULLY_CONNECTED",
                   "RESHAPE", "SOFTMAX"}


def test_export_dummy_dense_is_per_tensor(dummy):
    """MicroFlow's fully_connected takes one weight scale, not one per output."""
    import tensorflow as tf

    it = tf.lite.Interpreter(model_path=str(dummy / "ink.tflite"))
    details = {t["index"]: t for t in it.get_tensor_details()}
    dense = [op for op in it._get_ops_details() if op["op_name"] == "FULLY_CONNECTED"]
    assert dense
    for op in dense:
        weights = details[op["inputs"][1]]
        assert len(weights["quantization_parameters"]["scales"]) == 1


def test_build_model_convolutions_have_stride_one():
    """MicroFlow pads 'same' top-left by (k-1)/2; TFLite pads strided convs
    bottom-right on even sizes, so only stride-1 'same' convolutions agree."""
    import keras

    m = model.build_model(len(classes.CLASSES))
    convs = [l for l in m.layers if isinstance(l, keras.layers.Conv2D)]
    assert convs
    assert all(c.strides == (1, 1) for c in convs)


def test_export_dummy_writes_probes_bin_matching_sidecar(dummy):
    """The board bench reads probes.bin: per probe 784 raster bytes, then the argmax."""
    sidecar = json.loads((dummy / "ink.json").read_text())
    blob = (dummy / "probes.bin").read_bytes()
    record = 28 * 28 + 1
    assert len(blob) == record * len(sidecar["probes"])
    for i, p in enumerate(sidecar["probes"]):
        chunk = blob[i * record:(i + 1) * record]
        assert list(chunk[:-1]) == p["input"]
        assert chunk[-1] == int(np.argmax(p["scores"]))


def test_export_keeps_first_surviving_probe_per_group(tmp_path):
    m, representative, probes = export.dummy_model()
    kept = export.export_tflite(
        m, representative, tmp_path / "ink.tflite", tmp_path / "ink.json",
        np.concatenate([probes, probes]), "t", probe_groups=[0, 1, 2, 3] * 2,
    )
    sidecar = json.loads((tmp_path / "ink.json").read_text())
    assert kept == 4
    assert [p["input"] for p in sidecar["probes"]] == [p.reshape(-1).tolist() for p in probes]


def test_export_outputs_logits_with_their_scale(dummy):
    # Regression (t-406): an int8 softmax rounds every score under 1/256 to
    # zero, so a confident model's 2nd and 3rd candidates tied by index.
    import tensorflow as tf

    it = tf.lite.Interpreter(model_path=str(dummy / "ink.tflite"))
    assert "SOFTMAX" not in {op["op_name"] for op in it._get_ops_details()}
    scale = it.get_output_details()[0]["quantization"][0]
    assert json.loads((dummy / "ink.json").read_text())["output_scale"] == scale


def test_build_model_extra_conv_keeps_stride_one():
    m = model.build_model(len(classes.CLASSES), (16, 32, 48), extra=True)
    import keras

    convs = [l for l in m.layers if isinstance(l, keras.layers.Conv2D)]
    assert len(convs) == 4
    assert all(c.strides == (1, 1) for c in convs)
    assert m.output_shape == (None, 65)


def test_build_model_dropout_is_training_only(tmp_path):
    m = model.build_model(len(classes.CLASSES), (8, 16, 32), dropout=0.3)
    import keras

    assert any(isinstance(l, keras.layers.Dropout) for l in m.layers)
    x = np.ones((1, 28, 28, 1), np.float32)
    assert np.allclose(m(x, training=False), m(x, training=False))
