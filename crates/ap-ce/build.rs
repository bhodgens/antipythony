//! Compile the C shim (PyArg_ParseTuple varargs + spec walker + init
//! registry) into the ap-ce staticlib so the extension links one object.

fn main() {
    let src = std::path::Path::new("c/apx_shim.c");
    println!("cargo:rerun-if-changed=c/apx_shim.c");
    println!("cargo:rerun-if-changed=c/apx_numpy_faces.c");
    println!("cargo:rerun-if-changed=../../include/apx_python.h");
    if !src.exists() {
        return;
    }
    let mut b = cc::Build::new();
    b.file(src)
        .include("../../include")
        // Lineage audit: glibc hides process_vm_readv behind __USE_GNU and
        // clang >= 16 hard-errors on the implicit declaration under -std=c11.
        // Harmless on Apple (the shim's #ifdef __APPLE__ path uses
        // vm_read_overwrite; the define is a no-op there).
        .define("_GNU_SOURCE", None)
        .flag_if_supported("-std=c11")
        .flag_if_supported("-fno-stack-check")
        .warnings(false);
    let faces = std::path::Path::new("c/apx_numpy_faces.c");
    if faces.exists() {
        // gh #189 band: the tuple-check helper behind _PyArg_UnpackTuple.
        b.file(faces);
    }
    b.compile("apx_shim");
}
