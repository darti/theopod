fn main() {
    let root = std::path::PathBuf::from(std::env::var("CARGO_MANIFEST_DIR").unwrap());
    let out = std::path::PathBuf::from(std::env::var("OUT_DIR").unwrap());
    let shim = root.join("tools/audio-bench/shim");
    println!("cargo:rerun-if-changed={}", shim.display());
    println!("cargo:rustc-link-search=native={}", out.display());
    // The podcast player decodes AAC with it (t-200, ADR-0026).
    opencore(&root, &shim, &out);
    if std::env::var_os("CARGO_FEATURE_AUDIO_BENCH").is_some() {
        audio_bench(&root, &shim, &out);
    }

    slint_build::compile_with_config(
        "ui/main.slint",
        slint_build::CompilerConfiguration::new()
            .embed_resources(slint_build::EmbedResourcesKind::EmbedForSoftwareRenderer),
    )
    .unwrap();
    check_embedded_fonts(&out.join("main.rs"));
}

/// Fails the build unless each face of `ui/text.slint` is embedded once.
///
/// Slint 1.18.1 maps the `default-font-family` query to the last-imported
/// file of that family and rasterises the queried face under its path, so a
/// wrong import order embeds Nunito Medium twice and SemiBold never
/// (weight-600 text then renders as Medium on the board only).
///
/// The parser reads Slint's generated code, whose layout is not a public
/// API; it was checked against slint-build 1.18.1. After a Slint upgrade,
/// update it if it panics and recheck whether the import order still matters.
// Regression (t-412): Nunito SemiBold was never embedded on the board.
fn check_embedded_fonts(generated: &std::path::Path) {
    const FORMAT: &str = "Slint's generated-code layout changed: update check_embedded_fonts \
                          in build.rs (t-412)";
    const EXPECTED: [(&str, u16); 3] = [("Fredoka", 500), ("Nunito", 500), ("Nunito", 600)];
    let code = std::fs::read_to_string(generated).expect("read OUT_DIR/main.rs");
    let mut faces: Vec<(String, u16)> = code
        .split("sp :: BitmapFont {")
        .skip(1)
        .map(|font| {
            let family = font
                .split_once("family_name : sp :: Slice :: from_slice (\"")
                .and_then(|(_, rest)| rest.split_once('"'))
                .map(|(family, _)| family.to_owned())
                .unwrap_or_else(|| panic!("BitmapFont family_name not found. {FORMAT}"));
            let weight = font
                .split_once("weight : ")
                .and_then(|(_, rest)| rest.split_once("u16"))
                .and_then(|(weight, _)| weight.trim().parse().ok())
                .unwrap_or_else(|| panic!("BitmapFont weight not found. {FORMAT}"));
            (family, weight)
        })
        .collect();
    faces.sort();
    let mut expected: Vec<(String, u16)> = EXPECTED
        .iter()
        .map(|(family, weight)| ((*family).to_owned(), *weight))
        .collect();
    expected.sort();
    assert_eq!(
        faces, expected,
        "embedded fonts (family, weight) differ from EXPECTED in build.rs (t-412): update \
         EXPECTED if a face was added to or removed from ui/text.slint, otherwise check the \
         import order there (no BitmapFont at all means {FORMAT})"
    );
}

/// Builds Helix AAC (LC, no SBR) and Helix MP3 for `audio-bench` (t-164, ADR-0026).
///
/// The RPSL/RCSL sources are fetched into `target/helix` by `just audio-bench`
/// and never committed until the licence review; the clips stay in
/// `target/audio-bench` (copyrighted audio).
fn audio_bench(root: &std::path::Path, shim: &std::path::Path, out: &std::path::Path) {
    let helix = root.join("target/helix");
    let clips = root.join("target/audio-bench");
    println!("cargo:rerun-if-changed={}", clips.display());
    println!("cargo:rustc-env=THEO_AUDIO_CLIPS={}", clips.display());
    let mut objects = Vec::new();
    // Each decoder has its own coder.h/assembly.h: compile each directory
    // with only its own headers; symbols are prefixed (raac_, xmp3_).
    for dir in ["libhelix-aac", "libhelix-mp3"] {
        let mut sources: Vec<_> = std::fs::read_dir(helix.join(dir))
            .expect("run `just audio-bench` to fetch Helix into target/helix")
            .map(|entry| entry.unwrap().path())
            .filter(|path| {
                path.extension().is_some_and(|ext| ext == "c")
                    && !path
                        .file_name()
                        .unwrap()
                        .to_string_lossy()
                        .starts_with("sbr")
            })
            .collect();
        if dir == "libhelix-aac" {
            sources.push(shim.join("theo_helix.c"));
        }
        for source in &sources {
            let stem = source.file_stem().unwrap().to_string_lossy();
            let object = out.join(format!("{dir}-{stem}.o"));
            let status = std::process::Command::new("xtensa-esp32s3-elf-gcc")
                .args([
                    "-O2",
                    "-mlongcalls",
                    "-ffreestanding",
                    "-ffunction-sections",
                ])
                .args(["-DESP32", "-DUSE_DEFAULT_STDLIB"])
                .arg(format!("-I{}", shim.display()))
                .arg(format!("-I{}", helix.join(dir).display()))
                .arg(format!("-I{}", helix.display()))
                .arg("-c")
                .arg(source)
                .arg("-o")
                .arg(&object)
                .status()
                .expect("xtensa-esp32s3-elf-gcc on PATH (just recipes set it)");
            assert!(status.success(), "compiling {}", source.display());
            objects.push(object);
        }
    }
    let archive = out.join("libhelix.a");
    let _ = std::fs::remove_file(&archive);
    let status = std::process::Command::new("xtensa-esp32s3-elf-ar")
        .arg("crs")
        .arg(&archive)
        .args(&objects)
        .status()
        .expect("xtensa-esp32s3-elf-ar on PATH");
    assert!(status.success(), "archiving Helix");
    println!("cargo:rustc-link-lib=static=helix");
}

/// Builds the PacketVideo AAC decoder (opencore-aacdec, Apache-2.0) with
/// HE-AAC v1/v2 for the player (t-200) and `audio-bench` (t-167).
///
/// `just opencore-aacdec` fetches it from AOSP into `target/opencore-aacdec`
/// and applies `tools/opencore-aacdec/patches` (t-169, ADR-0028); the Android
/// wrapper `SoftAAC.cpp` is left out, `theo_opencore.cpp` replaces it.
fn opencore(root: &std::path::Path, shim: &std::path::Path, out: &std::path::Path) {
    let dir = root.join("target/opencore-aacdec");
    println!("cargo:rerun-if-changed={}", dir.display());
    let mut sources: Vec<_> = std::fs::read_dir(&dir)
        .expect("run `just opencore-aacdec` to fetch opencore-aacdec")
        .map(|entry| entry.unwrap().path())
        .filter(|path| {
            path.extension().is_some_and(|ext| ext == "cpp")
                && path.file_name().is_some_and(|name| name != "SoftAAC.cpp")
        })
        .collect();
    sources.push(shim.join("theo_opencore.cpp"));
    let mut objects = Vec::new();
    for source in &sources {
        let stem = source.file_stem().unwrap().to_string_lossy();
        let object = out.join(format!("opencore-{stem}.o"));
        let status = std::process::Command::new("xtensa-esp32s3-elf-g++")
            .args(["-O2", "-mlongcalls", "-ffunction-sections"])
            // The fixed-point code relies on wrapping signed arithmetic
            // (ADR-0028).
            .arg("-fwrapv")
            .args(["-fno-exceptions", "-fno-rtti", "-Wno-narrowing"])
            .args(["-DAAC_PLUS", "-DHQ_SBR", "-DPARAMETRICSTEREO"])
            .args(["-DOSCL_IMPORT_REF=", "-DOSCL_EXPORT_REF="])
            .arg("-DOSCL_UNUSED_ARG(x)=(void)(x)")
            .arg(format!("-I{}", dir.display()))
            .arg("-c")
            .arg(source)
            .arg("-o")
            .arg(&object)
            .status()
            .expect("xtensa-esp32s3-elf-g++ on PATH (just recipes set it)");
        assert!(status.success(), "compiling {}", source.display());
        objects.push(object);
    }
    let archive = out.join("libopencore.a");
    let _ = std::fs::remove_file(&archive);
    let status = std::process::Command::new("xtensa-esp32s3-elf-ar")
        .arg("crs")
        .arg(&archive)
        .args(&objects)
        .status()
        .expect("xtensa-esp32s3-elf-ar on PATH");
    assert!(status.success(), "archiving opencore-aacdec");
    println!("cargo:rustc-link-lib=static=opencore");
}
