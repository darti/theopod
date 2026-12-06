use super::*;
use speculoos::prelude::*;

/// A fresh, empty directory under the system temp dir.
fn scratch_dir(name: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("theo-sim-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).expect("creates the scratch dir");
    dir
}

#[test]
fn snapshot_file_name_first_attempt_uses_label_and_unix_ms() {
    assert_that!(file_name("device", 1_765_000_000_123, 0))
        .is_equal_to("snapshot-device-1765000000123.png".to_owned());
}

#[test]
fn snapshot_file_name_later_attempt_adds_suffix() {
    assert_that!(file_name("device", 1_765_000_000_123, 2))
        .is_equal_to("snapshot-device-1765000000123-2.png".to_owned());
}

// Regression (t-242): with the gallery shown, the device and gallery
// snapshots of one key press could not be told apart.
#[test]
fn snapshot_write_unique_same_ms_names_each_window() {
    let dir = scratch_dir("labels");
    let device = write_unique(&dir, "device", 42, b"d").expect("writes the device");
    let gallery = write_unique(&dir, "gallery", 42, b"g").expect("writes the gallery");
    assert_that!(device.file_name().and_then(|n| n.to_str()))
        .is_equal_to(Some("snapshot-device-42.png"));
    assert_that!(gallery.file_name().and_then(|n| n.to_str()))
        .is_equal_to(Some("snapshot-gallery-42.png"));
    let _ = std::fs::remove_dir_all(&dir);
}

// Regression (t-209): two snapshots in the same millisecond overwrote each
// other.
#[test]
fn snapshot_write_unique_same_ms_keeps_both_files() {
    let dir = scratch_dir("unique");
    let first = write_unique(&dir, "device", 42, b"first").expect("writes the first");
    let second = write_unique(&dir, "device", 42, b"second").expect("writes the second");
    assert_that!(first).is_not_equal_to(second.clone());
    assert_that!(first.file_name().and_then(|n| n.to_str()))
        .is_equal_to(Some("snapshot-device-42.png"));
    assert_that!(second.file_name().and_then(|n| n.to_str()))
        .is_equal_to(Some("snapshot-device-42-1.png"));
    assert_that!(std::fs::read(&first).ok()).is_equal_to(Some(b"first".to_vec()));
    assert_that!(std::fs::read(&second).ok()).is_equal_to(Some(b"second".to_vec()));
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn snapshot_write_unique_missing_dir_is_created() {
    let dir = scratch_dir("nested").join("a/b");
    let path = write_unique(&dir, "device", 7, b"x").expect("writes");
    assert_that!(path.is_file()).is_true();
    if let Some(root) = dir.parent().and_then(Path::parent) {
        let _ = std::fs::remove_dir_all(root);
    }
}

#[test]
fn snapshot_encode_png_keeps_dimensions() {
    let rgba = vec![0x80; 368 * 448 * 4];
    let bytes = encode_png(368, 448, &rgba).expect("encodes");
    let reader = png::Decoder::new(std::io::Cursor::new(bytes))
        .read_info()
        .expect("decodes");
    let info = reader.info();
    assert_that!(info.width).is_equal_to(368);
    assert_that!(info.height).is_equal_to(448);
}

#[test]
fn snapshot_encode_png_round_trips_distinct_pixels() {
    // 3 x 2, every byte different, so a swapped channel or row shows.
    let rgba: Vec<u8> = (0..24).map(|i| i * 10).collect();
    let bytes = encode_png(3, 2, &rgba).expect("encodes");
    let mut reader = png::Decoder::new(std::io::Cursor::new(bytes))
        .read_info()
        .expect("decodes");
    let mut decoded = vec![0; reader.output_buffer_size().expect("fits in memory")];
    let frame = reader.next_frame(&mut decoded).expect("reads the frame");
    assert_that!(frame.color_type).is_equal_to(png::ColorType::Rgba);
    assert_that!(frame.bit_depth).is_equal_to(png::BitDepth::Eight);
    assert_that!(decoded[..frame.buffer_size()].to_vec()).is_equal_to(rgba);
}

#[test]
fn snapshot_encode_png_rejects_short_buffer() {
    let result = encode_png(368, 448, &[0; 16]);
    assert_that!(result).is_err();
}

/// A sink whose every write fails.
struct BrokenSink;

impl Write for BrokenSink {
    fn write(&mut self, _: &[u8]) -> std::io::Result<usize> {
        Err(std::io::Error::other("disk full"))
    }

    fn flush(&mut self) -> std::io::Result<()> {
        Ok(())
    }
}

// Regression (t-209): a failed write left an empty or truncated PNG behind.
#[test]
fn snapshot_write_or_remove_failed_write_removes_file() {
    let dir = scratch_dir("broken");
    let path = dir.join("snapshot-1.png");
    std::fs::write(&path, b"").expect("creates the file");
    let result = write_or_remove(&path, BrokenSink, b"png");
    assert_that!(result).is_err();
    assert_that!(path.exists()).is_false();
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn snapshot_write_or_remove_success_keeps_bytes() {
    let mut sink = Vec::new();
    let result = write_or_remove(Path::new("unused.png"), &mut sink, b"png");
    assert_that!(result).is_ok();
    assert_that!(sink).is_equal_to(b"png".to_vec());
}
