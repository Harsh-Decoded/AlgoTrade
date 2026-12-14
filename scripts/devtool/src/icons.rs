//! `devtool icons`: makes the app icons again from brand/mark.svg after a brand change (decision 0022). The Tauri
//! command line draws every size into target/icons; only the files tauri.conf.json lists are copied to
//! src-tauri/icons, so no unused platform icons enter the repository.

use std::fs;
use std::path::Path;
use std::process::Command;

const MARK: &str = "brand/mark.svg";
const CONFIG: &str = "src-tauri/tauri.conf.json";
const DRAWN: &str = "target/icons";
const APP_DIR: &str = "src-tauri";

pub fn run() -> Result<(), String> {
    let config: serde_json::Value =
        serde_json::from_str(&fs::read_to_string(CONFIG).map_err(|e| format!("cannot read {CONFIG}: {e}"))?)
            .map_err(|e| format!("cannot read {CONFIG}: {e}"))?;
    let listed: Vec<&str> = config["bundle"]["icon"]
        .as_array()
        .ok_or_else(|| format!("{CONFIG} lists no bundle.icon files"))?
        .iter()
        .filter_map(serde_json::Value::as_str)
        .collect();

    let root = std::env::current_dir().map_err(|e| e.to_string())?;
    let npm = if cfg!(windows) { "npm.cmd" } else { "npm" };
    let status = Command::new(npm)
        .args(["--prefix", "ui", "run", "tauri", "--", "icon"])
        .arg(root.join(MARK))
        .arg("-o")
        .arg(root.join(DRAWN))
        .status()
        .map_err(|e| format!("cannot run {npm}: {e}. Run \"just setup\" first."))?;
    if !status.success() {
        return Err(format!("the Tauri icon command failed ({status})"));
    }
    for file in listed {
        let name = Path::new(file).file_name().ok_or_else(|| format!("{CONFIG} lists a bad icon path: {file}"))?;
        let to = Path::new(APP_DIR).join(file);
        fs::copy(Path::new(DRAWN).join(name), &to).map_err(|e| format!("cannot copy {}: {e}", to.display()))?;
        println!("Wrote {}", to.display());
    }
    Ok(())
}
