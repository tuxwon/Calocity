fn main() {
    let root = "project/external/minhook";
    let mut build = cc::Build::new();
    for file in [
        "src/buffer.c",
        "src/hook.c",
        "src/trampoline.c",
        "src/hde/hde64.c",
    ] {
        build.file(format!("{root}/{file}"));
    }
    build
        .include(format!("{root}/include"))
        .include(format!("{root}/src"))
        .define("MH_STATIC", None)
        .warnings(false)
        .compile("minhook");

    cc::Build::new()
        .file("native/font_shim.c")
        .include("project/external/xdraw/dependencies/stb")
        .warnings(false)
        .compile("fontshim");

    cc::Build::new()
        .file("native/svg_shim.c")
        .include("project/external/xdraw/dependencies")
        .warnings(false)
        .compile("svgshim");

    println!("cargo:rerun-if-changed=project/external/minhook");
    println!("cargo:rerun-if-changed=native/font_shim.c");
    println!("cargo:rerun-if-changed=native/svg_shim.c");
}
