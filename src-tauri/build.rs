//! Build-time facts for "About this copy" (commit, build time) and the brand check (decision 0022): the installer's
//! product name in tauri.conf.json, the program and publisher names in tauri.release.conf.json and the data folder in
//! the Windows setup's hooks must be those of brand/brand.json, so they cannot drift apart.

use std::path::{Path, PathBuf};
use std::process::Command;

fn main() {
    let manifest_dir = PathBuf::from(std::env::var("CARGO_MANIFEST_DIR").expect("cargo sets CARGO_MANIFEST_DIR"));
    let root = manifest_dir.parent().expect("src-tauri sits in the repository root").to_path_buf();

    check_brand(&root.join("brand/brand.json"), &manifest_dir);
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
    for file in ["tauri.conf.json", "tauri.release.conf.json", "windows/hooks.nsh"] {
        println!("cargo:rerun-if-changed={file}");
    }
    tauri_build::build();
}

fn read_json(path: &Path) -> serde_json::Value {
    let text = std::fs::read_to_string(path).unwrap_or_else(|e| panic!("cannot read {}: {e}", path.display()));
    serde_json::from_str(&text).unwrap_or_else(|e| panic!("{} is not valid JSON: {e}", path.display()))
}

fn check_brand(brand_file: &Path, manifest_dir: &Path) {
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
    let tauri_conf = read_json(&manifest_dir.join("tauri.conf.json"));
    let release_conf = read_json(&manifest_dir.join("tauri.release.conf.json"));
    let hooks = std::fs::read_to_string(manifest_dir.join("windows/hooks.nsh")).expect("src-tauri/windows/hooks.nsh");
    let hooks_data_folder = hooks
        .lines()
        .find_map(|line| line.strip_prefix("!define APP_DATA_FOLDER "))
        .map(|value| value.trim().trim_matches('"').to_owned());
    let named = [
        ("tauri.conf.json productName", tauri_conf["productName"].as_str().map(str::to_owned), &product),
        (
            "tauri.release.conf.json mainBinaryName",
            release_conf["mainBinaryName"].as_str().map(str::to_owned),
            &product,
        ),
        (
            "tauri.release.conf.json bundle.publisher",
            release_conf["bundle"]["publisher"].as_str().map(str::to_owned),
            &product,
        ),
        ("windows/hooks.nsh APP_DATA_FOLDER", hooks_data_folder, &data_folder),
    ];
    for (place, value, expected) in named {
        if value.as_deref() != Some(expected.as_str()) {
            panic!(
                "brand/brand.json says {expected:?} but src-tauri/{place} is {value:?}: set it to the same name \
                 (brand/README.txt, decision 0022)"
            );
        }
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
