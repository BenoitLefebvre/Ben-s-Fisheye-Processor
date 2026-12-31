//! Gives the Windows program its icon and name.
fn main() {
    println!("cargo:rerun-if-changed=assets/icon.ico");
    #[cfg(windows)]
    winresource::WindowsResource::new()
        .set_icon("assets/icon.ico")
        .set("ProductName", "Ben's Fisheye Processor")
        .set("FileDescription", "Ben's Fisheye Processor")
        .compile()
        .expect("the icon can be added to the program");
}
