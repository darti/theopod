"""The handwriting CNN, limited to the ops MicroFlow supports."""

import keras

INPUT = 28
"""Raster side in pixels (matches `theo_ink::RASTER`)."""


def build_model(
    num_classes: int, widths: tuple[int, int, int] = (8, 16, 32),
    extra: bool = False,
    dropout: float = 0.0,
) -> keras.Model:
    """Build the classifier: three convolutions, each pooled 2x2, then a dense layer.

    Pooling stops at 3x3 so the dense layer still sees where strokes are
    (b/d, 6/9, / and \\ differ only by layout). Convolutions keep stride 1:
    MicroFlow pads 'same' top-left by (k-1)/2, which matches TFLite only
    without stride; 2x2 'valid' pooling does the downsampling. `extra`
    adds a second convolution at 14x14, before the second pooling;
    `dropout` acts in training only and leaves no op in the export.
    """
    w1, w2, w3 = widths
    inputs = keras.Input((INPUT, INPUT, 1))
    x = inputs
    for block, width in enumerate((w1, w2, w3)):  # 28 -> 14 -> 7 -> 3
        x = keras.layers.Conv2D(width, 3, strides=1, padding="same", activation="relu")(x)
        if extra and block == 1:
            x = keras.layers.Conv2D(width, 3, strides=1, padding="same", activation="relu")(x)
        x = keras.layers.AveragePooling2D(2, strides=2, padding="valid")(x)
    x = keras.layers.Reshape((3 * 3 * w3,))(x)
    if dropout:
        x = keras.layers.Dropout(dropout)(x)
    x = keras.layers.Dense(num_classes)(x)
    outputs = keras.layers.Softmax()(x)
    return keras.Model(inputs, outputs)
