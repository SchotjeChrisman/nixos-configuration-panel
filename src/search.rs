//! Finding groups and options by what the user types.

use crate::label::plain_label;
use crate::options::Group;

#[derive(Debug, Default, PartialEq)]
pub struct SearchResults<'a> {
    pub groups: Vec<&'a Group>,
    pub options: Vec<&'a Group>,
}

/// Every word of the query has to occur in the path or in its labels, in any
/// case. The best matches come first; each list holds at most `limit` entries.
pub fn search<'a>(root: &'a Group, query: &str, limit: usize) -> SearchResults<'a> {
    let words: Vec<String> = query.split_whitespace().map(str::to_lowercase).collect();
    if words.is_empty() {
        return SearchResults::default();
    }
    let mut matches: Vec<(Rank, &Group)> = root
        .descendants()
        .into_iter()
        .filter(|group| !group.path.is_empty())
        .filter_map(|group| rank(group, &words).map(|rank| (rank, group)))
        .collect();
    matches.sort_by(|(left_rank, left), (right_rank, right)| {
        left_rank.cmp(right_rank).then(left.path.cmp(&right.path))
    });

    let mut results = SearchResults::default();
    for (_, group) in matches {
        let list = if group.children.is_empty() {
            &mut results.options
        } else {
            &mut results.groups
        };
        if list.len() < limit {
            list.push(group);
        }
    }
    results
}

/// Lower sorts first: a hit in the entry's own name beats one in its parents,
/// then the shorter path wins.
type Rank = (bool, usize);

fn rank(group: &Group, words: &[String]) -> Option<Rank> {
    let own_name = searchable(group.path.last()?);
    let whole_path = group
        .path
        .iter()
        .map(|name| searchable(name))
        .collect::<Vec<_>>()
        .join(" ");
    if !words.iter().all(|word| whole_path.contains(word)) {
        return None;
    }
    let is_only_in_parents = !words.iter().all(|word| own_name.contains(word));
    Some((is_only_in_parents, group.path.len()))
}

/// A name as written plus its label, so both "openFirewall" and "open
/// firewall" find it.
fn searchable(name: &str) -> String {
    format!("{} {}", name, plain_label(name)).to_lowercase()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::options::parse;

    const SAMPLE: &str = r#"{
        "networking.firewall.enable": {"loc": ["networking", "firewall", "enable"]},
        "networking.firewall.allowedTCPPorts": {"loc": ["networking", "firewall", "allowedTCPPorts"]},
        "services.openssh.openFirewall": {"loc": ["services", "openssh", "openFirewall"]},
        "services.openssh.enable": {"loc": ["services", "openssh", "enable"]}
    }"#;

    fn found(groups: &[&Group]) -> Vec<String> {
        groups.iter().map(|group| group.path.join(".")).collect()
    }

    #[test]
    fn finds_groups_and_options_apart() {
        let root = parse(SAMPLE).unwrap();
        let results = search(&root, "firewall", 10);

        assert_eq!(found(&results.groups), ["networking.firewall"]);
        assert_eq!(
            found(&results.options),
            [
                "services.openssh.openFirewall",
                "networking.firewall.allowedTCPPorts",
                "networking.firewall.enable"
            ]
        );
    }

    #[test]
    fn matches_labels_and_ignores_case() {
        let root = parse(SAMPLE).unwrap();

        assert_eq!(
            found(&search(&root, "Open Firewall", 10).options),
            ["services.openssh.openFirewall"]
        );
        assert_eq!(
            found(&search(&root, "tcp ports", 10).options),
            ["networking.firewall.allowedTCPPorts"]
        );
    }

    #[test]
    fn needs_every_word() {
        let root = parse(SAMPLE).unwrap();
        let results = search(&root, "openssh enable", 10);

        assert_eq!(found(&results.options), ["services.openssh.enable"]);
        assert!(results.groups.is_empty());
    }

    #[test]
    fn caps_each_list() {
        let root = parse(SAMPLE).unwrap();

        assert_eq!(search(&root, "firewall", 1).options.len(), 1);
    }

    #[test]
    fn an_empty_query_finds_nothing() {
        let root = parse(SAMPLE).unwrap();

        assert_eq!(search(&root, "  ", 10), SearchResults::default());
    }
}
