//! `devtool setup`: writes what a fresh clone needs and git never holds (decision 0023, pick 3). Existing values are
//! kept, so running it again is safe (standard 19.8).

use std::fs;
use std::path::Path;

pub const ENV_FILE: &str = ".env";
pub const DEV_DIR: &str = ".dev";
const EXAMPLE_SETTINGS: &str = "config/settings.example.toml";

/// The secrets .env holds; each gets a random value when missing.
const SECRET_VARS: [&str; 2] = ["APP_DB_PASSWORD", "APP_DEMO_SECRET"];

pub fn run() -> Result<(), String> {
    fs::create_dir_all(DEV_DIR).map_err(|e| format!("cannot create {DEV_DIR}: {e}"))?;

    let existing = fs::read_to_string(ENV_FILE).unwrap_or_default();
    let mut text = existing.clone();
    for name in SECRET_VARS {
        let present = existing.lines().any(|line| line.trim_start().starts_with(&format!("{name}=")));
        if !present {
            if !text.is_empty() && !text.ends_with('\n') {
                text.push('\n');
            }
            text.push_str(&format!("{name}={}\n", super::random_secret()));
        }
    }
    if text != existing {
        let header = "# Development secrets written by \"just setup\". Git ignores this file; never commit it.\n";
        let body = if existing.is_empty() { format!("{header}{text}") } else { text };
        fs::write(ENV_FILE, body).map_err(|e| format!("cannot write {ENV_FILE}: {e}"))?;
        println!("Wrote random development secrets to {ENV_FILE}.");
    } else {
        println!("{ENV_FILE} already holds the development secrets; kept as it is.");
    }

    let settings = Path::new(DEV_DIR).join("settings.toml");
    if settings.exists() {
        println!("{} already exists; kept as it is.", settings.display());
    } else {
        let example =
            fs::read_to_string(EXAMPLE_SETTINGS).map_err(|e| format!("cannot read {EXAMPLE_SETTINGS}: {e}"))?;
        // Development logs everything down to DEBUG (decision 0010).
        let dev = example.replace("level = \"info\"", "level = \"debug\"");
        fs::write(&settings, dev).map_err(|e| format!("cannot write {}: {e}", settings.display()))?;
        println!("Wrote {} (development settings).", settings.display());
    }
    Ok(())
}
