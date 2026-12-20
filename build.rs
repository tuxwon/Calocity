// MinHook's C sources ship with the tree; compile them instead of re-deriving
// instruction relocation in Rust. Glyph outlines come from stb_truetype and
// SVG icons from nanosvg, both vendored in the tree and bridged through
// native/*_shim.c.
fn main() {
    let root = "../project/external/minhook";
    let mut build = cc::Build::new();
    for file in ["buffer.c", "hook.c", "trampoline.c", "hde/hde.c"] {
        build.file(format!("{root}/{file}"));
    }
    build
        .include(root)
        .define("MH_STATIC", None)
        .warnings(false)
        .compile("minhook");

    cc::Build::new()
        .file("native/font_shim.c")
        .include("../project/external/xdraw/dependencies/stb")
        .warnings(false)
        .compile("fontshim");

    cc::Build::new()
        .file("native/svg_shim.c")
        .include("../project/external/xdraw/dependencies")
        .warnings(false)
        .compile("svgshim");

    println!("cargo:rerun-if-changed=../project/external/minhook");
    println!("cargo:rerun-if-changed=native/font_shim.c");
    println!("cargo:rerun-if-changed=native/svg_shim.c");
}
