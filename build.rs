//! With `--features gizlet-os`, raylib-sys links Gizlet runtime 1's `libraylib.so`
//! located in the directory named by `GIZLET_RAYLIB_LIB` (see `scripts/package.sh`).

fn main() {
    println!("cargo:rerun-if-env-changed=GIZLET_RAYLIB_LIB");
    println!("cargo:rerun-if-env-changed=GIZLET_APP_VERSION");
    if let Ok(version) = std::env::var("GIZLET_APP_VERSION")
        && !version.trim().is_empty()
    {
        println!("cargo:rustc-env=BANANA_APP_VERSION={}", version.trim());
    } else {
        println!(
            "cargo:rustc-env=BANANA_APP_VERSION={}",
            env!("CARGO_PKG_VERSION")
        );
    }
    if std::env::var_os("CARGO_FEATURE_GIZLET_OS").is_none() {
        return;
    }
    if let Some(dir) = std::env::var_os("GIZLET_RAYLIB_LIB") {
        println!("cargo:rustc-link-search=native={}", dir.to_string_lossy());
    }
}
