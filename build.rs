fn main() {
    println!("cargo:rerun-if-changed=assets/app.ico");
    let mut resource = winresource::WindowsResource::new();
    resource.set_icon("assets/app.ico");
    resource.set("ProductName", "usagi image viewer");
    resource.set("LegalCopyright", "Copyright © usagi software");
    resource.compile().expect("failed to embed Windows resources");
}

