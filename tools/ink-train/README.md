# ink-train

Trains the handwriting model that `crates/theo-ink` runs on the board with
MicroFlow (ADR on handwriting input; design in
`docs/superpowers/specs/2026-12-18-handwriting-input-design.md`).

- `ink_train/classes.py`: the 65 classes and the three input modes (single
  source; `crates/theo-ink` checks its copy against the exported sidecar).
- `ink_train/model.py`: the CNN, limited to ops MicroFlow supports.
- `ink_train/export.py`: full-int8 TFLite export plus `ink.json` (classes,
  modes, commit, dataset hashes, metrics, parity probes).
- `ink_train/datasets.py`: pinned downloads and guarded extraction.
- `ink_train/uji.py`, `hasy.py`, `emnist.py`: loaders to `Sample`s
  (`sample.py`); images are placed like `rasterise` (`geometry.py`).
- `ink_train/synth.py`, `augment.py`, `coverage.py`: composed symbols,
  seeded augmentation, per-class counts.

## Use

```sh
just ink-test     # pytest (uv fetches Python 3.12 and TensorFlow once)
just ink-audit    # uv.lock freshness and pip-audit of the Python deps
uv run --directory tools/ink-train python -I -m ink_train.export --dummy --out ../../crates/theo-ink/model
```

Training and evaluation (the board's rasteriser and position rules run
on the host through `ink-raster`, rebuilt by both recipes):

```sh
just ink-train --out ../../crates/theo-ink/model   # seed 0; 10 UJI writers held out
just ink-eval --held-out                           # gate on held-out UJI, fills metrics.held_out
just ink-eval --finger tools/ink-train/data/finger.log --writers 3    # gate writer, fills metrics.finger
```

Finger samples from `just ink-collect` can join training:
`just ink-train --out ../../crates/theo-ink/model --finger "$PWD/tools/ink-train/data/finger.log" --finger-writers 1,2`
(an absolute path: the recipe runs from `tools/ink-train`). Writer 3 is
kept for the gate: training refuses it, and `ink-eval` refuses any writer
listed in `metrics.finger_writers_trained`.

The exported model outputs int8 logits (the softmax is training-only);
`ink.json` records `output_scale`. `ink-eval` prints PASS, FAIL or
INCONCLUSIVE (a class under 10 samples) and exits 0 only on PASS.

`just audit` covers only the Rust dependencies; the Python ones are
audited by `just ink-audit`. Datasets are downloaded into `.cache/` and
never committed.

## Data

`python -I -m ink_train.datasets` downloads and extracts the three
datasets into `.cache/` (git-ignored; never committed). Each download is
HTTPS only, size-capped and checked against the SHA-256 pinned in
`ink_train/datasets.py` before extraction; extraction refuses absolute
paths, `..`, links, special files and archives over their entry or size
caps (100k entries and 2 GB by default; HASYv2 holds 168k PNGs and is
allowed 200k).

| Source | Use | Licence |
|---|---|---|
| UJI Pen Characters v2 (UCI 177), 60 writers, on-line strokes | letters, digits, `@ ! ? ( ) " ; : < > $ % . , ' -` | CC BY 4.0: attribution in `ink.json` and here. |
| HASYv2 (Zenodo 259444), 32x32 images | `# & * [ ] { } / \ \| ^ ~ + < > -` | ODbL 1.0. The model is a produced work, not a derivative database: it contains no records of HASYv2 and none can be extracted from it, so the share-alike clause does not reach it; attribution kept here and in `ink.json`. |
| EMNIST ByClass (NIST), 28x28 images | volume for letters (case folded) and digits | NIST publishes no licence on the EMNIST or SD19 pages; NIST's data statement (nist.gov/open/license) grants the right to "print, publish, prepare derivative works and distribute the NIST data" with NIST acknowledged as the source. No checksum is published: the pinned SHA-256 matched two independent downloads. Cite Cohen et al. 2017, arXiv:1702.05373. |
| Finger samples (`data/finger.log`, this project), finger on the board | every class; writers 1–2 trained on, writer 3 kept for the gate | This project's own; committed (see `data/README.md`). |

### Other datasets looked at (t-403, t-437)

The gate fails on the gap between pen or image data and finger strokes,
mostly on letters. These finger or touch sets were weighed against it:

| Source | Content | Status |
|---|---|---|
| HCMYO-A (Mendeley Data `ms3sbpbrgp` v1, Universidad de Guanajuato) | 3 subjects × 36 classes (`a`–`z`, `0`–`9`) × 1000, index finger or stylus on a touchscreen; `data/S0X/<class>/trace_<id>.txt` as `x,y,stroke` pixels, a quarter-turn off (upright = `(y, -x)`); the `s_quat_*` sEMG files are ignored | CC BY 4.0. Tried and dropped (t-437, 2026-12-19): finger w1 plus 50 traces per class and subject (5 augmented copies each), scored on w2, gave top-1 0.747 / top-3 0.888 against 0.750 / 0.871 without it; letters stayed at 0.638. Its cursive, careful hand is not our writers'. Downloaded by hand (Cloudflare blocks scripts); inner `HCMYO-A.zip` SHA-256 `bfdbb0e5ed490eac113a4aabe3620222845c40e501386940dc716ce1c8eee7a6`; not in `datasets.py`. |
| Numeral gestures (Kaggle; Corr et al., arXiv:1709.06871) | ~20k digits by 257 writers, finger and thumb on an iPhone 6 | CC0. Deferred: digits only, already the best category (92–96 %); Kaggle needs an account. |
| MobileTouchDB (BiDA Lab, UAM) | 64k+ finger characters by 217 writers on 94 phones: digits, letters, 8 symbols | Deferred: access by signed agreement only, licence unread (likely research-only, which would bar shipping a model). |
| Chars74K (hand-drawn part) | 62 classes × 55, tablet stylus | Not used: pen data like UJI, no symbols, no writer ids. |

`ink_train/synth.py` composes `= + : ; " _` and `` ` `` from one UJI
writer's own dashes, dots and ticks. `ink_train/coverage.py` counts the
samples per class and source; at 2026-12-19 (EMNIST capped at 6000 per
case and split, synthesis seed 0, 2 composites per source sample):

| class | emnist | hasy | synth | uji | total |
|---|---|---|---|---|---|
| `a` | 8706 | 0 | 0 | 240 | 8946 |
| `b` | 7501 | 0 | 0 | 240 | 7741 |
| `c` | 8171 | 0 | 0 | 240 | 8411 |
| `d` | 8462 | 0 | 0 | 240 | 8702 |
| `e` | 10943 | 0 | 0 | 240 | 11183 |
| `f` | 7840 | 0 | 0 | 240 | 8080 |
| `g` | 7036 | 0 | 0 | 240 | 7276 |
| `h` | 8000 | 0 | 0 | 240 | 8240 |
| `i` | 8475 | 0 | 0 | 240 | 8715 |
| `j` | 6601 | 0 | 0 | 240 | 6841 |
| `k` | 5807 | 0 | 0 | 240 | 6047 |
| `l` | 9345 | 0 | 0 | 240 | 9585 |
| `m` | 7949 | 0 | 0 | 240 | 8189 |
| `n` | 9249 | 0 | 0 | 240 | 9489 |
| `o` | 10622 | 0 | 0 | 240 | 10862 |
| `p` | 7765 | 0 | 0 | 240 | 8005 |
| `q` | 6517 | 0 | 0 | 240 | 6757 |
| `r` | 9129 | 0 | 0 | 240 | 9369 |
| `s` | 9945 | 0 | 0 | 240 | 10185 |
| `t` | 10541 | 0 | 0 | 240 | 10781 |
| `u` | 8484 | 0 | 0 | 240 | 8724 |
| `v` | 7264 | 0 | 0 | 240 | 7504 |
| `w` | 7273 | 0 | 0 | 240 | 7513 |
| `x` | 6495 | 0 | 0 | 240 | 6735 |
| `y` | 7179 | 0 | 0 | 240 | 7419 |
| `z` | 6341 | 0 | 0 | 240 | 6581 |
| `0` | 11778 | 0 | 0 | 120 | 11898 |
| `1` | 12000 | 0 | 0 | 120 | 12120 |
| `2` | 11869 | 0 | 0 | 120 | 11989 |
| `3` | 11969 | 0 | 0 | 120 | 12089 |
| `4` | 11619 | 0 | 0 | 120 | 11739 |
| `5` | 11190 | 0 | 0 | 120 | 11310 |
| `6` | 11705 | 0 | 0 | 120 | 11825 |
| `7` | 12000 | 0 | 0 | 120 | 12120 |
| `8` | 11633 | 0 | 0 | 120 | 11753 |
| `9` | 11686 | 0 | 0 | 120 | 11806 |
| `@` | 0 | 0 | 0 | 120 | 120 |
| `#` | 0 | 1067 | 0 | 0 | 1067 |
| `&` | 0 | 1286 | 0 | 0 | 1286 |
| `+` | 0 | 90 | 240 | 0 | 330 |
| `=` | 0 | 0 | 240 | 0 | 240 |
| `*` | 0 | 557 | 0 | 0 | 557 |
| `;` | 0 | 0 | 240 | 120 | 360 |
| `:` | 0 | 0 | 240 | 120 | 360 |
| `!` | 0 | 0 | 0 | 120 | 120 |
| `?` | 0 | 0 | 0 | 120 | 120 |
| `"` | 0 | 0 | 480 | 120 | 600 |
| `(` | 0 | 0 | 0 | 120 | 120 |
| `)` | 0 | 0 | 0 | 120 | 120 |
| `[` | 0 | 916 | 0 | 0 | 916 |
| `]` | 0 | 259 | 0 | 0 | 259 |
| `{` | 0 | 1136 | 0 | 0 | 1136 |
| `}` | 0 | 321 | 0 | 0 | 321 |
| `<` | 0 | 876 | 0 | 120 | 996 |
| `>` | 0 | 260 | 0 | 120 | 380 |
| `/` | 0 | 532 | 0 | 0 | 532 |
| `$` | 0 | 387 | 0 | 120 | 507 |
| `%` | 0 | 887 | 0 | 120 | 1007 |
| `^` | 0 | 1452 | 0 | 0 | 1452 |
| `~` | 0 | 2008 | 0 | 0 | 2008 |
| `\|` | 0 | 847 | 0 | 0 | 847 |
| `\` | 0 | 774 | 0 | 0 | 774 |
| `dot` | 0 | 0 | 0 | 120 | 120 |
| `tick` | 0 | 0 | 480 | 240 | 720 |
| `dash` | 0 | 118 | 240 | 120 | 478 |

`@ ! ? ( )` and `dot` come from UJI alone (120 samples, 60 writers), so
training checks `coverage.check(report, minimum=120)` and relies on
augmentation for them; every other class has at least 240.
