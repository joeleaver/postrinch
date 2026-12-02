//! Builds the bundle in, when there is one to build in.
//!
//! - `LIBMPV_BUNDLE_DIR`: a folder holding the library (`libmpv.so.2` for
//!   Linux, `libmpv-2.dll` for Windows) and its `licenses/`. Without it, the
//!   program has no bundle and [`bundled`](crate::bundled) answers `None`.
//! - `LIBMPV_BUNDLE_REQUIRED`: when set, a build without a bundle fails, so
//!   a release cannot go out without one by mistake.

use std::fs;
use std::path::{Path, PathBuf};

use sha2::{Digest, Sha256};

#[path = "src/pack.rs"]
mod pack;

/// How hard the bundle is compressed: once per library, unpacked often.
const LEVEL: i32 = 19;

fn main() {
    println!("cargo:rerun-if-env-changed=LIBMPV_BUNDLE_DIR");
    println!("cargo:rerun-if-env-changed=LIBMPV_BUNDLE_REQUIRED");
    let out = PathBuf::from(std::env::var_os("OUT_DIR").expect("cargo sets OUT_DIR"));
    let code = match std::env::var_os("LIBMPV_BUNDLE_DIR").filter(|d| !d.is_empty()) {
        Some(dir) => bundle(Path::new(&dir), &out),
        None => {
            if std::env::var_os("LIBMPV_BUNDLE_REQUIRED").is_some_and(|r| !r.is_empty()) {
                panic!("LIBMPV_BUNDLE_REQUIRED is set but LIBMPV_BUNDLE_DIR is not");
            }
            "pub(crate) const BUNDLE: Option<Parts> = None;\n".to_owned()
        }
    };
    fs::write(out.join("bundle.rs"), code).expect("writing bundle.rs");
}

/// Pack and compress what `dir` holds into `out`, and answer the code that
/// names it.
fn bundle(dir: &Path, out: &Path) -> String {
    let os = std::env::var("CARGO_CFG_TARGET_OS").expect("cargo sets the target");
    let library = match os.as_str() {
        "linux" => "libmpv.so.2",
        "windows" => "libmpv-2.dll",
        other => panic!("LIBMPV_BUNDLE_DIR is set, but there is no bundled libmpv for {other}"),
    };
    let mut names = vec![library.to_owned()];
    let licenses = dir.join("licenses");
    if !licenses.is_dir() {
        panic!("{} has no licenses folder", dir.display());
    }
    list(&licenses, "licenses", &mut names);
    names.sort();
    let entries: Vec<pack::Entry> = names
        .iter()
        .map(|name| {
            let path = dir.join(name);
            println!("cargo:rerun-if-changed={}", path.display());
            let bytes =
                fs::read(&path).unwrap_or_else(|e| panic!("reading {}: {e}", path.display()));
            pack::Entry {
                name: name.clone(),
                bytes,
            }
        })
        .collect();
    let size: u64 = entries.iter().map(|e| e.bytes.len() as u64).sum();
    let files: Vec<String> = entries
        .iter()
        .map(|e| format!("({:?}, {:?})", e.name, pack::hex(&Sha256::digest(&e.bytes))))
        .collect();
    let packed = pack::write(&entries);
    // Named by all it holds, so a change to a license is a new folder too.
    let id = pack::hex(&Sha256::digest(&packed))[..32].to_owned();
    let compressed = zstd::encode_all(packed.as_slice(), LEVEL).expect("compressing the bundle");
    fs::write(out.join("bundle.zst"), compressed).expect("writing bundle.zst");
    format!(
        "pub(crate) const BUNDLE: Option<Parts> = Some(Parts {{\n    \
             compressed: include_bytes!(concat!(env!(\"OUT_DIR\"), \"/bundle.zst\")),\n    \
             id: {id:?},\n    \
             library: {library:?},\n    \
             size: {size},\n    \
             files: &[{}],\n\
         }});\n",
        files.join(", ")
    )
}

/// The files under `folder`, named from `prefix`, into `names`.
fn list(folder: &Path, prefix: &str, names: &mut Vec<String>) {
    println!("cargo:rerun-if-changed={}", folder.display());
    let entries =
        fs::read_dir(folder).unwrap_or_else(|e| panic!("reading {}: {e}", folder.display()));
    for entry in entries {
        let entry = entry.expect("listing a folder");
        let name = entry.file_name().into_string().expect("a UTF-8 file name");
        let name = format!("{prefix}/{name}");
        let kind = entry.file_type().expect("a file's type");
        if kind.is_dir() {
            list(&entry.path(), &name, names);
        } else if kind.is_file() {
            names.push(name);
        } else {
            panic!("{} is neither a file nor a folder", entry.path().display());
        }
    }
}
