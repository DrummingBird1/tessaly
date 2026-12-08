//! The build script of every program: on Windows, writes the product name
//! and version into the program's file properties, which code signing
//! requires (docs/CODE_SIGNING.md). Elsewhere it does nothing.

fn main() {
    println!("cargo:rerun-if-changed=../build/windows_resource.rs");
    if std::env::var("CARGO_CFG_TARGET_OS").as_deref() != Ok("windows") {
        return;
    }
    // The name Windows shows for the program, in Task Manager for example.
    let package = std::env::var("CARGO_PKG_NAME").unwrap_or_default();
    let description = match package.as_str() {
        "tessaly_editor" => "Tessaly Editor",
        "tessaly_runtime" => "Tessaly Runtime",
        "tessaly_cook" => "Tessaly Cooker",
        "tessaly_demo" => "Beacons, a game made with Tessaly",
        other => panic!("no Windows description for the package {other}"),
    };
    let mut resource = winresource::WindowsResource::new();
    // The file and product versions come from the package's version.
    resource.set("ProductName", "Tessaly");
    resource.set("FileDescription", description);
    resource.set("CompanyName", "Tessaly contributors");
    resource.set("LegalCopyright", "MIT OR Apache-2.0");
    if let Err(error) = resource.compile() {
        panic!("could not write the Windows file properties: {error}");
    }
}
