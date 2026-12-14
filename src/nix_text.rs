//! Values typed as Nix. The loader makes each one the body of a function of
//! the module's arguments, so the text can use `pkgs`, `lib` and `config` and
//! cannot reach outside its own expression.

use std::process::Command;

/// The text before the user's; the loader writes the same, so what parses here loads there.
pub const FUNCTION_HEAD: &str = "{ pkgs, lib, config, ... }:\n";

/// Whether `text` parses as one Nix expression; else Nix's message. Starts a
/// process, so it runs off the main thread.
pub fn check(text: &str) -> Result<(), String> {
    if text.trim().is_empty() {
        return Err("Type a Nix expression.".to_string());
    }
    parses(&format!("{FUNCTION_HEAD}{text}\n"))
}

/// Whether Nix itself parses `expression`; else Nix's message. Starts a process.
pub fn parses(expression: &str) -> Result<(), String> {
    let output = Command::new("nix-instantiate")
        .args(["--parse", "--expr"])
        .arg(expression)
        .output()
        .map_err(|error| format!("nix-instantiate could not be started: {error}"))?;
    if output.status.success() {
        return Ok(());
    }
    let errors = String::from_utf8_lossy(&output.stderr);
    Err(errors
        .lines()
        .find_map(|line| line.strip_prefix("error: "))
        .unwrap_or(errors.trim())
        .to_string())
}

/// Types whose definitions are merged; a value typed for them joins the others.
pub fn merges_definitions(type_name: &str) -> bool {
    const MERGING: [&str; 6] = [
        "list of ",
        "attribute set of ",
        "lazy attribute set of ",
        "submodule",
        "open submodule",
        "strings concatenated with ",
    ];
    MERGING.iter().any(|start| type_name.starts_with(start))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn tells_merging_types_from_replaced_ones() {
        assert!(merges_definitions("list of package"));
        assert!(merges_definitions("attribute set of (submodule)"));
        assert!(merges_definitions("submodule"));
        assert!(!merges_definitions("package"));
        assert!(!merges_definitions("null or package"));
    }

    #[test]
    fn refuses_empty_text_without_starting_nix() {
        assert!(check("  \n").is_err());
    }
}
