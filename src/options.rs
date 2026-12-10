//! The option list of a NixOS system (`options.json`) as a tree of groups.

use std::collections::BTreeMap;

use serde::Deserialize;

/// One NixOS option, as documented by the system that declares it.
#[derive(Debug, Clone, PartialEq)]
pub struct OptionInfo {
    pub path: Vec<String>,
    pub description: String,
    pub type_name: String,
    pub default: Option<String>,
    pub example: Option<String>,
    pub declared_in: Vec<String>,
    pub is_read_only: bool,
}

/// A node of the option tree: `services`, `services.openssh`, and so on.
/// A node can be an option and hold further options at once (`users.users`).
#[derive(Debug, Default, PartialEq)]
pub struct Group {
    pub path: Vec<String>,
    pub option: Option<OptionInfo>,
    pub children: BTreeMap<String, Group>,
}

impl Group {
    pub fn find(&self, path: &[String]) -> Option<&Group> {
        path.iter()
            .try_fold(self, |group, name| group.children.get(name))
    }

    /// Children that are plain options, without further options below them.
    pub fn leaf_options(&self) -> impl Iterator<Item = &OptionInfo> {
        self.children
            .values()
            .filter(|child| child.children.is_empty())
            .filter_map(|child| child.option.as_ref())
    }

    pub fn subgroups(&self) -> impl Iterator<Item = &Group> {
        self.children
            .values()
            .filter(|child| !child.children.is_empty())
    }

    pub fn option_count(&self) -> usize {
        let own = usize::from(self.option.is_some());
        own + self
            .children
            .values()
            .map(Group::option_count)
            .sum::<usize>()
    }

    /// This node and every node below it, parents before children.
    pub fn descendants(&self) -> Vec<&Group> {
        let mut found = vec![self];
        let mut next = 0;
        while next < found.len() {
            found.extend(found[next].children.values());
            next += 1;
        }
        found
    }
}

#[derive(Deserialize)]
struct RawOption {
    loc: Vec<String>,
    #[serde(default)]
    description: Option<String>,
    #[serde(rename = "type", default)]
    type_name: String,
    #[serde(default)]
    default: Option<RawExpression>,
    #[serde(default)]
    example: Option<RawExpression>,
    #[serde(default)]
    declarations: Vec<RawDeclaration>,
    #[serde(rename = "readOnly", default)]
    is_read_only: bool,
}

#[derive(Deserialize)]
struct RawExpression {
    text: String,
}

/// A release's published list names files as plain strings; a list built for
/// one system links them.
#[derive(Deserialize)]
#[serde(untagged)]
enum RawDeclaration {
    Path(String),
    Link { name: String },
}

impl RawDeclaration {
    fn into_name(self) -> String {
        match self {
            RawDeclaration::Path(name) | RawDeclaration::Link { name } => name,
        }
    }
}

pub fn parse(json: &str) -> Result<Group, serde_json::Error> {
    let raw_options: BTreeMap<String, RawOption> = serde_json::from_str(json)?;
    let mut root = Group::default();
    for raw in raw_options.into_values() {
        if is_user_facing(&raw.loc) {
            insert(&mut root, raw);
        }
    }
    Ok(root)
}

/// The list also carries module-system plumbing (`_module.args`) and entries
/// whose name is a fragment of Nix code; neither is something to configure.
fn is_user_facing(path: &[String]) -> bool {
    path.first().is_some_and(|top| {
        top.starts_with(|first: char| first.is_ascii_alphabetic())
            && top
                .chars()
                .all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '_')
    })
}

fn insert(root: &mut Group, raw: RawOption) {
    let mut group = root;
    for depth in 0..raw.loc.len() {
        group = group
            .children
            .entry(raw.loc[depth].clone())
            .or_insert_with(|| Group {
                path: raw.loc[..=depth].to_vec(),
                ..Group::default()
            });
    }
    group.option = Some(OptionInfo {
        path: raw.loc,
        description: raw.description.unwrap_or_default(),
        type_name: raw.type_name,
        default: raw.default.map(|expression| expression.text),
        example: raw.example.map(|expression| expression.text),
        declared_in: raw
            .declarations
            .into_iter()
            .map(RawDeclaration::into_name)
            .collect(),
        is_read_only: raw.is_read_only,
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    const SAMPLE: &str = r#"{
        "services.openssh.enable": {
            "loc": ["services", "openssh", "enable"],
            "description": "Whether to enable the OpenSSH daemon.",
            "type": "boolean",
            "default": {"_type": "literalExpression", "text": "false"},
            "example": {"_type": "literalExpression", "text": "true"},
            "declarations": ["nixos/modules/services/networking/ssh/sshd.nix"],
            "readOnly": false
        },
        "services.openssh.ports": {
            "loc": ["services", "openssh", "ports"],
            "description": "Ports to listen on.",
            "type": "list of 16 bit unsigned integer",
            "declarations": [{"name": "<nixpkgs/sshd.nix>", "url": "https://example.org"}],
            "readOnly": false
        },
        "users.users": {
            "loc": ["users", "users"],
            "type": "attribute set of (submodule)",
            "declarations": [],
            "readOnly": false
        },
        "users.users.<name>.shell": {
            "loc": ["users", "users", "<name>", "shell"],
            "type": "path",
            "declarations": [],
            "readOnly": true
        },
        "_module.args": {
            "loc": ["_module", "args"],
            "type": "lazy attribute set of raw value",
            "declarations": [],
            "readOnly": false
        }
    }"#;

    fn path(names: &[&str]) -> Vec<String> {
        names.iter().map(|name| name.to_string()).collect()
    }

    #[test]
    fn builds_a_tree_from_option_paths() {
        let root = parse(SAMPLE).unwrap();
        let openssh = root.find(&path(&["services", "openssh"])).unwrap();

        assert_eq!(openssh.path, path(&["services", "openssh"]));
        assert!(openssh.option.is_none());
        let names: Vec<_> = openssh
            .leaf_options()
            .map(|option| option.path.last().unwrap().as_str())
            .collect();
        assert_eq!(names, ["enable", "ports"]);
    }

    #[test]
    fn reads_every_documented_field() {
        let root = parse(SAMPLE).unwrap();
        let enable = root
            .find(&path(&["services", "openssh", "enable"]))
            .and_then(|group| group.option.clone())
            .unwrap();

        assert_eq!(enable.description, "Whether to enable the OpenSSH daemon.");
        assert_eq!(enable.type_name, "boolean");
        assert_eq!(enable.default.as_deref(), Some("false"));
        assert_eq!(enable.example.as_deref(), Some("true"));
        assert_eq!(
            enable.declared_in,
            ["nixos/modules/services/networking/ssh/sshd.nix"]
        );
        assert!(!enable.is_read_only);
    }

    #[test]
    fn accepts_declarations_given_as_links() {
        let root = parse(SAMPLE).unwrap();
        let ports = root
            .find(&path(&["services", "openssh", "ports"]))
            .and_then(|group| group.option.clone())
            .unwrap();

        assert_eq!(ports.declared_in, ["<nixpkgs/sshd.nix>"]);
        assert_eq!(ports.default, None);
    }

    #[test]
    fn a_node_can_be_an_option_and_a_group() {
        let root = parse(SAMPLE).unwrap();
        let users = root.find(&path(&["users"])).unwrap();
        let accounts = users.subgroups().next().unwrap();

        assert_eq!(accounts.path, path(&["users", "users"]));
        assert!(accounts.option.is_some());
        assert_eq!(users.leaf_options().count(), 0);
        assert_eq!(users.option_count(), 2);
    }

    #[test]
    fn leaves_out_module_system_plumbing() {
        let root = parse(SAMPLE).unwrap();

        let top_level: Vec<_> = root.children.keys().collect();
        assert_eq!(top_level, ["services", "users"]);
    }

    #[test]
    fn lists_descendants_parents_first() {
        let root = parse(SAMPLE).unwrap();
        let services = root.find(&path(&["services"])).unwrap();

        let paths: Vec<_> = services
            .descendants()
            .into_iter()
            .map(|group| group.path.join("."))
            .collect();
        assert_eq!(
            paths,
            [
                "services",
                "services.openssh",
                "services.openssh.enable",
                "services.openssh.ports"
            ]
        );
    }

    #[test]
    fn rejects_text_that_is_not_an_option_list() {
        assert!(parse("[1, 2]").is_err());
    }

    /// Run with `NIXOS_OPTIONS_JSON=<file> cargo test` against a real list.
    #[test]
    fn parses_a_real_option_list_when_one_is_given() {
        let Ok(file) = std::env::var("NIXOS_OPTIONS_JSON") else {
            return;
        };
        let root = parse(&std::fs::read_to_string(file).unwrap()).unwrap();

        assert!(root.option_count() > 10_000);
        assert!(
            root.find(&path(&["services", "openssh", "enable"]))
                .is_some()
        );
    }
}
