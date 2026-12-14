//! Build-time facts for "About this copy" (commit, build time) and the brand check (decision 0022): the installer's
//! product name in tauri.conf.json must be the product in brand/brand.json, so the two cannot drift apart.

use std::path::{Path, PathBuf};
use std::process::Command;

fn main() {
    let manifest_dir = PathBuf::from(std::env::var("CARGO_MANIFEST_DIR").expect("cargo sets CARGO_MANIFEST_DIR"));
    let root = manifest_dir.parent().expect("src-tauri sits in the repository root").to_path_buf();

    check_brand(&root.join("brand/brand.json"), &manifest_dir.join("tauri.conf.json"));
    println!("cargo:rustc-env=APP_COMMIT={}", commit(&root));
    // to the second: the time this build script last ran, which it does whenever the code, the brand or git changes
    println!(
        "cargo:rustc-env=APP_BUILT_AT={}",
        jiff::Timestamp::from_second(jiff::Timestamp::now().as_second()).expect("now is in range")
    );

    for path in ["brand/brand.json", "crates", ".git/HEAD", ".git/index"] {
        println!("cargo:rerun-if-changed={}", root.join(path).display());
    }
    println!("cargo:rerun-if-changed=src");
    println!("cargo:rerun-if-changed=tauri.conf.json");
    tauri_build::build();
}

fn read_json(path: &Path) -> serde_json::Value {
    let text = std::fs::read_to_string(path).unwrap_or_else(|e| panic!("cannot read {}: {e}", path.display()));
    serde_json::from_str(&text).unwrap_or_else(|e| panic!("{} is not valid JSON: {e}", path.display()))
}

fn check_brand(brand_file: &Path, tauri_conf: &Path) {
    let brand = read_json(brand_file);
    let text = |key: &str| match brand[key].as_str() {
        Some(value) if !value.trim().is_empty() => value.to_owned(),
        _ => panic!("brand/brand.json needs a non-empty \"{key}\""),
    };
    let product = text("product");
    let data_folder = text("dataFolder");
    if data_folder.contains(['/', '\\', ':']) || data_folder == "." || data_folder == ".." {
        panic!("brand/brand.json \"dataFolder\" must be one folder name, not a path: {data_folder:?}");
    }
    let product_name = read_json(tauri_conf)["productName"].as_str().unwrap_or_default().to_owned();
    if product_name != product {
        panic!(
            "brand/brand.json names the product {product:?} but src-tauri/tauri.conf.json productName is {product_name:?}: \
             set productName to the same name (brand/README.txt, decision 0022)"
        );
    }
}

/// The short commit hash, with "-modified" when the working tree differs from it; "unknown" outside git.
fn commit(root: &Path) -> String {
    let git = |args: &[&str]| {
        Command::new("git")
            .arg("-C")
            .arg(root)
            .args(args)
            .output()
            .ok()
            .filter(|out| out.status.success())
            .map(|out| String::from_utf8_lossy(&out.stdout).trim().to_owned())
    };
    match git(&["rev-parse", "--short=7", "HEAD"]) {
        Some(hash) if !hash.is_empty() => {
            // --no-optional-locks: status must not rewrite .git/index, which would rerun this script on every build
            let modified = git(&["--no-optional-locks", "status", "--porcelain", "--untracked-files=no"])
                .is_some_and(|s| !s.is_empty());
            if modified { format!("{hash}-modified") } else { hash }
        }
        _ => "unknown".to_owned(),
    }
}
