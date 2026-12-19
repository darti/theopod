// Plain `assert!`: `just test` compiles build/fonts.rs alone with rustc, so
// the tests cannot use speculoos or any other crate.

use super::fonts_slint::{Style, text_styles};
use super::{FACES, Face, trim_glyph_sizes};

const TEST_FACES: [Face; 2] = [("Fredoka", 500, &[20, 48]), ("Nunito", 600, &[20, 26])];

/// One `BitmapGlyphs` entry; the bytes of its glyph contain `]` and `{`.
fn entry(size: i16) -> String {
    format!(
        "sp :: BitmapGlyphs {{\n pixel_size : {size}i16 , glyph_data : sp :: Slice :: \
         from_slice ({{\n static GDATA : [sp :: BitmapGlyph ;\n 1usize] = [sp :: BitmapGlyph \
         {{\n x : 0i16 , data : sp :: Slice :: from_slice ({{\n static DATA : [u8 ;\n 2usize] \
         = * b\"]{{\" ;\n & DATA }}\n) , }}\n] ;\n & GDATA }}\n) , }}"
    )
}

/// One `BitmapFont` whose `GLYPHS` array has `gap` before its length and
/// before each comma, and `tail` before its `]`.
fn font_laid_out(family: &str, weight: u16, sizes: &[i16], gap: &str, tail: &str) -> String {
    let entries: Vec<String> = sizes.iter().map(|&size| entry(size)).collect();
    format!(
        "static SLINT_EMBEDDED_RESOURCE_1 : sp :: BitmapFont = sp :: BitmapFont {{\n family_name \
         : sp :: Slice :: from_slice ({family}) , character_map : sp :: Slice :: from_slice ({{\n \
         static CM : [char ;\n 2usize] = ['{{' , ']'] ;\n & CM }}\n) , glyphs : sp :: Slice :: \
         from_slice ({{\n static GLYPHS : [sp :: BitmapGlyphs ;{gap}{}usize] = [{}{tail}] ;\n & \
         GLYPHS }}\n) , weight : {weight}u16 , italic : false , sdf : false , }}\n ;\n",
        sizes.len(),
        entries.join(&format!("{gap}, ")),
    )
}

/// A font as the trim writes it: single spaces, `]` right after the last entry.
fn font(family: &str, weight: u16, sizes: &[i16]) -> String {
    font_laid_out(&format!("b\"{family}\""), weight, sizes, " ", "")
}

/// A font as slint-build writes it: commas at line starts, `}\n ]` at the end.
fn font_generated(family: &str, weight: u16, sizes: &[i16]) -> String {
    font_laid_out(
        &format!("b\"{family}\""),
        weight,
        sizes,
        "\n             ",
        "\n            ",
    )
}

#[test]
fn trim_glyph_sizes_other_faces_sizes_dropped() {
    let code = format!(
        "use x;\n{}{}fn tail() {{}}\n",
        font("Fredoka", 500, &[12, 20, 26, 48]),
        font("Nunito", 600, &[12, 20, 26, 48]),
    );

    let trimmed = trim_glyph_sizes(&code, &TEST_FACES).unwrap();

    let expected = format!(
        "use x;\n{}{}fn tail() {{}}\n",
        font("Fredoka", 500, &[20, 48]),
        font("Nunito", 600, &[20, 26]),
    );
    assert_eq!(trimmed, expected);
}

#[test]
fn trim_glyph_sizes_generated_layout_kept_entries_unchanged() {
    let code = font_generated("Fredoka", 500, &[12, 20, 26, 48])
        + &font_generated("Nunito", 600, &[12, 20, 26, 48]);

    let trimmed = trim_glyph_sizes(&code, &TEST_FACES).unwrap();

    let expected = font("Fredoka", 500, &[20, 48]) + &font("Nunito", 600, &[20, 26]);
    assert_eq!(trimmed, expected);
}

#[test]
fn trim_glyph_sizes_trimmed_code_unchanged() {
    let code = font_generated("Fredoka", 500, &[12, 20, 26, 48])
        + &font_generated("Nunito", 600, &[12, 20, 26]);
    let trimmed = trim_glyph_sizes(&code, &TEST_FACES).unwrap();

    let again = trim_glyph_sizes(&trimmed, &TEST_FACES).unwrap();

    assert_eq!(again, trimmed);
}

#[test]
fn trim_glyph_sizes_slint_1_18_family_read() {
    let fredoka = |sizes: &[i16]| font_laid_out("\"Fredoka\" . as_bytes ()", 500, sizes, " ", "");
    let nunito = |sizes: &[i16]| font_laid_out("\"Nunito\" . as_bytes ()", 600, sizes, " ", "");
    let code = fredoka(&[12, 20, 48]) + &nunito(&[12, 20, 26]);

    let trimmed = trim_glyph_sizes(&code, &TEST_FACES).unwrap();

    assert_eq!(trimmed, fredoka(&[20, 48]) + &nunito(&[20, 26]));
}

// Regression (t-412): Nunito Medium was embedded twice and SemiBold never.
#[test]
fn trim_glyph_sizes_face_twice_rejected() {
    let faces: [Face; 2] = [("Nunito", 500, &[20]), ("Nunito", 600, &[20])];
    let code = font("Nunito", 500, &[20]) + &font("Nunito", 500, &[20]);

    let error = trim_glyph_sizes(&code, &faces).unwrap_err();

    assert!(error.contains("differ from FACES"), "{error}");
}

#[test]
fn trim_glyph_sizes_unlisted_face_rejected() {
    let code = font("Fredoka", 500, &[20, 48]) + &font("Nunito", 700, &[20, 26]);

    let error = trim_glyph_sizes(&code, &TEST_FACES).unwrap_err();

    assert!(error.contains("Nunito 700"), "{error}");
}

#[test]
fn trim_glyph_sizes_unlisted_size_rejected() {
    let code = font("Fredoka", 500, &[20, 40, 48]) + &font("Nunito", 600, &[20, 26, 40]);

    let error = trim_glyph_sizes(&code, &TEST_FACES).unwrap_err();

    assert!(error.contains("40 px"), "{error}");
}

#[test]
fn trim_glyph_sizes_listed_size_missing_rejected() {
    let code = font("Fredoka", 500, &[20]) + &font("Nunito", 600, &[20, 26]);

    let error = trim_glyph_sizes(&code, &TEST_FACES).unwrap_err();

    assert!(error.contains("Fredoka 500 at 48 px"), "{error}");
}

#[test]
fn trim_glyph_sizes_face_without_size_rejected() {
    let faces: [Face; 1] = [("Fredoka", 500, &[])];

    let error = trim_glyph_sizes(&font("Fredoka", 500, &[12, 20]), &faces).unwrap_err();

    assert!(error.contains("no size for Fredoka 500"), "{error}");
}

#[test]
fn trim_glyph_sizes_size_twice_rejected() {
    let code = font("Fredoka", 500, &[20, 20, 48]) + &font("Nunito", 600, &[20, 26]);

    let error = trim_glyph_sizes(&code, &TEST_FACES).unwrap_err();

    assert!(error.contains("not ascending"), "{error}");
}

#[test]
fn trim_glyph_sizes_field_of_next_font_not_read() {
    let fredoka = font("Fredoka", 500, &[20, 48]).replace("weight : 500u16", "weight : ?");
    let code = fredoka + &font("Nunito", 600, &[20, 26]);

    let error = trim_glyph_sizes(&code, &TEST_FACES).unwrap_err();

    assert!(error.contains("BitmapFont weight not found"), "{error}");
}

#[test]
fn trim_glyph_sizes_no_font_rejected() {
    let error = trim_glyph_sizes("fn main() {}", &TEST_FACES).unwrap_err();

    assert!(error.contains("layout changed"), "{error}");
}

#[test]
fn trim_glyph_sizes_unknown_layout_rejected() {
    let code = font("Fredoka", 500, &[20, 48]).replace("pixel_size", "size");

    let error = trim_glyph_sizes(&code, &TEST_FACES).unwrap_err();

    assert!(error.contains("layout changed"), "{error}");
}

/// Every `.slint` file under `dir`, recursively.
fn slint_files(dir: &std::path::Path, files: &mut Vec<std::path::PathBuf>) {
    for entry in std::fs::read_dir(dir).unwrap() {
        let path = entry.unwrap().path();
        if path.is_dir() {
            slint_files(&path, files);
        } else if path.extension().is_some_and(|ext| ext == "slint") {
            files.push(path);
        }
    }
}

// Run from the repository root (`just test`): the UI is read from `ui/`.
#[test]
fn faces_ui_text_styles_listed() {
    let mut files = Vec::new();
    slint_files(std::path::Path::new("ui"), &mut files);
    let mut styles: Vec<Style> = Vec::new();
    for file in &files {
        let source = std::fs::read_to_string(file).unwrap();
        let found =
            text_styles(&source).unwrap_or_else(|error| panic!("{}: {error}", file.display()));
        styles.extend(found);
    }
    styles.sort();
    styles.dedup();

    let mut listed: Vec<Style> = FACES
        .iter()
        .flat_map(|(family, weight, sizes)| {
            sizes
                .iter()
                .map(|&size| ((*family).to_owned(), *weight, size))
        })
        .collect();
    listed.sort();
    assert!(
        files.len() > 10,
        "ui/ not found: run from the repository root"
    );
    assert_eq!(styles, listed, "update FACES in build/fonts.rs (t-413)");
}

#[test]
fn text_styles_inherited_and_element_read() {
    let source = "component T inherits Text {\n font-family: \"Fredoka\";\n font-weight: 500;\n \
                  font-size: 88px;\n}\ncomponent K { i := TextInput {\n font-family: \"Nunito\";\n \
                  font-weight: 500;\n font-size: 24px;\n edited => { root.x(); }\n }\n}\n";

    let styles = text_styles(source).unwrap();

    assert_eq!(
        styles,
        [
            ("Fredoka".to_owned(), 500, 88),
            ("Nunito".to_owned(), 500, 24)
        ]
    );
}

#[test]
fn text_styles_invisible_text_skipped() {
    let source = "component C inherits Text {\n visible: false;\n text: \"{é}\";\n}\n";

    assert_eq!(text_styles(source).unwrap(), []);
}

#[test]
fn text_styles_default_size_rejected() {
    let source = "component C { Text { text: \"x\"; } }\n";

    let error = text_styles(source).unwrap_err();

    assert!(error.contains("without a literal"), "{error}");
}

#[test]
fn text_styles_override_outside_text_rejected() {
    let source = "component C { TextBody {\n font-size: 40px;\n } }\n";

    let error = text_styles(source).unwrap_err();

    assert!(error.contains("outside a Text"), "{error}");
}
