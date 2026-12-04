//! Embeds the optional secrets.toml. The icon, emoji, assets/cisco and translation tables are built by crates/assets/build.rs.
use std::{env, fs, path::{Path, PathBuf}};

fn manifest_dir() -> PathBuf { PathBuf::from(env::var("CARGO_MANIFEST_DIR").unwrap()) }

/// The keys of `secrets.toml` and the environment variables that override them at build time.
const SECRETS: &[(&str, &str, &str)] = &[
    ("webex_client_id", "WEBOX_CLIENT_ID", "CLIENT_ID"),
    ("webex_client_secret", "WEBOX_CLIENT_SECRET", "CLIENT_SECRET"),
    ("giphy_api_key", "WEBOX_GIPHY_API_KEY", "GIPHY_API_KEY"),
];

/// Reads `key = "value"` lines from `secrets.toml` at the repo root (if present) and writes
/// `Option<&str>` constants; a non-empty build-time env var wins over the file. Nothing is required: a build
/// without secrets runs and shows the "not configured" states.
fn secrets(out: &mut String) {
    let file = manifest_dir().join("secrets.toml");
    // Always watched: registered only when present, a checkout built before secrets.toml existed never picked it up after a
    // pull (sign-in stayed "not configured" until `cargo clean`).
    println!("cargo:rerun-if-changed=secrets.toml");
    let text = fs::read_to_string(&file).unwrap_or_default();
    for (key, var, name) in SECRETS {
        println!("cargo:rerun-if-env-changed={var}");
        let from_file = text.lines().filter_map(|l| l.split_once('=')).find(|(k, _)| k.trim() == *key)
            .map(|(_, v)| v.trim().trim_matches('"').to_string());
        let value = env::var(var).ok().filter(|v| !v.trim().is_empty()).or(from_file).filter(|v| !v.trim().is_empty());
        out.push_str(&format!("pub const {name}: Option<&str> = {value:?};\n"));
    }
}

fn main() {
    let mut sec = String::new();
    secrets(&mut sec);
    fs::write(Path::new(&env::var("OUT_DIR").unwrap()).join("secrets.rs"), sec).unwrap();
}
