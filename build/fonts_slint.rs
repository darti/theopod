//! Reads the (family, weight, size) each `Text` of the `.slint` sources draws
//! with, so the host tests can check `FACES` against the UI (t-413).
//!
//! A text scan, not a Slint parser: it relies on the ADR-0037 rule that every
//! font property sits in a `Text`/`TextInput` element, or a component
//! inheriting one, as a literal `font-family`, `font-weight` and `font-size`.

/// A style drawn by the UI: family, weight and pixel size.
pub type Style = (String, u16, i16);

const FONT_PROPERTIES: [&str; 3] = ["font-family", "font-weight", "font-size"];

/// Returns the styles of the `Text` and `TextInput` elements of `source`.
///
/// Fails on a visible one without a literal family, weight and size (it would
/// draw at Slint's 12 px default, which the trim drops), and on a font
/// property outside such an element (an override the scan cannot attribute).
pub fn text_styles(source: &str) -> Result<Vec<Style>, String> {
    let mut styles = Vec::new();
    let mut covered = 0;
    for (start, _) in source.match_indices('{') {
        let name = element_name(&source[..start]);
        if name != "Text" && name != "TextInput" {
            continue;
        }
        let body = block(&source[start..]);
        covered += font_lines(body);
        let [family, weight, size] = FONT_PROPERTIES.map(|key| property(body, key));
        match (family, weight, size) {
            (Some(family), Some(weight), Some(size)) => {
                let weight = weight
                    .parse()
                    .map_err(|_| format!("font-weight: {weight} is not a literal (t-413)"))?;
                let size = size
                    .strip_suffix("px")
                    .and_then(|size| size.parse().ok())
                    .ok_or_else(|| format!("font-size: {size} is not a literal px size (t-413)"))?;
                styles.push((family.trim_matches('"').to_owned(), weight, size));
            }
            (None, None, None) if property(body, "visible") == Some("false") => {}
            _ => {
                return Err(format!(
                    "a {name} without a literal font-family, font-weight and font-size: use a \
                     Text* component of ui/text.slint (ADR-0037, t-413):\n{body}"
                ));
            }
        }
    }
    if font_lines(source) != covered {
        return Err("a font property outside a Text: set fonts in ui/text.slint (t-413)".into());
    }
    Ok(styles)
}

/// Returns the element or base type opening a block: `Text` for
/// `input := Text {` or `component X inherits Text {`.
fn element_name(before: &str) -> &str {
    let before = before.trim_end();
    let start = before
        .rfind(|c: char| !(c.is_alphanumeric() || c == '-' || c == '_'))
        .map_or(0, |i| i + 1);
    &before[start..]
}

/// Returns the `{ ... }` block `source` starts with, string braces skipped.
fn block(source: &str) -> &str {
    let (mut depth, mut in_string, mut escaped) = (0, false, false);
    for (i, c) in source.char_indices() {
        match c {
            _ if escaped => escaped = false,
            '\\' if in_string => escaped = true,
            '"' => in_string = !in_string,
            '{' if !in_string => depth += 1,
            '}' if !in_string => {
                depth -= 1;
                if depth == 0 {
                    return &source[..=i];
                }
            }
            _ => {}
        }
    }
    source
}

/// Counts the lines of `source` setting a font property.
fn font_lines(source: &str) -> usize {
    source
        .lines()
        .filter(|line| {
            FONT_PROPERTIES
                .iter()
                .any(|key| assigned(line, key).is_some())
        })
        .count()
}

/// Returns the value of the first `key: value;` line of `body`.
fn property<'a>(body: &'a str, key: &str) -> Option<&'a str> {
    body.lines().find_map(|line| assigned(line, key))
}

fn assigned<'a>(line: &'a str, key: &str) -> Option<&'a str> {
    let value = line
        .trim()
        .strip_prefix(key)?
        .trim_start()
        .strip_prefix(':')?;
    Some(value.trim().trim_end_matches(';').trim())
}
