//! The option list of a NixOS system (`options.json`) as a tree of groups.

use std::borrow::Cow;
use std::collections::BTreeMap;

use serde::Deserialize;

use crate::label::plain_label;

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

impl OptionInfo {
    /// Declared outside NixOS, in the configuration's own modules or another
    /// flake's: the option list names those by their absolute path, and the
    /// modules of NixOS relative to nixpkgs (`nixos/modules/…`, `<nixpkgs/…>`).
    pub fn is_from_own_modules(&self) -> bool {
        !self.declared_in.is_empty() && self.declared_in.iter().all(|file| file.starts_with('/'))
    }
}

/// A node of the option tree: `services`, `services.openssh`, and so on.
/// A node can be an option and hold further options at once (`users.users`).
#[derive(Debug, Default, Clone, PartialEq)]
pub struct Group {
    pub path: Vec<String>,
    pub option: Option<OptionInfo>,
    pub children: BTreeMap<String, Group>,
}

impl Group {
    /// Like `find`, but a name the tree does not hold goes through the group's
    /// template (`users.users.<name>` for `users.users.chris`), renamed.
    pub fn resolve(&self, path: &[String]) -> Option<Cow<'_, Group>> {
        let mut group = self;
        for (depth, name) in path.iter().enumerate() {
            group = match group.children.get(name) {
                Some(child) => child,
                None => {
                    let start = [group.path.as_slice(), std::slice::from_ref(name)].concat();
                    let named = group.template()?.renamed(&start);
                    let found = named.resolve(&path[depth + 1..])?.into_owned();
                    return Some(Cow::Owned(found));
                }
            };
        }
        Some(Cow::Borrowed(group))
    }

    /// The largest groups below this one whose options all come from the
    /// configuration's own modules, in path order.
    pub fn own_module_groups(&self) -> Vec<&Group> {
        if self.option_count() > 0 && self.all_from_own_modules() {
            return vec![self];
        }
        self.children
            .values()
            .flat_map(Group::own_module_groups)
            .collect()
    }

    fn all_from_own_modules(&self) -> bool {
        self.option
            .as_ref()
            .is_none_or(OptionInfo::is_from_own_modules)
            && self.children.values().all(Group::all_from_own_modules)
    }

    /// How each part of `path` is shown: as a label, or as written when it is
    /// the name of an entry (`users.users.chris`), which a label would change.
    pub fn shown_names(&self, path: &[String]) -> Vec<String> {
        let mut group = Some(self);
        path.iter()
            .map(|name| {
                let child = group.and_then(|group| group.children.get(name));
                let template = group.and_then(Group::template);
                group = child.or(template);
                match (child, template) {
                    (None, Some(_)) => name.clone(),
                    _ => plain_label(name),
                }
            })
            .collect()
    }

    /// The child that stands for every named entry, such as `<name>`.
    pub fn template(&self) -> Option<&Group> {
        self.children
            .iter()
            .find(|(name, _)| is_template_name(name))
            .map(|(_, child)| child)
    }

    /// A copy whose paths start with `start` instead of this group's path.
    fn renamed(&self, start: &[String]) -> Group {
        let rename = |path: &[String]| [start, &path[start.len()..]].concat();
        Group {
            path: rename(&self.path),
            option: self.option.clone().map(|option| OptionInfo {
                path: rename(&option.path),
                ..option
            }),
            children: self
                .children
                .iter()
                .map(|(name, child)| (name.clone(), child.renamed(start)))
                .collect(),
        }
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

/// `<name>`: a part of an option path that stands for any name.
pub fn is_template_name(name: &str) -> bool {
    name.starts_with('<') && name.ends_with('>')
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
        let openssh = root.resolve(&path(&["services", "openssh"])).unwrap();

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
            .resolve(&path(&["services", "openssh", "enable"]))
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
            .resolve(&path(&["services", "openssh", "ports"]))
            .and_then(|group| group.option.clone())
            .unwrap();

        assert_eq!(ports.declared_in, ["<nixpkgs/sshd.nix>"]);
        assert_eq!(ports.default, None);
    }

    #[test]
    fn a_node_can_be_an_option_and_a_group() {
        let root = parse(SAMPLE).unwrap();
        let users = root.resolve(&path(&["users"])).unwrap();
        let accounts = users.subgroups().next().unwrap();

        assert_eq!(accounts.path, path(&["users", "users"]));
        assert!(accounts.option.is_some());
        assert_eq!(users.leaf_options().count(), 0);
        assert_eq!(users.option_count(), 2);
    }

    #[test]
    fn resolves_a_named_entry_through_its_template() {
        let root = parse(SAMPLE).unwrap();
        let chris = root.resolve(&path(&["users", "users", "chris"])).unwrap();
        let shell = chris.leaf_options().next().unwrap();

        assert_eq!(chris.path, path(&["users", "users", "chris"]));
        assert_eq!(shell.path, path(&["users", "users", "chris", "shell"]));
        assert!(matches!(
            root.resolve(&path(&["services", "openssh"])),
            Some(Cow::Borrowed(_))
        ));
        assert!(root.resolve(&path(&["services", "nothing"])).is_none());

        assert_eq!(
            root.shown_names(&path(&["users", "users", "chris", "shell"])),
            ["Users", "Users", "chris", "Shell"]
        );

        let accounts = root.resolve(&path(&["users", "users"])).unwrap();
        let from_accounts = accounts.resolve(&path(&["chris", "shell"])).unwrap();
        assert_eq!(
            from_accounts.option.as_ref().unwrap().path,
            path(&["users", "users", "chris", "shell"])
        );
    }

    #[test]
    fn finds_the_groups_of_own_modules() {
        let own = r#"{
            "my.backups.enable": {
                "loc": ["my", "backups", "enable"],
                "declarations": ["/nix/store/abc-source/modules/backups.nix"]
            },
            "services.myapp.enable": {
                "loc": ["services", "myapp", "enable"],
                "declarations": ["/nix/store/abc-source/modules/myapp.nix"]
            },
            "services.openssh.enable": {
                "loc": ["services", "openssh", "enable"],
                "declarations": ["nixos/modules/services/networking/ssh/sshd.nix"]
            }
        }"#;
        let root = parse(own).unwrap();
        let paths: Vec<_> = root
            .own_module_groups()
            .into_iter()
            .map(|group| group.path.join("."))
            .collect();

        assert_eq!(paths, ["my", "services.myapp"]);
        assert!(parse(SAMPLE).unwrap().own_module_groups().is_empty());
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
        let services = root.resolve(&path(&["services"])).unwrap();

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
            root.resolve(&path(&["services", "openssh", "enable"]))
                .is_some()
        );
    }
}
