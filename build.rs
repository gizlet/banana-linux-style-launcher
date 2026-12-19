//! With `--features gizlet-os`, raylib-sys links Gizlet runtime 1's `libraylib.so`
//! located in the directory named by `GIZLET_RAYLIB_LIB` (see `scripts/package.sh`).

fn main() {
    println!("cargo:rerun-if-env-changed=GIZLET_RAYLIB_LIB");
    if std::env::var_os("CARGO_FEATURE_GIZLET_OS").is_none() {
        return;
    }
    if let Some(dir) = std::env::var_os("GIZLET_RAYLIB_LIB") {
        println!("cargo:rustc-link-search=native={}", dir.to_string_lossy());
    }
}
