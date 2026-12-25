fn main() {
    // The Swift runtime ships with macOS; without our .cargo/config.toml (cargo install)
    // the linker adds no path to it.
    println!("cargo:rustc-link-arg=-Wl,-rpath,/usr/lib/swift");
    // Swift compatibility libs live in different places for Xcode and Command Line Tools.
    if let Ok(out) = std::process::Command::new("xcode-select").arg("-p").output() {
        let dev = String::from_utf8_lossy(&out.stdout).trim().to_string();
        for p in ["usr/lib/swift/macosx", "Toolchains/XcodeDefault.xctoolchain/usr/lib/swift/macosx"] {
            let dir = format!("{dev}/{p}");
            if std::path::Path::new(&dir).exists() {
                println!("cargo:rustc-link-search=native={dir}");
            }
        }
    }
}
