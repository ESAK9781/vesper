//! Gives `Vesper.exe` its icon and version details. Does nothing elsewhere.

fn main() {
    println!("cargo:rerun-if-changed=build.rs");
    #[cfg(windows)]
    {
        println!("cargo:rerun-if-changed=packaging/windows/vesper.rc");
        println!("cargo:rerun-if-changed=packaging/windows/vesper.ico");
        let part = |name: &str| std::env::var(format!("CARGO_PKG_VERSION_{name}")).unwrap();
        embed_resource::compile_for(
            "packaging/windows/vesper.rc",
            ["bible-app"],
            embed_resource::ParamsMacrosAndIncludeDirs(
                [
                    format!("VERSION_COMMAS={},{},{},0", part("MAJOR"), part("MINOR"), part("PATCH")),
                    format!("VERSION_TEXT=\"{}\"", env!("CARGO_PKG_VERSION")),
                ],
                ["packaging/windows"],
            ),
        )
        .manifest_optional()
        .unwrap();
    }
}
