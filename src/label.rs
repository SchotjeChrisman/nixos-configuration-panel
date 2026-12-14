//! Plain-language text made from option names and descriptions.

/// Rewrites an option or group name into a label: `openFirewall` becomes
/// "Open firewall". Names that are not identifiers (`<name>`, `*`) stay as
/// they are.
pub fn plain_label(name: &str) -> String {
    let words = split_into_words(name);
    if words.is_empty() {
        return name.to_string();
    }
    let mut label = String::new();
    for (position, word) in words.iter().enumerate() {
        if position > 0 {
            label.push(' ');
        }
        if is_acronym(word) {
            label.push_str(word);
        } else if position == 0 {
            label.push_str(&capitalised(word));
        } else {
            label.push_str(&word.to_lowercase());
        }
    }
    label
}

/// Orders names the way their labels read, ignoring case: `SystemdJournal2Gelf`
/// sorts under S, not ahead of every lower-case name.
pub fn by_label(left: &str, right: &str) -> std::cmp::Ordering {
    plain_label(left)
        .to_lowercase()
        .cmp(&plain_label(right).to_lowercase())
}

/// The labels of a path joined for display: "Services › Openssh".
pub const BREADCRUMB_SEPARATOR: &str = " › ";

pub fn breadcrumb(path: &[String]) -> String {
    path.iter()
        .map(|name| plain_label(name))
        .collect::<Vec<_>>()
        .join(BREADCRUMB_SEPARATOR)
}

fn split_into_words(name: &str) -> Vec<String> {
    let is_identifier = name
        .chars()
        .all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '_');
    if !is_identifier {
        return Vec::new();
    }
    let letters: Vec<char> = name.chars().collect();
    let mut words = Vec::new();
    let mut word = String::new();
    for (index, &letter) in letters.iter().enumerate() {
        if letter == '-' || letter == '_' {
            words.push(std::mem::take(&mut word));
            continue;
        }
        if starts_new_word(&letters, index) {
            words.push(std::mem::take(&mut word));
        }
        word.push(letter);
    }
    words.push(word);
    words.retain(|word| !word.is_empty());
    words
}

/// A capital starts a word after a lower-case letter or digit (`openFirewall`)
/// and where an acronym ends (`TCPPorts` splits before `Ports`).
fn starts_new_word(letters: &[char], index: usize) -> bool {
    if index == 0 || !letters[index].is_ascii_uppercase() {
        return false;
    }
    let previous = letters[index - 1];
    let is_after_lower_case = previous.is_ascii_lowercase() || previous.is_ascii_digit();
    let ends_an_acronym = previous.is_ascii_uppercase()
        && letters
            .get(index + 1)
            .is_some_and(|next| next.is_ascii_lowercase());
    is_after_lower_case || ends_an_acronym
}

fn is_acronym(word: &str) -> bool {
    word.len() > 1
        && word.chars().any(|c| c.is_ascii_uppercase())
        && !word.chars().any(|c| c.is_ascii_lowercase())
}

fn capitalised(word: &str) -> String {
    let mut letters = word.chars();
    match letters.next() {
        Some(first) => first.to_uppercase().chain(letters).collect(),
        None => String::new(),
    }
}

/// The first sentence of a description, as plain text on one line.
pub fn first_sentence(description: &str) -> String {
    let text = plain_text(description);
    let paragraph = text.split("\n\n").next().unwrap_or_default();
    let line = paragraph.split_whitespace().collect::<Vec<_>>().join(" ");
    match end_of_first_sentence(&line) {
        Some(end) => line[..end].to_string(),
        None => line,
    }
}

/// A full stop ends the sentence when a capital follows it, so "e.g. the"
/// and "version 2.4 of" do not.
fn end_of_first_sentence(line: &str) -> Option<usize> {
    line.match_indices(". ").find_map(|(index, _)| {
        let starts_a_sentence = line[index + 2..]
            .chars()
            .next()
            .is_some_and(|next| next.is_uppercase());
        starts_a_sentence.then_some(index + 1)
    })
}

/// Strips the markup NixOS descriptions use: roles such as `{option}`,
/// backticks, and the target of `[text](target)` links. Paragraphs stay.
pub fn plain_text(markdown: &str) -> String {
    let without_roles = remove_roles(markdown);
    let without_links = remove_link_targets(&without_roles);
    without_links.replace('`', "").trim().to_string()
}

/// `{option}`services.foo`` reads as "services.foo".
fn remove_roles(markdown: &str) -> String {
    let mut text = String::with_capacity(markdown.len());
    let mut rest = markdown;
    while let Some(start) = rest.find('{') {
        let after_brace = &rest[start + 1..];
        let role_length = after_brace
            .find(|c: char| !c.is_ascii_alphabetic())
            .unwrap_or(after_brace.len());
        let is_role = role_length > 0 && after_brace[role_length..].starts_with("}`");
        if is_role {
            text.push_str(&rest[..start]);
            rest = &after_brace[role_length + 1..];
        } else {
            text.push_str(&rest[..=start]);
            rest = after_brace;
        }
    }
    text.push_str(rest);
    text
}

/// `[the manual](https://example.org)` reads as "the manual".
fn remove_link_targets(markdown: &str) -> String {
    let mut text = String::with_capacity(markdown.len());
    let mut rest = markdown;
    while let Some(start) = rest.find('[') {
        let link = &rest[start..];
        let Some((label, after_target)) = split_link(link) else {
            text.push_str(&rest[..=start]);
            rest = &rest[start + 1..];
            continue;
        };
        text.push_str(&rest[..start]);
        text.push_str(label);
        rest = after_target;
    }
    text.push_str(rest);
    text
}

/// Splits text starting with `[label](target)` into the label and what
/// follows the link.
fn split_link(link: &str) -> Option<(&str, &str)> {
    let label_end = link.find(']')?;
    let after_label = &link[label_end + 1..];
    if !after_label.starts_with('(') {
        return None;
    }
    let target_end = after_label.find(')')?;
    Some((&link[1..label_end], &after_label[target_end + 1..]))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rewrites_names_into_labels() {
        let cases = [
            ("openFirewall", "Open firewall"),
            ("fileSystems", "File systems"),
            ("openssh", "Openssh"),
            ("allowedTCPPorts", "Allowed TCP ports"),
            ("enableSSHSupport", "Enable SSH support"),
            ("i18n", "I18n"),
            ("nix-ld", "Nix ld"),
            ("extra_config", "Extra config"),
            ("PermitRootLogin", "Permit root login"),
            ("ipv6", "Ipv6"),
            ("X11Forwarding", "X11 forwarding"),
        ];
        for (name, label) in cases {
            assert_eq!(plain_label(name), label, "for {name}");
        }
    }

    #[test]
    fn keeps_names_that_are_not_identifiers() {
        assert_eq!(plain_label("<name>"), "<name>");
        assert_eq!(plain_label("*"), "*");
        assert_eq!(plain_label(""), "");
    }

    #[test]
    fn orders_names_by_their_labels() {
        let mut names = ["zfs", "SystemdJournal2Gelf", "acpid", "openFirewall"];
        names.sort_by(|left, right| by_label(left, right));

        assert_eq!(
            names,
            ["acpid", "openFirewall", "SystemdJournal2Gelf", "zfs"]
        );
    }

    #[test]
    fn joins_a_path_into_a_breadcrumb() {
        let path = ["services".to_string(), "openssh".to_string()];
        assert_eq!(breadcrumb(&path), "Services › Openssh");
    }

    #[test]
    fn takes_the_first_sentence() {
        let cases = [
            (
                "Whether to enable sshd. It listens on port 22.",
                "Whether to enable sshd.",
            ),
            (
                "One line without a full stop",
                "One line without a full stop",
            ),
            (
                "Spread over\ntwo lines. Then more.",
                "Spread over two lines.",
            ),
            (
                "Formats, e.g. the JSON one. Second.",
                "Formats, e.g. the JSON one.",
            ),
            (
                "Needs version 2.4 or newer.\n\nSecond paragraph.",
                "Needs version 2.4 or newer.",
            ),
            ("", ""),
        ];
        for (description, sentence) in cases {
            assert_eq!(first_sentence(description), sentence, "for {description:?}");
        }
    }

    #[test]
    fn strips_description_markup() {
        let cases = [
            (
                "See {option}`services.openssh.enable`.",
                "See services.openssh.enable.",
            ),
            ("Run {command}`sshd -t` first.", "Run sshd -t first."),
            (
                "Read [the manual](https://example.org/a) now.",
                "Read the manual now.",
            ),
            (
                "A set like `{ a = 1; }` here.",
                "A set like { a = 1; } here.",
            ),
            ("An index [0] stays.", "An index [0] stays."),
            (
                "Unclosed [bracket and {brace",
                "Unclosed [bracket and {brace",
            ),
        ];
        for (markdown, text) in cases {
            assert_eq!(plain_text(markdown), text, "for {markdown:?}");
        }
    }
}
