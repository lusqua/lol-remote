// Embeds the icon in the .exe (shown in Explorer and shortcuts).
fn main() {
    println!("cargo:rerun-if-changed=../assets/icon.ico");
    let mut res = winresource::WindowsResource::new();
    res.set_icon("../assets/icon.ico");
    res.set("ProductName", "LoL Remote");
    res.set("FileDescription", "LoL Remote");
    if let Err(e) = res.compile() {
        println!("cargo:warning=icon not embedded: {e}");
    }
}
