//! Post-processing of the glyph bitmaps Slint embeds (t-412, t-413, ADR-0037).
//!
//! Slint rasterises every imported face at every literal `font-size` it finds
//! (plus its 12 px default), whatever face that size is drawn with. This
//! module keeps each face's glyphs only at the sizes [`FACES`] lists, and
//! fails unless Slint embedded exactly those faces, each at all of its sizes.
//! The host tests check `FACES` against the text styles of `ui/`.
//!
//! It reads Slint's generated code, whose layout is not a public API: checked
//! on real slint-build 1.18.1 output; the 1.19 `b"X"` family form comes from
//! 1.19.1's generated code. After a Slint upgrade, update it if it fails and
//! recheck whether `ui/text.slint`'s import order still matters (t-416).
//! Dependency-free: `just test` compiles it alone.

/// A face `ui/text.slint` imports: family, weight and the sizes drawn with it.
pub type Face = (&'static str, u16, &'static [i16]);

/// The embedded faces and the pixel sizes each is drawn at.
///
/// Mirrors the `Text*` components of `ui/text.slint` and the keyboard's
/// `TextInput` (Nunito 500/24); `just test` fails if they differ.
pub const FACES: [Face; 3] = [
    ("Fredoka", 500, &[18, 20, 48, 88]),
    ("Nunito", 500, &[20, 24]),
    ("Nunito", 600, &[20, 26, 30]),
];

/// Size Slint always embeds as its default; no visible text is drawn at it.
const SLINT_DEFAULT_SIZE: i16 = 12;

const FONT: &str = "sp :: BitmapFont {";
const FAMILY: &str = "family_name : sp :: Slice :: from_slice (";
const WEIGHT: &str = "weight : ";
const GLYPHS: &str = "static GLYPHS : [sp :: BitmapGlyphs ;";
const GLYPHS_REF: &str = "& GLYPHS";
const SIZE: &str = "sp :: BitmapGlyphs {";
const PIXEL_SIZE: &str = "pixel_size : ";
const FORMAT: &str = "Slint's generated-code layout changed: update build/fonts.rs (t-412, t-413)";

/// Keeps each face's glyphs at its `faces` sizes only.
///
/// Fails unless `code` embeds exactly the `faces` (family, weight), each at
/// all of its sizes in strictly ascending order, and every other embedded
/// size is Slint's default or listed for another face.
pub fn trim_glyph_sizes(code: &str, faces: &[Face]) -> Result<String, String> {
    let mut out = String::with_capacity(code.len());
    let mut found: Vec<(String, u16)> = Vec::new();
    let mut rest = code;
    while let Some(start) = rest.find(FONT) {
        // Every field is searched in this font only, never in the next one.
        let after = start + FONT.len();
        let next = rest[after..].find(FONT).map_or(rest.len(), |i| after + i);
        let font = &rest[start..next];
        let (family, weight) = (family(font)?, weight(font)?);
        let sizes = face_sizes(faces, &family, weight)?;
        let (glyphs, open, close, end) = glyph_array(font)?;
        let kept = kept_entries(&font[open..close], faces, sizes, &family, weight)?;

        out.push_str(&rest[..start]);
        out.push_str(&font[..glyphs]);
        out.push_str(&format!("{GLYPHS} {}usize] = [", kept.len()));
        out.push_str(&kept.join(" , "));
        out.push_str(&font[close..end]);
        found.push((family, weight));
        rest = &rest[start + end..];
    }
    out.push_str(rest);

    found.sort();
    let mut expected: Vec<(String, u16)> = faces
        .iter()
        .map(|(family, weight, _)| ((*family).to_owned(), *weight))
        .collect();
    expected.sort();
    if found != expected {
        return Err(format!(
            "embedded fonts {found:?} differ from FACES {expected:?} in build/fonts.rs: update \
             FACES if a face was added to or removed from ui/text.slint, otherwise check the \
             import order there (t-412; no font at all means {FORMAT})"
        ));
    }
    Ok(out)
}

/// Returns the sizes `faces` lists for (`family`, `weight`), never empty.
fn face_sizes(faces: &[Face], family: &str, weight: u16) -> Result<&'static [i16], String> {
    let (_, _, sizes) = faces
        .iter()
        .find(|(f, w, _)| *f == family && *w == weight)
        .ok_or_else(|| {
            format!(
                "Slint embeds {family} {weight}, which FACES in build/fonts.rs does not list: \
                 add it if a face was added to ui/text.slint, otherwise check the import order \
                 there (t-412)"
            )
        })?;
    if sizes.is_empty() {
        // The renderer indexes the first size: an empty array panics on the board.
        return Err(format!(
            "FACES lists no size for {family} {weight} in build/fonts.rs (t-413)"
        ));
    }
    Ok(sizes)
}

/// Locates the `GLYPHS` array of `font`: (header, body start, body end, `& GLYPHS`).
fn glyph_array(font: &str) -> Result<(usize, usize, usize, usize), String> {
    let glyphs = font.find(GLYPHS).ok_or_else(|| missing("GLYPHS"))?;
    let open = glyphs
        + font[glyphs..]
            .find("= [")
            .ok_or_else(|| missing("GLYPHS = ["))?
        + 3;
    let end = glyphs
        + font[glyphs..]
            .find(GLYPHS_REF)
            .ok_or_else(|| missing(GLYPHS_REF))?;
    let close = font[..end]
        .rfind(']')
        .filter(|&close| close >= open)
        .ok_or_else(|| missing("GLYPHS ]"))?;
    Ok((glyphs, open, close, end))
}

/// Returns the entries of the `GLYPHS` array `body` drawn at `sizes`, unchanged.
fn kept_entries(
    body: &str,
    faces: &[Face],
    sizes: &[i16],
    family: &str,
    weight: u16,
) -> Result<Vec<String>, String> {
    let mut embedded: Vec<i16> = Vec::new();
    let mut kept = Vec::new();
    for entry in body.split(SIZE).skip(1) {
        let size = pixel_size(entry)?;
        if embedded.last().is_some_and(|&last| last >= size) {
            // The renderer binary-searches the sizes: they must strictly ascend.
            return Err(format!(
                "{family} {weight} embeds {size} px after {embedded:?}: not ascending. {FORMAT}"
            ));
        }
        embedded.push(size);
        if sizes.contains(&size) {
            kept.push(format!(
                "{SIZE}{}",
                entry.trim_end().trim_end_matches(',').trim_end()
            ));
        } else if size != SLINT_DEFAULT_SIZE
            && !faces.iter().any(|(_, _, sizes)| sizes.contains(&size))
        {
            return Err(format!(
                "Slint embeds {size} px, which no face of FACES in build/fonts.rs lists: add it \
                 to the face(s) drawn at that size (t-413)"
            ));
        }
    }
    if let Some(size) = sizes.iter().find(|size| !embedded.contains(size)) {
        return Err(format!(
            "Slint did not embed {family} {weight} at {size} px: remove the size from FACES in \
             build/fonts.rs if no text is drawn at it any more (t-413)"
        ));
    }
    Ok(kept)
}

/// Reads a `BitmapFont`'s family, written `b"X"` (1.19) or `"X" . as_bytes ()` (1.18).
fn family(font: &str) -> Result<String, String> {
    font.split_once(FAMILY)
        .map(|(_, rest)| rest.strip_prefix('b').unwrap_or(rest))
        .and_then(|rest| rest.strip_prefix('"'))
        .and_then(|rest| rest.split_once('"'))
        .map(|(family, _)| family.to_owned())
        .ok_or_else(|| missing("BitmapFont family_name"))
}

/// Reads a `BitmapFont`'s `weight : Nu16`.
fn weight(font: &str) -> Result<u16, String> {
    font.split_once(WEIGHT)
        .and_then(|(_, rest)| rest.split_once("u16"))
        .and_then(|(weight, _)| weight.trim().parse().ok())
        .ok_or_else(|| missing("BitmapFont weight"))
}

/// Reads a `BitmapGlyphs` entry's `pixel_size : Ni16`.
fn pixel_size(entry: &str) -> Result<i16, String> {
    entry
        .split_once(PIXEL_SIZE)
        .and_then(|(_, rest)| rest.split_once("i16"))
        .and_then(|(size, _)| size.trim().parse().ok())
        .ok_or_else(|| missing("BitmapGlyphs pixel_size"))
}

fn missing(what: &str) -> String {
    format!("{what} not found. {FORMAT}")
}

#[cfg(test)]
#[path = "fonts_slint.rs"]
mod fonts_slint;

#[cfg(test)]
#[path = "fonts_tests.rs"]
mod fonts_tests;
