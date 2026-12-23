use std::path::Path;

fn main() {
    // The administrator steps run this same exe, from a folder that any program of the user can write to. This makes
    // Windows look for its own DLLs in System32 only. The gnu tools have no such option, so releases use Microsoft's.
    if std::env::var("CARGO_CFG_TARGET_ENV").as_deref() == Ok("msvc") {
        println!("cargo:rustc-link-arg-bins=/DEPENDENTLOADFLAG:0x800");
    }
    println!("cargo:rerun-if-changed=build.rs");
    println!("cargo:rerun-if-changed=dotdash.manifest");
    println!("cargo:rerun-if-changed=assets");
    for page in ["panel.html", "setup.html"] {
        // Named one by one, so that a page appearing later starts a new build.
        println!("cargo:rerun-if-changed=assets/{page}");
        if !Path::new("assets").join(page).exists() {
            println!("cargo:error=server/assets/{page} is missing. Build the web pages first: in web/, `npm install`, then `npm run build`.");
            std::process::exit(1);
        }
    }
    if std::env::var("CARGO_CFG_TARGET_OS").as_deref() != Ok("windows") {
        println!("cargo:error=Dotdash only runs on Windows.");
        std::process::exit(1);
    }
    // windres with the gnu tools, rc.exe with Microsoft's. The icon gets number 1, which tray.rs asks for.
    let mut about = winresource::WindowsResource::new();
    if std::env::var("CARGO_CFG_TARGET_ENV").as_deref() == Ok("gnu") {
        // windres splits an include folder at its spaces, so it gets this one as ".".
        std::env::set_var("CARGO_MANIFEST_DIR", ".");
        about.set_toolkit_path(".");
    }
    about
        .set_icon("assets/icon.ico")
        .set_manifest_file("dotdash.manifest")
        .set("ProductName", "Dotdash")
        .set("FileDescription", "Dotdash")
        .set("OriginalFilename", "Dotdash.exe")
        .set("InternalName", "Dotdash");
    if let Err(problem) = about.compile() {
        println!("cargo:error=The icon and version could not be added to the program: {problem}");
        std::process::exit(1);
    }
}
