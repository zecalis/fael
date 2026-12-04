//! Per-machine state + model-hint check (vendored from fael-core for crate-cut).

pub fn state_dir() -> std::path::PathBuf {
    if let Ok(d) = std::env::var("FAEL_STATE_DIR")
        && !d.is_empty()
    {
        return std::path::PathBuf::from(d);
    }
    home()
        .unwrap_or_else(|| ".".into())
        .join(".local/state/fael")
}

fn home() -> Option<std::path::PathBuf> {
    std::env::var_os("HOME")
        .filter(|h| !h.is_empty())
        .map(std::path::PathBuf::from)
        .or_else(std::env::home_dir)
}

pub fn is_hint(model: &str) -> bool {
    matches!(
        model.trim().to_ascii_lowercase().as_str(),
        "s" | "m" | "l" | "small" | "medium" | "large"
    )
}
