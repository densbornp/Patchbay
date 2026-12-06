//! * Embeds the app icon and version info into the Windows executable.
//! * Embeds the read-only update token from `PATCHBAY_UPDATE_TOKEN` (set by the release
//!   workflow from a repository secret), XOR-masked so it doesn't show up as plain text
//!   in the binary. That only keeps it out of `strings`; anyone with the binary can
//!   still recover it, which is why the token must be read-only.
use std::hash::{BuildHasher, Hasher};
use std::io::Write;

fn main() {
    println!("cargo:rerun-if-changed=../../assets/icons/patchbay.ico");
    println!("cargo:rerun-if-env-changed=PATCHBAY_UPDATE_TOKEN");

    let token = std::env::var("PATCHBAY_UPDATE_TOKEN").unwrap_or_default();
    let token = token.trim().as_bytes();
    let random = std::collections::hash_map::RandomState::new();
    let key: Vec<u8> = (0..token.len())
        .map(|i| {
            let mut h = random.build_hasher();
            h.write_usize(i);
            h.finish() as u8
        })
        .collect();
    let masked: Vec<u8> = token.iter().zip(&key).map(|(t, k)| t ^ k).collect();
    let out = std::path::Path::new(&std::env::var("OUT_DIR").unwrap()).join("update_token.rs");
    let mut f = std::fs::File::create(out).unwrap();
    writeln!(f, "const TOKEN_KEY: &[u8] = &{key:?};").unwrap();
    writeln!(f, "const TOKEN_MASKED: &[u8] = &{masked:?};").unwrap();

    #[cfg(windows)]
    {
        let mut res = winresource::WindowsResource::new();
        res.set_icon("../../assets/icons/patchbay.ico")
            .set("ProductName", "Patchbay")
            .set("FileDescription", "Patchbay");
        if let Err(e) = res.compile() {
            println!("cargo:warning=could not embed Windows resources: {e}");
        }
    }
}
