// Embed the app icon and version info into LUMA.exe (shown in Explorer and the taskbar).
fn main() {
    #[cfg(windows)]
    {
        let mut res = winresource::WindowsResource::new();
        res.set_icon("assets/luma.ico")
            .set("ProductName", "LUMA")
            .set("FileDescription", "LUMA music player");
        if let Err(e) = res.compile() {
            println!("cargo:warning=could not embed icon: {e}");
        }
    }
}
