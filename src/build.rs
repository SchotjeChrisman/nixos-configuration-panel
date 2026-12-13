//! Building the configuration as the user, without making it active, and
//! following Nix's progress from its `--log-format internal-json` output.

use std::collections::VecDeque;
use std::ffi::OsString;
use std::path::Path;

use serde::Deserialize;
use serde_json::Value;

use crate::configuration::Configuration;

/// Nix's activity and result types (`logging.hh`, Nix 2.34).
const ACTIVITY_BUILDS: u64 = 104;
const ACTIVITY_BUILD: u64 = 105;
const ACTIVITY_SUBSTITUTE: u64 = 108;
const RESULT_BUILD_LOG_LINE: u64 = 101;
const RESULT_PROGRESS: u64 = 105;
const LEVEL_ERROR: u64 = 0;
const JSON_LINE_START: &str = "@nix ";
/// A failed build of a large system can log a great deal; the end is what tells.
const MOST_LOG_LINES: usize = 5000;

/// The command that builds `configuration` and links the result at `out_link`.
pub fn command(configuration: &Configuration, out_link: &Path) -> Vec<OsString> {
    let folder = &configuration.folder;
    let mut command: Vec<OsString> = if folder.join("flake.nix").exists() {
        let mut installable = OsString::from(folder);
        installable.push(format!(
            "#nixosConfigurations.\"{}\".config.system.build.toplevel",
            configuration.host
        ));
        vec![
            "nix".into(),
            "--extra-experimental-features".into(),
            "nix-command flakes".into(),
            "build".into(),
            installable,
        ]
    } else {
        let mut configuration_file = OsString::from("nixos-config=");
        configuration_file.push(folder.join("configuration.nix"));
        vec![
            "nix-build".into(),
            "<nixpkgs/nixos>".into(),
            "--attr".into(),
            "system".into(),
            "-I".into(),
            configuration_file,
        ]
    };
    command.extend(["--log-format".into(), "internal-json".into()]);
    command.extend(["--out-link".into(), out_link.into()]);
    command
}

/// What Nix has told about the build so far.
#[derive(Debug, Default)]
pub struct Progress {
    pub builds_done: u64,
    pub builds_expected: u64,
    /// What Nix is doing now, such as "Building firefox-133.0".
    pub current: String,
    pub log: VecDeque<String>,
    pub errors: Vec<String>,
    builds_activity: Option<u64>,
}

#[derive(Deserialize)]
struct Event {
    action: String,
    #[serde(default)]
    id: u64,
    #[serde(rename = "type", default)]
    kind: u64,
    #[serde(default)]
    level: u64,
    #[serde(default)]
    msg: String,
    /// The message without Nix's trace of where it was evaluated.
    raw_msg: Option<String>,
    #[serde(default)]
    fields: Vec<Value>,
}

impl Progress {
    /// Takes one line Nix wrote to its error output.
    pub fn read_line(&mut self, line: &str) {
        let event = line
            .strip_prefix(JSON_LINE_START)
            .and_then(|json| serde_json::from_str::<Event>(json).ok());
        let Some(event) = event else {
            return self.remember(line.to_string());
        };
        match (event.action.as_str(), event.kind) {
            ("start", ACTIVITY_BUILDS) => self.builds_activity = Some(event.id),
            ("start", ACTIVITY_BUILD) => {
                self.current = format!("Building {}", name_of(&event.fields));
            }
            ("start", ACTIVITY_SUBSTITUTE) => {
                self.current = format!("Downloading {}", name_of(&event.fields));
            }
            ("result", RESULT_PROGRESS) if Some(event.id) == self.builds_activity => {
                let count = |at: usize| event.fields.get(at).and_then(Value::as_u64);
                self.builds_done = count(0).unwrap_or(self.builds_done);
                self.builds_expected = count(1).unwrap_or(self.builds_expected);
            }
            ("result", RESULT_BUILD_LOG_LINE) => {
                if let Some(text) = event.fields.first().and_then(Value::as_str) {
                    self.remember(text.to_string());
                }
            }
            ("msg", _) => {
                if event.level == LEVEL_ERROR {
                    self.errors
                        .push(event.raw_msg.unwrap_or_else(|| event.msg.clone()));
                }
                self.remember(event.msg);
            }
            _ => {}
        }
    }

    /// Between 0 and 1, once Nix knows how many derivations it has to build.
    pub fn fraction(&self) -> Option<f64> {
        (self.builds_expected > 0).then(|| self.builds_done as f64 / self.builds_expected as f64)
    }

    /// The first error, without Nix's "error:" in front.
    pub fn first_error(&self) -> Option<String> {
        let message = strip_colours(self.errors.first()?);
        let message = message.trim().trim_start_matches("error:").trim();
        (!message.is_empty()).then(|| message.to_string())
    }

    fn remember(&mut self, line: String) {
        if self.log.len() == MOST_LOG_LINES {
            self.log.pop_front();
        }
        self.log.push_back(strip_colours(&line));
    }
}

/// `/nix/store/<hash>-firefox-133.0.drv` becomes `firefox-133.0`.
fn name_of(fields: &[Value]) -> String {
    let path = fields.first().and_then(Value::as_str).unwrap_or_default();
    let file = path.rsplit('/').next().unwrap_or(path);
    let name = file.split_once('-').map_or(file, |(_, name)| name);
    name.trim_end_matches(".drv").to_string()
}

/// Nix colours its messages with terminal escapes even in JSON.
pub fn strip_colours(text: &str) -> String {
    let mut plain = String::with_capacity(text.len());
    let mut characters = text.chars();
    while let Some(character) = characters.next() {
        if character == '\u{1b}' {
            for inside in characters.by_ref() {
                if inside.is_ascii_alphabetic() {
                    break;
                }
            }
        } else {
            plain.push(character);
        }
    }
    plain
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::PathBuf;

    #[test]
    fn counts_builds_and_names_the_current_one() {
        let mut progress = Progress::default();
        for line in [
            r#"@nix {"action":"start","id":7,"level":3,"parent":0,"text":"","type":104,"fields":[]}"#,
            r#"@nix {"action":"start","id":9,"level":3,"parent":7,"text":"building","type":105,"fields":["/nix/store/abc123-firefox-133.0.drv","",1,1]}"#,
            r#"@nix {"action":"result","id":7,"type":105,"fields":[2,5,1,0]}"#,
        ] {
            progress.read_line(line);
        }

        assert_eq!(progress.current, "Building firefox-133.0");
        assert_eq!((progress.builds_done, progress.builds_expected), (2, 5));
        assert_eq!(progress.fraction(), Some(0.4));
    }

    #[test]
    fn ignores_progress_of_other_activities() {
        let mut progress = Progress::default();
        progress.read_line(r#"@nix {"action":"start","id":7,"type":104,"fields":[]}"#);
        progress.read_line(r#"@nix {"action":"result","id":3,"type":105,"fields":[100,200,0,0]}"#);

        assert_eq!(progress.fraction(), None);
    }

    #[test]
    fn keeps_errors_and_log_lines_without_colours() {
        let mut progress = Progress::default();
        progress.read_line(
            r#"@nix {"action":"result","id":9,"type":101,"fields":["checking for gcc... no"]}"#,
        );
        progress.read_line(
            "@nix {\"action\":\"msg\",\"level\":0,\"msg\":\"\\u001b[31;1merror:\\u001b[0m\\n … while calling\\n error: The option `x' does not exist.\",\"raw_msg\":\"The option `x' does not exist.\\n\\nDid you mean `y'?\"}",
        );
        progress.read_line("warning: Git tree '/srv/nixos' is dirty");

        assert_eq!(
            progress.first_error().as_deref(),
            Some("The option `x' does not exist.\n\nDid you mean `y'?")
        );
        assert_eq!(progress.log[0], "checking for gcc... no");
        assert_eq!(progress.log[2], "warning: Git tree '/srv/nixos' is dirty");
    }

    #[test]
    fn keeps_an_error_without_a_plain_message_whole() {
        let mut progress = Progress::default();
        progress.read_line(
            r#"@nix {"action":"msg","level":0,"msg":"error: builder for 'x.drv' failed"}"#,
        );

        assert_eq!(
            progress.first_error().as_deref(),
            Some("builder for 'x.drv' failed")
        );
    }

    #[test]
    fn builds_a_flake_for_its_host_and_quotes_the_name() {
        let folder = std::env::temp_dir().join(format!("build-test-{}", std::process::id()));
        std::fs::create_dir_all(&folder).unwrap();
        std::fs::write(folder.join("flake.nix"), "{}").unwrap();
        let configuration = Configuration {
            folder: folder.clone(),
            host: "laptop.home".to_string(),
        };

        let command = command(&configuration, &PathBuf::from("/tmp/result"));
        let installable = command[4].to_string_lossy().into_owned();
        assert!(
            installable
                .ends_with("#nixosConfigurations.\"laptop.home\".config.system.build.toplevel")
        );
        assert!(command.ends_with(&["--out-link".into(), "/tmp/result".into()]));

        std::fs::remove_dir_all(&folder).unwrap();
    }
}
