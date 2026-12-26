use std::{fs, path::Path};
/// The inner installer is packed into the setup. Its unpacked size is what the progress bar counts to.
fn main() {
    let app = Path::new("../src-tauri");
    let inner = app.join(format!("target/release/bundle/nsis/Slipstream_{}_x64-setup.exe", std::env::var("CARGO_PKG_VERSION").unwrap()));
    let inner = fs::canonicalize(&inner).unwrap_or_else(|_| panic!("build the app first: {} is missing", inner.display()));
    let size = |p: &Path| fs::metadata(p).unwrap().len();
    let total: u64 = fs::read_dir(app.join("ffmpeg")).unwrap().map(|f| size(&f.unwrap().path())).sum::<u64>() + size(&app.join("target/release/slipstream.exe"));
    println!("cargo:rustc-env=INNER={}", inner.display());
    println!("cargo:rustc-env=UNPACKED={total}");
    println!("cargo:rerun-if-changed={}", inner.display());
    println!("cargo:rerun-if-changed=../ui");
    tauri_build::build()
}
