# Finger samples (t-403)

`finger.log` holds the characters collected with `just ink-collect` from
three writers, `w=1` to `w=3`, each character five times: 1020 records. Later writers add 204 each
(`w=4` to `w=6`). `just ink-confusions` sessions (t-457) added 216 characters
to `w=2` (cursive, then print) and the 108 of `w=7`: only the 36 characters
the model confuses, three times each, so `w=7` is not a full writer.
Only the `ink` lines of the serial log are kept (`INFO - ink w=… c=… p=…
s=…`, read by `ink_train.finger`); coordinates are box-relative, 0–1000,
times in ms. The collection box is wider than tall and both axes were
normalised separately, so `x` is narrower than written.

Writer 3 is the gate writer: it is never trained on (`finger.GATE_WRITERS`).
Train on the others with `--finger "$PWD/tools/ink-train/data/finger.log"
--finger-writers 1,2`; score the gate with `just ink-eval --finger
tools/ink-train/data/finger.log --writers 3`.

## Adding a writer (t-436)

1. `just ink-collect`, then set a writer number not yet in `finger.log`
   with − / + (the next free one: 8 after `w=7`). Each character is asked three
   times, 204 in all; the rewind button asks the last one again.
   The serial log goes to `tools/ink-train/sessions/<start time>.log`, one
   file per session, git-ignored (it holds the whole boot log).
2. `just ink-extract` (or `just ink-extract path/to/log`) appends the newest
   session: only its `ink` lines, each redone character dropped. It refuses
   a writer number already here, since one number must be one person, and a
   session already extracted.
3. Commit `finger.log`. Records cut short (a `;` split by the 600 ms pause,
   a stray tap) go in `finger.excluded`, which training and `ink-eval` skip.
   Writers 1 and 2 wrote each character five times; `w=2` then wrote each
   confused character six more times.

`just ink-confusions` asks only the 36 characters the model confuses, three
times each (108), and shows what the model read after each one. Its session
may add to a writer already here, never to the gate writer.

## Personalising for one writer (t-403)

The largest gain measured comes from the pod's own writer. With three
repetitions of writer 2 in training, writer 2's last two repetitions score
0.806 top-1 and 0.978 top-3 in-mode, against 0.775 and 0.907 when writer 2
is unseen (writer 3 is unchanged at about 0.76 / 0.92). Each new finger
writer added two to three points for unseen writers.

1. Collect the writer as above (`just ink-collect`, `just ink-extract`) and
   commit `finger.log`.
2. Train with every finger writer but the gate writer:
   `just ink-train --finger "$PWD/tools/ink-train/data/finger.log"
   --finger-writers 1,2,4,5,6,N`.
3. Score the gate (`just ink-eval --finger tools/ink-train/data/finger.log
   --writers 3`), then flash the `handwriting` image.

Richer inputs did not help (t-403 spike, Keras float, writers 2 and 3
unseen): adding box size and position, or a 1-D convolution over the
resampled stroke path, left both writers within noise of the raster alone
(0.77–0.80 top-1, 0.90–0.91 top-3) while the path branch fitted UJI
slightly better. The model learns the path from pen data, not fingers.

These samples are this project's own and may be used, changed and
redistributed with it. The public datasets stay out of git: `datasets.py`
downloads them and checks each archive's SHA-256.
