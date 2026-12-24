#!/usr/bin/env python3
"""Writes the UI icons as SVG files under ui/icons/ (t-242, ADR-0037).

One source table: the software renderer rasterises an embedded SVG once, at
its intrinsic size, so each size the UI draws gets its own file
(ui/icons/<size>/<name>.svg) instead of a blurry upscale. Every icon exists at
24 px; `LARGE` lists the bigger ones. It also writes ui/icons.slint, the
`Icons` global the UI reads them from (`play`, `play-32`, ...).

Grid 24 px, 2.5 px stroke, round caps and joins, one colour (black: the UI
recolours with `colorize`). Run: just ui-icons
"""

import pathlib

BASE = 24
# Bigger sizes, only where a screen draws them.
LARGE = {
    "play": (32, 48, 64),
    "pause": (32,),
    "alarm": (32, 48, 64),
    "alert": (48, 64),
    "sd-card": (48,),
    "headphones": (48, 64),
    "settings": (48, 64),
    "bell": (32,),
    # The Accueil's second page (t-495).
    "wifi": (48, 64),
    "wifi-off": (48, 64),
    "power": (48, 64),
    # Cover placeholder in Lecture (t-243): no cover in the contract.
    "image": (32,),
}
STROKE = 2.5  # Theme.icon-stroke (docs/design/README.md)

# name -> list of (element, attributes). "path" strokes by default; add
# ("fill", True) to fill instead.
ARC_L = "M2 8.8a15 15 0 0 1 20 0"
ARC_M = "M5.2 12.4a10.2 10.2 0 0 1 13.6 0"
ARC_S = "M8.6 15.9a5.2 5.2 0 0 1 6.8 0"
DOT = ("circle", {"cx": "12", "cy": "19.6", "r": "1.4", "fill": True})

ICONS = {
    "wifi": [("path", {"d": ARC_L}), ("path", {"d": ARC_M}), ("path", {"d": ARC_S}), DOT],
    "wifi-connecting": [
        ("path", {"d": ARC_L, "dash": "1.5 3.5"}),
        ("path", {"d": ARC_M, "dash": "1.5 3.5"}),
        ("path", {"d": ARC_S, "dash": "1.5 3.5"}),
        DOT,
    ],
    "wifi-off": [
        ("path", {"d": ARC_M}),
        ("path", {"d": ARC_S}),
        DOT,
        ("path", {"d": "M3.5 3.5 20.5 20.5"}),
    ],
    "power": [("path", {"d": "M12 3v8.5"}), ("path", {"d": "M7 6.3a8 8 0 1 0 10 0"})],
    # Langue (t-415): the Settings row that picks the interface language.
    "globe": [
        ("circle", {"cx": "12", "cy": "12", "r": "9"}),
        ("path", {"d": "M3 12h18"}),
        ("ellipse", {"cx": "12", "cy": "12", "rx": "4", "ry": "9"}),
    ],
    "bolt": [("path", {"d": "M13.5 2.5 4.5 13.5h7l-1 8 9-11h-7z", "fill": True})],
    "home": [
        ("path", {"d": "M3.5 11.5 12 4l8.5 7.5"}),
        ("path", {"d": "M5.5 10v10.5h13V10"}),
        ("path", {"d": "M10 20.5v-5.5h4v5.5"}),
    ],
    "play": [("path", {"d": "M7.5 4.8v14.4c0 .8.9 1.3 1.6.9l11.3-7.2c.6-.4.6-1.4 0-1.8L9.1 3.9c-.7-.4-1.6.1-1.6.9z", "fill": True})],
    "pause": [
        ("rect", {"x": "5.5", "y": "4.5", "width": "4.5", "height": "15", "rx": "1.2", "fill": True}),
        ("rect", {"x": "14", "y": "4.5", "width": "4.5", "height": "15", "rx": "1.2", "fill": True}),
    ],
    "rewind": [("path", {"d": "M4.5 12a7.5 7.5 0 1 0 2.2-5.3"}), ("path", {"d": "M4.5 3.5v4h4"})],
    "forward": [("path", {"d": "M19.5 12a7.5 7.5 0 1 1-2.2-5.3"}), ("path", {"d": "M19.5 3.5v4h-4"})],
    "volume": [
        ("path", {"d": "M3.5 9.5h3.5l5-4v13l-5-4H3.5z"}),
        ("path", {"d": "M15.5 9a4.2 4.2 0 0 1 0 6"}),
        ("path", {"d": "M18.5 6.5a8 8 0 0 1 0 11"}),
    ],
    "plus": [("path", {"d": "M12 5v14M5 12h14"})],
    "minus": [("path", {"d": "M5 12h14"})],
    "back": [("path", {"d": "M19.5 12h-15M10.5 6l-6 6 6 6"})],
    "chevron-down": [("path", {"d": "M6 9.5l6 6 6-6"})],
    "chevron-right": [("path", {"d": "M9.5 6l6 6-6 6"})],
    "chevron-up": [("path", {"d": "M6 14.5l6-6 6 6"})],
    "check": [("path", {"d": "M4.5 12.5l5 5L19.5 7"})],
    "download": [("path", {"d": "M12 3.5v11.5M6.5 10l5.5 5.5 5.5-5.5M5 20.5h14"})],
    # An episode not on the pod and not lined up for download (t-474).
    "cloud": [("path", {"d": "M17.5 19H9a7 7 0 1 1 6.71-9h1.79a4.5 4.5 0 1 1 0 9Z"})],
    "alert": [
        ("path", {"d": "M10.3 4.2 2.6 17.8c-.8 1.3.2 2.7 1.7 2.7h15.4c1.5 0 2.5-1.4 1.7-2.7L13.7 4.2c-.8-1.3-2.6-1.3-3.4 0z"}),
        ("path", {"d": "M12 9.5v4.5"}),
        ("circle", {"cx": "12", "cy": "17.2", "r": "1.3", "fill": True}),
    ],
    "sd-card": [
        ("path", {"d": "M8 3h9.5a1.5 1.5 0 0 1 1.5 1.5v15a1.5 1.5 0 0 1-1.5 1.5h-11A1.5 1.5 0 0 1 5 19.5V7z"}),
        ("path", {"d": "M10 7v3M13 7v3M16 7v3"}),
    ],
    # Paramètres (t-341): a 6-tooth gear around its hub.
    "settings": [
        ("path", {"d": "M9.15 5.61L9.70 2.78L14.30 2.78L14.85 5.61L16.11 6.34L18.83 5.40L21.13 9.38L18.96 11.27L18.96 12.73L21.13 14.62L18.83 18.60L16.11 17.66L14.85 18.39L14.30 21.22L9.70 21.22L9.15 18.39L7.89 17.66L5.17 18.60L2.87 14.62L5.04 12.73L5.04 11.27L2.87 9.38L5.17 5.40L7.89 6.34z"}),
        ("circle", {"cx": "12", "cy": "12", "r": "3"}),
    ],
    "alarm": [
        ("circle", {"cx": "12", "cy": "13", "r": "7.5"}),
        ("path", {"d": "M12 9v4l2.5 2"}),
        ("path", {"d": "M3 6.5 6.5 3.5M21 6.5l-3.5-3M6.5 20l-1.5 1.5M17.5 20l1.5 1.5"}),
    ],
    "bell": [
        ("path", {"d": "M6 16.5V11a6 6 0 0 1 12 0v5.5l1.5 2h-15z"}),
        ("path", {"d": "M10 21h4"}),
    ],
    "zz": [("path", {"d": "M4 9.5h6l-6 8h6M14 4.5h6l-6 8h6"})],
    "close": [("path", {"d": "M6 6l12 12M18 6 6 18"})],
    "arrow-up": [("path", {"d": "M12 19.5v-15M6 10.5l6-6 6 6"})],
    "arrow-down": [("path", {"d": "M12 4.5v15M6 13.5l6 6 6-6"})],
    "repeat": [
        ("path", {"d": "M16.5 2.5l3 3-3 3"}),
        ("path", {"d": "M4.5 11.5v-2a4 4 0 0 1 4-4h11"}),
        ("path", {"d": "M7.5 21.5l-3-3 3-3"}),
        ("path", {"d": "M19.5 12.5v2a4 4 0 0 1-4 4h-11"}),
    ],
    "playlist": [
        ("path", {"d": "M3.5 6h13M3.5 11h13M3.5 16h7"}),
        ("path", {"d": "M15 14v6.5l5.5-3.25z", "fill": True}),
    ],
    "copy": [
        ("rect", {"x": "9", "y": "9", "width": "11.5", "height": "11.5", "rx": "2"}),
        ("path", {"d": "M15 9V5.5a2 2 0 0 0-2-2H5.5a2 2 0 0 0-2 2V13a2 2 0 0 0 2 2H9"}),
    ],
    "image": [
        ("rect", {"x": "3.5", "y": "4.5", "width": "17", "height": "15", "rx": "2.5"}),
        ("circle", {"cx": "9", "cy": "9.5", "r": "1.6", "fill": True}),
        ("path", {"d": "M4 17.5l5-5 3.5 3.5 2.5-2.5 5 5"}),
    ],
    # Clavier (t-341): erase, a key pointing left with a cross in it.
    "backspace": [
        ("path", {"d": "M8.5 5h11a2 2 0 0 1 2 2v10a2 2 0 0 1-2 2h-11L2.5 12z"}),
        ("path", {"d": "M11.5 9.5l5 5M16.5 9.5l-5 5"}),
    ],
    # Clavier (t-341): show or hide a password.
    "eye": [
        ("path", {"d": "M2 12s3.5-6.5 10-6.5S22 12 22 12s-3.5 6.5-10 6.5S2 12 2 12z"}),
        ("circle", {"cx": "12", "cy": "12", "r": "3"}),
    ],
    "eye-off": [
        ("path", {"d": "M2 12s3.5-6.5 10-6.5S22 12 22 12s-3.5 6.5-10 6.5S2 12 2 12z"}),
        ("circle", {"cx": "12", "cy": "12", "r": "3"}),
        ("path", {"d": "M3.5 3.5l17 17"}),
    ],
    # Wi-Fi (t-342): a secured network, a known one, a new scan.
    "lock": [
        ("rect", {"x": "4.5", "y": "10.5", "width": "15", "height": "10", "rx": "2"}),
        ("path", {"d": "M8 10.5V7.5a4 4 0 0 1 8 0v3"}),
    ],
    "star": [("path", {"d": "M12 3.2l2.6 5.5 6 .8-4.4 4.1 1.1 5.9L12 16.6l-5.3 2.9 1.1-5.9-4.4-4.1 6-.8z", "fill": True})],
    "refresh": [
        ("path", {"d": "M19.5 12a7.5 7.5 0 1 1-2.2-5.3"}),
        ("path", {"d": "M19.5 3.5v4h-4"}),
    ],
    "headphones": [
        ("path", {"d": "M3.5 17.5V13a8.5 8.5 0 0 1 17 0v4.5"}),
        ("path", {"d": "M3.5 14.5h3.5v6H5a1.5 1.5 0 0 1-1.5-1.5zM20.5 14.5H17v6h2a1.5 1.5 0 0 0 1.5-1.5z"}),
    ],
}


def element(kind, attrs):
    attrs = dict(attrs)
    fill = attrs.pop("fill", False)
    dash = attrs.pop("dash", None)
    paint = 'fill="#000" stroke="none"' if fill else 'fill="none"'
    if dash:
        paint += f' stroke-dasharray="{dash}"'
    rest = " ".join(f'{k}="{v}"' for k, v in attrs.items())
    return f"  <{kind} {rest} {paint}/>"


def svg(parts, size):
    body = "\n".join(element(kind, attrs) for kind, attrs in parts)
    return (
        f'<svg xmlns="http://www.w3.org/2000/svg" width="{size}" height="{size}" '
        f'viewBox="0 0 24 24" stroke="#000" stroke-width="{STROKE}" '
        f'stroke-linecap="round" stroke-linejoin="round">\n'
        f"<!-- Generated by tools/ui-icons/generate.py; edit the table there. -->\n"
        f"{body}\n</svg>\n"
    )


def sizes(name):
    return (BASE,) + LARGE.get(name, ())


def global_file():
    lines = [
        "// Generated by tools/ui-icons/generate.py; edit the table there.",
        "// Icons (24 px grid, 2.5 px stroke, one colour): draw them with",
        "// `Icon` (components/base.slint), which recolours them.",
        "",
        "export global Icons {",
    ]
    for name in ICONS:
        for size in sizes(name):
            prop = name if size == BASE else f"{name}-{size}"
            lines.append(f'    out property <image> {prop}: @image-url("icons/{size}/{name}.svg");')
    lines.append("}")
    return "\n".join(lines) + "\n"


def main():
    ui = pathlib.Path(__file__).resolve().parents[2] / "ui"
    root = ui / "icons"
    count = 0
    for name, parts in ICONS.items():
        for size in sizes(name):
            out = root / str(size)
            out.mkdir(parents=True, exist_ok=True)
            (out / f"{name}.svg").write_text(svg(parts, size))
            count += 1
    (ui / "icons.slint").write_text(global_file())
    print(f"{count} icon files in {root}, ui/icons.slint")


if __name__ == "__main__":
    main()
