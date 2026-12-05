//! Embeds the app icon and version info into the Windows executable.
fn main() {
    println!("cargo:rerun-if-changed=../../assets/icons/patchbay.ico");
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
