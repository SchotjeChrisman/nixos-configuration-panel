//! Making a built system active, the one step that needs root. The panel's
//! helper does it, started through pkexec, so the desktop's password dialog
//! asks and the panel never sees the password.

use std::path::{Path, PathBuf};
use std::process::Command;

const HELPER: &str = "lib/nixos-configuration-panel/activate";
/// NixOS installs setuid programs as wrappers here.
const PKEXEC: &str = "/run/wrappers/bin/pkexec";
/// pkexec's exit codes: the dialog was dismissed; not authorised or no dialog at all.
const DISMISSED: i32 = 126;
const NOT_AUTHORISED: i32 = 127;

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Action {
    /// Active now and at the next boot.
    Switch,
    /// Active from the next boot.
    Boot,
}

impl Action {
    fn argument(self) -> &'static str {
        match self {
            Action::Switch => "switch",
            Action::Boot => "boot",
        }
    }
}

#[derive(Debug, PartialEq)]
pub enum Outcome {
    Done,
    Dismissed,
    /// No password dialog could be shown, or the password was refused. Holds
    /// the commands that do the same in a terminal.
    NotAuthorised(String),
    Failed(String),
}

/// Takes seconds to minutes, so it runs off the main thread.
pub fn activate(action: Action, system: &Path) -> Outcome {
    let output = match helper() {
        Some(helper) => Command::new(PKEXEC)
            .arg("--disable-internal-agent")
            .arg(helper)
            .arg(action.argument())
            .arg(system)
            .output(),
        None => return Outcome::NotAuthorised(commands_to_run(action, system)),
    };
    let output = match output {
        Ok(output) => output,
        Err(_) => return Outcome::NotAuthorised(commands_to_run(action, system)),
    };
    match output.status.code() {
        Some(0) => Outcome::Done,
        Some(DISMISSED) => Outcome::Dismissed,
        Some(NOT_AUTHORISED) => Outcome::NotAuthorised(commands_to_run(action, system)),
        _ => Outcome::Failed(crate::build::strip_colours(
            String::from_utf8_lossy(&output.stderr).trim(),
        )),
    }
}

/// Installed beside the program: `<package>/bin/<program>` and `<package>/lib/nixos-configuration-panel/activate`.
fn helper() -> Option<PathBuf> {
    let program = std::env::current_exe().ok()?;
    let helper = program.parent()?.parent()?.join(HELPER);
    helper.exists().then_some(helper)
}

/// What the helper does, for someone with a terminal and sudo.
pub fn commands_to_run(action: Action, system: &Path) -> String {
    let system = system.display();
    format!(
        "sudo nix-env -p /nix/var/nix/profiles/system --set {system}\n\
         sudo {system}/bin/switch-to-configuration {}",
        action.argument()
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn spells_out_the_commands_for_a_terminal() {
        let system = Path::new("/nix/store/abc-nixos-system-laptop-26.05");

        assert_eq!(
            commands_to_run(Action::Boot, system),
            "sudo nix-env -p /nix/var/nix/profiles/system --set /nix/store/abc-nixos-system-laptop-26.05\n\
             sudo /nix/store/abc-nixos-system-laptop-26.05/bin/switch-to-configuration boot"
        );
    }
}
