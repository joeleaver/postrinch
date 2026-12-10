//! Builds the files every package carries beside the programs
//! (`shipped.txt`) into the crate, so the window can write them into its
//! install (`src/shipped.rs`).

use std::fmt::Write as _;
use std::path::{Path, PathBuf};

fn main() {
    let manifest = PathBuf::from(std::env::var_os("CARGO_MANIFEST_DIR").expect("cargo sets it"));
    let list = manifest.join("shipped.txt");
    println!("cargo::rerun-if-changed={}", list.display());
    let root = manifest
        .ancestors()
        .nth(2)
        .expect("the crate is at crates/postrinch-update in the workspace");
    let text = std::fs::read_to_string(&list).expect("reading shipped.txt");
    let mut out = String::from("&[\n");
    for path in text.lines().map(str::trim) {
        if path.is_empty() || path.starts_with('#') {
            continue;
        }
        let file = root.join(path);
        assert!(
            file.is_file(),
            "shipped.txt names {path}, which is not a file"
        );
        println!("cargo::rerun-if-changed={}", file.display());
        let name = Path::new(path)
            .file_name()
            .and_then(|n| n.to_str())
            .expect("a file name");
        writeln!(
            out,
            "    ({name:?}, include_bytes!({:?})),",
            file.display().to_string()
        )
        .expect("writing to a String");
    }
    out.push(']');
    let dest =
        PathBuf::from(std::env::var_os("OUT_DIR").expect("cargo sets it")).join("shipped.rs");
    std::fs::write(dest, out).expect("writing shipped.rs");
}
