# theo-text architecture

`no_std` crate, no allocation, no dependency: the text edits behind the
on-screen keyboard (t-341, ADR-0049). The keyboard (`ui/components/keyboard.slint`)
only reports keys (`typed`, `erased`); its owner keeps the text and edits it
with these functions, because Slint has no substring.

- `accepts(text, key, max_chars, max_bytes)`: whether a key fits, in `char`s
  and in the owner's UTF-8 capacity (`heapless::String<N>` holds N bytes).
- `erase_point(text)`: where to truncate to erase the last `char`.
- `max_chars(i32)`: a Slint `int` maximum as a count, a negative one as 0.

Lengths count `char`s, not grapheme clusters: the keyboard types only
precomposed characters, so the two agree on what it types.

Users: `tools/theo-sim` (`bind_keyboard`) and the firmware (`src/wifi_ui.rs`,
the `TextEdit` global).
Tests: `src/lib_tests.rs` and the doctest (`just test`).
