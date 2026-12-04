//! End-to-end tests that exercise the actual compiled binary: these cover
//! guarantees that live in `main.rs`'s orchestration (argument parsing +
//! image decode + palette compute + write, in that order) rather than in a
//! single pure function in `src/lib.rs`, most importantly that a failure
//! before the palette is computed never touches an existing output file.
//!
//! Every test uses a `tempfile` tempdir for its output path -- never the
//! real `$HOME`/`$XDG_STATE_HOME`.

use std::io::Write as _;
use std::process::Command;

fn bin() -> Command {
    Command::new(env!("CARGO_BIN_EXE_hyprnux-palette"))
}

#[test]
fn seed_to_output_file_end_to_end() {
    let dir = tempfile::tempdir().unwrap();
    let output = dir.path().join("palette.json");

    let status = bin()
        .args(["--seed", "#4d8feb", "--variant", "vibrant", "--output"])
        .arg(&output)
        .status()
        .unwrap();

    assert!(status.success());

    let contents = std::fs::read_to_string(&output).unwrap();
    assert!(contents.contains("\"variant\": \"vibrant\""));
    assert!(contents.contains("\"seed\": \"#4d8feb\""));
    assert!(contents.contains("\"source\": \"seed\""));
}

#[test]
fn print_writes_json_to_stdout_only() {
    let dir = tempfile::tempdir().unwrap();
    // Not passed as --output: --print must not create it.
    let untouched = dir.path().join("palette.json");

    let output = bin()
        .args(["--seed", "#4d8feb", "--print"])
        .current_dir(dir.path())
        .output()
        .unwrap();

    assert!(output.status.success());
    let stdout = String::from_utf8(output.stdout).unwrap();
    assert!(stdout.trim_start().starts_with('{'));
    assert!(stdout.contains("\"seed\": \"#4d8feb\""));
    assert!(!untouched.exists());
}

#[test]
fn wallpaper_seed_end_to_end() {
    let dir = tempfile::tempdir().unwrap();
    let wallpaper = dir.path().join("wall.png");
    let output = dir.path().join("palette.json");

    let image = image::RgbaImage::from_pixel(32, 32, image::Rgba([20, 90, 200, 255]));
    image.save(&wallpaper).unwrap();

    let status = bin()
        .arg("--wallpaper")
        .arg(&wallpaper)
        .arg("--output")
        .arg(&output)
        .status()
        .unwrap();

    assert!(status.success());
    let contents = std::fs::read_to_string(&output).unwrap();
    assert!(contents.contains("\"source\": \"wallpaper\""));
    assert!(contents.contains(&format!("\"image\": {:?}", wallpaper.to_string_lossy())));
}

#[test]
fn decode_error_leaves_existing_output_untouched() {
    let dir = tempfile::tempdir().unwrap();
    let not_an_image = dir.path().join("not-an-image.png");
    let output = dir.path().join("palette.json");

    let mut file = std::fs::File::create(&not_an_image).unwrap();
    file.write_all(b"this is definitely not image data")
        .unwrap();
    drop(file);

    let existing_contents = "{\"previous\":\"palette\"}";
    std::fs::write(&output, existing_contents).unwrap();

    let result = bin()
        .arg("--wallpaper")
        .arg(&not_an_image)
        .arg("--output")
        .arg(&output)
        .output()
        .unwrap();

    assert!(!result.status.success());
    let stderr = String::from_utf8(result.stderr).unwrap();
    assert_eq!(
        stderr.lines().count(),
        1,
        "expected a one-line error, got: {stderr:?}"
    );
    assert!(stderr.starts_with("hyprnux-palette: "));

    // The critical guarantee: a failed run never touches an existing
    // output file, not even to truncate it.
    assert_eq!(std::fs::read_to_string(&output).unwrap(), existing_contents);

    // And no stray temp file was left behind alongside it either.
    let entries: Vec<_> = std::fs::read_dir(dir.path())
        .unwrap()
        .map(|entry| entry.unwrap().file_name())
        .collect();
    assert_eq!(
        entries.len(),
        2,
        "expected only the wallpaper + output files, got {entries:?}"
    );
}

#[test]
fn bad_seed_is_a_one_line_error_and_nonzero_exit() {
    let result = bin().args(["--seed", "not-a-color"]).output().unwrap();

    assert!(!result.status.success());
    let stderr = String::from_utf8(result.stderr).unwrap();
    assert_eq!(stderr.lines().count(), 1);
}

#[test]
fn bad_variant_is_a_one_line_error_and_nonzero_exit() {
    let result = bin()
        .args(["--seed", "#4d8feb", "--variant", "bogus"])
        .output()
        .unwrap();

    assert!(!result.status.success());
    let stderr = String::from_utf8(result.stderr).unwrap();
    assert_eq!(stderr.lines().count(), 1);
}

#[test]
fn missing_source_is_a_one_line_error_and_nonzero_exit() {
    let result = bin().output().unwrap();

    assert!(!result.status.success());
    let stderr = String::from_utf8(result.stderr).unwrap();
    assert_eq!(stderr.lines().count(), 1);
}

#[test]
fn all_variants_print_emits_all_nine_variants() {
    let output = bin()
        .args(["--seed", "#4d8feb", "--all-variants", "--print"])
        .output()
        .unwrap();

    assert!(output.status.success());
    let stdout = String::from_utf8(output.stdout).unwrap();

    assert!(stdout.contains("\"seed\": \"#4d8feb\""));
    // No top-level `"variant"` singular field in the multi-variant shape.
    assert!(!stdout.contains("\"variant\":"));
    for name in [
        "tonalSpot",
        "vibrant",
        "expressive",
        "fidelity",
        "content",
        "fruitSalad",
        "rainbow",
        "neutral",
        "monochrome",
    ] {
        assert!(
            stdout.contains(&format!("\"{name}\":")),
            "missing variant {name:?} in output: {stdout}"
        );
    }
    // Each variant carries both modes.
    assert!(stdout.contains("\"light\":"));
    assert!(stdout.contains("\"dark\":"));
}

#[test]
fn all_variants_without_print_is_a_one_line_error_and_nonzero_exit() {
    let result = bin()
        .args(["--seed", "#4d8feb", "--all-variants"])
        .output()
        .unwrap();

    assert!(!result.status.success());
    let stderr = String::from_utf8(result.stderr).unwrap();
    assert_eq!(stderr.lines().count(), 1);
    assert!(stderr.starts_with("hyprnux-palette: "));
}

#[test]
fn all_variants_wallpaper_end_to_end() {
    let dir = tempfile::tempdir().unwrap();
    let wallpaper = dir.path().join("wall.png");
    let image = image::RgbaImage::from_pixel(32, 32, image::Rgba([20, 90, 200, 255]));
    image.save(&wallpaper).unwrap();

    let output = bin()
        .arg("--wallpaper")
        .arg(&wallpaper)
        .args(["--all-variants", "--print"])
        .output()
        .unwrap();

    assert!(output.status.success());
    let stdout = String::from_utf8(output.stdout).unwrap();
    assert!(stdout.contains("\"source\": \"wallpaper\""));
    assert!(stdout.contains(&format!("\"image\": {:?}", wallpaper.to_string_lossy())));
    assert!(stdout.contains("\"monochrome\":"));
}
