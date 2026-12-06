//! The helper that registry tests use to write a `file://` URL: a Windows path
//! becomes `file:///C:/...` with forward slashes, a Unix path keeps its form.

#[path = "support/file_url.rs"]
mod file_url;

use file_url::{file_url, file_url_text};

#[test]
fn a_windows_path_becomes_a_file_url_with_a_drive_and_forward_slashes() {
    assert_eq!(
        file_url_text("C:\\Users\\runner\\AppData\\Local\\Temp\\registry"),
        "file:///C:/Users/runner/AppData/Local/Temp/registry"
    );
}

#[test]
fn a_unix_path_keeps_its_form() {
    assert_eq!(file_url_text("/tmp/actus-registry/work"), "file:///tmp/actus-registry/work");
    assert_eq!(file_url(std::path::Path::new("/tmp/registry")), "file:///tmp/registry");
}

#[test]
fn characters_outside_the_unreserved_set_are_escaped() {
    assert_eq!(file_url_text("C:\\Users\\A B\\100%"), "file:///C:/Users/A%20B/100%25");
}

#[test]
fn the_url_is_valid_in_a_toml_basic_string() {
    let url = file_url_text("C:\\Users\\runner\\registry");
    assert!(!url.contains('\\'), "{url}");
}
