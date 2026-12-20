use super::*;
use speculoos::prelude::*;

fn kinds(source: &str) -> Vec<ViolationKind> {
    violations("screen.slint", source)
        .into_iter()
        .map(|violation| violation.kind)
        .collect()
}

#[test]
fn strings_bare_text_is_untranslated() {
    let found = violations("screen.slint", r#"text: "Annuler";"#);
    assert_that!(found.len()).is_equal_to(1);
    assert_that!(found[0].kind).is_equal_to(ViolationKind::Untranslated);
    assert_that!(found[0].line).is_equal_to(1);
    assert_that!(found[0].literal.as_str()).is_equal_to("Annuler");
}

#[test]
fn strings_pick_arguments_pass() {
    assert_that!(kinds(r#"text: Tr.pick("reste " + m, m + " left");"#)).is_empty();
    assert_that!(kinds(
        r#"text: Tr.plural(n, "un", "des", "one", (n > 2) ? "many" : "few");"#
    ))
    .is_empty();
}

#[test]
fn strings_paren_inside_literal_passes() {
    assert_that!(kinds(r#"text: Tr.pick("a (b", "c) d");"#)).is_empty();
    // The unbalanced literal paren must not end the pick early.
    assert_that!(kinds("text: Tr.pick(\"a (b\", \"c\") + \"Dehors\";"))
        .is_equal_to(vec![ViolationKind::Untranslated]);
}

#[test]
fn strings_empty_translation_flagged() {
    assert_that!(kinds(r#"text: Tr.pick("", "none");"#))
        .is_equal_to(vec![ViolationKind::EmptyTranslation]);
    assert_that!(kinds(r#"text: Tr.plural(n, "a", "b", "c", "");"#))
        .is_equal_to(vec![ViolationKind::EmptyTranslation]);
}

#[test]
fn strings_comments_and_imports_pass() {
    let source = "// text: \"Annuler\"\n/* \"Retour\"\n \"Suite\" */\nimport { A } from \"pod.slint\";\nimport {\n  B,\n} from \"other.slint\";\n";
    assert_that!(kinds(source)).is_empty();
}

#[test]
fn strings_image_url_passes() {
    assert_that!(kinds(r#"source: @image-url("icons/wifi.svg");"#)).is_empty();
}

#[test]
fn strings_template_text_is_checked() {
    assert_that!(kinds(r#"text: "\{n} min";"#)).is_equal_to(vec![ViolationKind::Untranslated]);
    assert_that!(kinds(r#"text: "\{n}";"#)).is_empty();
    assert_that!(kinds(r#"text: Tr.pick("\{n} min", "\{n} min");"#)).is_empty();
    // A literal inside the expression is checked on its own.
    assert_that!(kinds(r#"text: "\{ok ? "Oui" : "1"}";"#))
        .is_equal_to(vec![ViolationKind::Untranslated]);
}

#[test]
fn strings_letterless_literals_pass() {
    assert_that!(kinds(r#"a: " · "; b: ":"; c: " %"; d: "12"; e: "";"#)).is_empty();
}

#[test]
fn strings_allowlist_passes() {
    assert_that!(kinds(r#"font-family: "Inter";"#)).is_empty();
    assert_that!(kinds(r#"a: "BOOT"; b: "PWR";"#)).is_empty();
    assert_that!(kinds(
        "component Charset inherits Text {\n  text: \"Abc\";\n}\n"
    ))
    .is_empty();
    assert_that!(kinds(
        "component Charset inherits Text {\n}\ntext: \"Abc\";\n"
    ))
    .is_equal_to(vec![ViolationKind::Untranslated]);
    assert_that!(violations("keyboard.slint", r#"key: "a";"#)).is_empty();
    assert_that!(violations("key_cap.slint", r#"key: "é";"#)).is_empty();
    assert_that!(violations("other.slint", r#"key: "a";"#).len()).is_equal_to(1);
    assert_that!(violations("keyboard.slint", r#"key: "ab";"#).len()).is_equal_to(1);
}

#[test]
fn strings_ignore_marker_passes() {
    assert_that!(kinds("text: \"Français\"; // i18n-ignore\n")).is_empty();
    assert_that!(kinds("text: \"Français\"; // other\n"))
        .is_equal_to(vec![ViolationKind::Untranslated]);
}

#[test]
fn strings_escaped_quote_inside_literal() {
    let found = violations("screen.slint", r#"text: "dit \"oui\" ici"; b: "Non";"#);
    assert_that!(found.len()).is_equal_to(2);
    assert_that!(found[0].literal.as_str()).is_equal_to("dit \"oui\" ici");
    assert_that!(found[1].literal.as_str()).is_equal_to("Non");
}

#[test]
fn strings_non_ascii_literal_located() {
    let found = violations("screen.slint", "a: 1;\nb: 2;\nc: \"Année\";\n");
    assert_that!(found.len()).is_equal_to(1);
    assert_that!(found[0].line).is_equal_to(3);
    let found = violations("screen.slint", "a: \"é\";\n// ü\nb: \"Été\";");
    assert_that!(found.iter().map(|v| v.line).collect::<Vec<_>>()).is_equal_to(vec![1, 3]);
}

#[test]
fn strings_unterminated_literal_reported() {
    let found = violations("screen.slint", "a: 1;\ntext: \"Annul");
    assert_that!(found.len()).is_equal_to(1);
    assert_that!(found[0].kind).is_equal_to(ViolationKind::Unterminated);
    assert_that!(found[0].line).is_equal_to(2);
}

fn scratch_dir(name: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("theo-sim-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).expect("creates the scratch dir");
    dir
}

#[test]
fn strings_scan_without_contract_fails() {
    let dir = scratch_dir("strings-empty");
    let result = scan(&dir);
    let _ = std::fs::remove_dir_all(&dir);
    assert_that!(matches!(result, Err(ScanError::ContractMissing { .. }))).is_true();
}

#[test]
fn strings_scan_walks_subdirectories_and_skips_named_files() {
    let dir = scratch_dir("strings-walk");
    std::fs::create_dir_all(dir.join("screens")).expect("creates screens");
    std::fs::write(dir.join("pod.slint"), "x: 1;").expect("writes pod");
    std::fs::write(dir.join("tr.slint"), r#"a: "lundi";"#).expect("writes tr");
    std::fs::write(dir.join("screens/ink_collect.slint"), r#"a: "Encre";"#).expect("writes ink");
    std::fs::write(dir.join("screens/home.slint"), "\n a: \"Accueil\";").expect("writes home");
    std::fs::write(dir.join("notes.txt"), r#""Texte""#).expect("writes notes");
    let result = scan(&dir);
    let _ = std::fs::remove_dir_all(&dir);
    let found = result.expect("scans");
    assert_that!(found.len()).is_equal_to(1);
    assert_that!(found[0].0.ends_with("screens/home.slint")).is_true();
    assert_that!(found[0].1.line).is_equal_to(2);
}

#[test]
fn strings_export_paths_and_default_font_pass() {
    assert_that!(kinds("export { A, B } from \"screens/a.slint\";\n")).is_empty();
    assert_that!(kinds("default-font-family: \"Nunito\";\n")).is_empty();
    assert_that!(kinds("text: \"Annuler\";\n")).is_equal_to(vec![ViolationKind::Untranslated]);
}

// Regression (t-415): the word `from` exempted any literal up to the next
// `;`, so a parameter named `from` hid the literal after it. Only an
// `import` or `export … from` statement names a path.
#[test]
fn strings_literal_after_a_from_parameter_is_flagged() {
    assert_that!(kinds(
        "function f(from: Screen) -> string { return \"Texte\"; }\n"
    ))
    .is_equal_to(vec![ViolationKind::Untranslated]);
    assert_that!(kinds(
        "export component A {\n  function f(from: Screen) -> string { return \"Texte\"; }\n}\n"
    ))
    .is_equal_to(vec![ViolationKind::Untranslated]);
    assert_that!(kinds("export * from \"screens/a.slint\";\n")).is_empty();
}

/// The gate (t-415): every user-facing literal in `ui/` goes through `Tr`
/// with every language. A failure lists each literal to convert.
#[test]
fn strings_ui_tree_is_fully_translated() {
    let ui = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../ui");
    let found = scan(&ui).expect("scans ui/");
    let listed: Vec<String> = found
        .iter()
        .map(|(path, v)| format!("{}:{} {:?} {:?}", path.display(), v.line, v.kind, v.literal))
        .collect();
    // speculoos prints only the length: list the literals themselves.
    assert!(
        listed.is_empty(),
        "literals outside Tr:\n{}",
        listed.join("\n")
    );
}
