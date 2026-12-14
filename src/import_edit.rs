//! "Add it for me": puts the panel's module into the `imports` of the
//! configuration.nix at the top of the folder, leaving every other byte of the
//! file as it was. Files of another shape are left to the user.

use std::io::Write;
use std::path::Path;

use rnix::ast::{self, HasEntry};

use crate::nix_text;

const FILE_NAME: &str = "configuration.nix";

#[derive(Debug, PartialEq)]
pub enum Added {
    /// The file's new text.
    Text(String),
    /// The list already holds the import.
    AlreadyThere,
}

/// Adds `import` to the configuration.nix in `folder` and writes the file.
pub fn add_to_configuration(folder: &Path, import: &str) -> Result<Added, String> {
    let path = folder.join(FILE_NAME);
    let metadata = std::fs::symlink_metadata(&path)
        .map_err(|error| format!("{FILE_NAME} could not be read: {error}"))?;
    if !metadata.file_type().is_file() {
        return Err(format!(
            "{FILE_NAME} is a link or not a plain file, which the panel does not replace."
        ));
    }
    let text = std::fs::read_to_string(&path)
        .map_err(|error| format!("{FILE_NAME} could not be read: {error}"))?;
    let added = add_import(&text, import)?;
    if let Added::Text(new_text) = &added {
        // rnix accepts a few things Nix does not; Nix has the last word.
        nix_text::parses(new_text)
            .map_err(|error| format!("{FILE_NAME} would not parse after the edit: {error}"))?;
        write_keeping_permissions(&path, new_text, metadata.permissions())
            .map_err(|error| format!("{FILE_NAME} could not be written: {error}"))?;
    }
    Ok(added)
}

/// Through a file beside it, so a half-written file never replaces a whole one.
fn write_keeping_permissions(
    path: &Path,
    text: &str,
    permissions: std::fs::Permissions,
) -> std::io::Result<()> {
    let mut unfinished = path.as_os_str().to_owned();
    unfinished.push(".new");
    // A file already there under that name may be a link elsewhere: never write through it.
    let mut file = std::fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(&unfinished)?;
    let written = file
        .write_all(text.as_bytes())
        .and_then(|()| file.set_permissions(permissions))
        .and_then(|()| std::fs::rename(&unfinished, path));
    if written.is_err() {
        let _ = std::fs::remove_file(&unfinished);
    }
    written
}

/// The text of a module with `import` added to its top-level `imports` list,
/// or to a new `imports` line when it has none.
pub fn add_import(text: &str, import: &str) -> Result<Added, String> {
    let set = module_attribute_set(text)?;
    let new_text = match imports_list(text, &set)? {
        None => add_imports_line(text, &set, import)?,
        Some(list) if lists(text, &list, import) => return Ok(Added::AlreadyThere),
        Some(list) => add_to_list(text, &list, import)?,
    };
    // The edit must leave a file that still parses and whose imports now hold the import.
    let edited = module_attribute_set(&new_text)?;
    match imports_list(&new_text, &edited)? {
        Some(list) if lists(&new_text, &list, import) => Ok(Added::Text(new_text)),
        _ => Err(format!("The panel could not add the line to {FILE_NAME}.")),
    }
}

/// The module's top-level `imports` list, if it has one; an error when
/// `imports` is set in another way the panel does not edit.
fn imports_list(text: &str, set: &ast::AttrSet) -> Result<Option<ast::List>, String> {
    let is_set_in_parts = set
        .attrpath_values()
        .any(|entry| names_inside_imports(text, &entry));
    let is_inherited = set
        .inherits()
        .any(|inherit| inherit.attrs().any(|name| is_named_imports(text, &name)));
    let times_set = set
        .attrpath_values()
        .filter(|entry| is_imports(text, entry))
        .count();
    if is_set_in_parts || is_inherited || times_set > 1 {
        return Err(format!(
            "{FILE_NAME} sets imports in a way the panel does not edit, such as inherit or \
             imports.something = ...;."
        ));
    }
    let Some(imports) = set.attrpath_values().find(|entry| is_imports(text, entry)) else {
        return Ok(None);
    };
    match imports.value() {
        Some(ast::Expr::List(list)) => Ok(Some(list)),
        _ => Err(format!(
            "The imports in {FILE_NAME} are not a plain list such as [ ./hardware.nix ]."
        )),
    }
}

fn lists(text: &str, list: &ast::List, import: &str) -> bool {
    list.items().any(|item| &text[range(&item)] == import)
}

/// The attribute set a module returns: `{ ... }` or `{ pkgs, ... }: { ... }`.
fn module_attribute_set(text: &str) -> Result<ast::AttrSet, String> {
    let parsed = rnix::Root::parse(text);
    if let Some(error) = parsed.errors().first() {
        return Err(format!("{FILE_NAME} does not parse: {error}"));
    }
    if has_spacing_nix_rejects(&parsed.tree()) {
        return Err(format!(
            "{FILE_NAME} does not parse: it holds a character that Nix does not read as a space."
        ));
    }
    let mut expression = parsed.tree().expr();
    while let Some(ast::Expr::Lambda(lambda)) = expression {
        expression = lambda.body();
    }
    match expression {
        Some(ast::Expr::AttrSet(set)) => Ok(set),
        _ => Err(format!(
            "{FILE_NAME} is not written as a module that returns {{ ... }} directly."
        )),
    }
}

/// rnix reads any Unicode space or a form feed as a space; Nix only these four.
fn has_spacing_nix_rejects(root: &rnix::Root) -> bool {
    syntax_tokens(root).any(|token| {
        token.kind() == rnix::SyntaxKind::TOKEN_WHITESPACE
            && token
                .text()
                .chars()
                .any(|character| !matches!(character, ' ' | '\t' | '\r' | '\n'))
    })
}

fn syntax_tokens<N: ast::AstNode>(node: &N) -> impl Iterator<Item = rnix::SyntaxToken> {
    node.syntax()
        .descendants_with_tokens()
        .filter_map(|element| element.into_token())
}

fn is_imports(text: &str, entry: &ast::AttrpathValue) -> bool {
    let names = attribute_names(entry);
    names.len() == 1 && is_named_imports(text, &names[0])
}

/// `imports.something = ...;`, which the panel does not merge a list into.
fn names_inside_imports(text: &str, entry: &ast::AttrpathValue) -> bool {
    let names = attribute_names(entry);
    names.len() > 1 && is_named_imports(text, &names[0])
}

fn attribute_names(entry: &ast::AttrpathValue) -> Vec<ast::Attr> {
    entry
        .attrpath()
        .map(|path| path.attrs().collect())
        .unwrap_or_default()
}

/// `imports` or `"imports"`.
fn is_named_imports(text: &str, name: &ast::Attr) -> bool {
    let written = &text[range(name)];
    written == "imports" || written == "\"imports\""
}

/// On a line of its own before `]` when the list spans lines, else before `]`.
fn add_to_list(text: &str, list: &ast::List, import: &str) -> Result<String, String> {
    let close = list
        .r_brack_token()
        .ok_or_else(|| format!("The imports list in {FILE_NAME} has no end."))?
        .text_range()
        .start();
    let close = usize::from(close);
    let start_of_close_line = line_start(text, close);
    let spans_lines = text[range(list)].contains('\n');
    if spans_lines && text[start_of_close_line..close].trim().is_empty() {
        let indentation = match list.items().last() {
            Some(last) => indentation_at(text, range(&last).start).to_string(),
            None => format!("{}  ", &text[start_of_close_line..close]),
        };
        return Ok(insert(
            text,
            start_of_close_line,
            &format!("{indentation}{import}{}", line_ending(text)),
        ));
    }
    let after_space = text[..close].ends_with(char::is_whitespace);
    let addition = if after_space {
        format!("{import} ")
    } else {
        format!(" {import} ")
    };
    Ok(insert(text, close, &addition))
}

/// Before the first entry, on a line of its own when the entries start on one.
fn add_imports_line(text: &str, set: &ast::AttrSet, import: &str) -> Result<String, String> {
    let line = format!("imports = [ {import} ];");
    let open = set
        .l_curly_token()
        .ok_or_else(|| format!("The module in {FILE_NAME} has no opening brace."))?
        .text_range()
        .end();
    let open = usize::from(open);
    if let Some(first) = set.entries().next() {
        let first_start = range(&first).start;
        let start_of_first_line = line_start(text, first_start);
        if start_of_first_line > open && text[start_of_first_line..first_start].trim().is_empty() {
            let indentation = &text[start_of_first_line..first_start];
            return Ok(insert(
                text,
                start_of_first_line,
                &format!("{indentation}{line}{}", line_ending(text)),
            ));
        }
    }
    Ok(insert(text, open, &format!(" {line}")))
}

fn range<N: ast::AstNode>(node: &N) -> std::ops::Range<usize> {
    let found = node.syntax().text_range();
    usize::from(found.start())..usize::from(found.end())
}

fn line_ending(text: &str) -> &'static str {
    if text.contains("\r\n") { "\r\n" } else { "\n" }
}

fn line_start(text: &str, position: usize) -> usize {
    text[..position]
        .rfind('\n')
        .map_or(0, |newline| newline + 1)
}

/// The spaces and tabs at the start of the line holding `position`.
fn indentation_at(text: &str, position: usize) -> &str {
    let start = line_start(text, position);
    let line = &text[start..];
    &line[..line.len() - line.trim_start_matches([' ', '\t']).len()]
}

fn insert(text: &str, position: usize, addition: &str) -> String {
    [&text[..position], addition, &text[position..]].concat()
}

#[cfg(test)]
mod tests {
    use super::*;

    const IMPORT: &str = "./nixos-configuration-panel/laptop.nix";

    fn added(text: &str) -> String {
        match add_import(text, IMPORT) {
            Ok(Added::Text(text)) => text,
            other => panic!("{other:?}"),
        }
    }

    fn folder_with_configuration(name: &str, text: &str) -> std::path::PathBuf {
        let folder =
            std::env::temp_dir().join(format!("import-edit-{}-{name}", std::process::id()));
        let _ = std::fs::remove_dir_all(&folder);
        std::fs::create_dir_all(&folder).unwrap();
        std::fs::write(folder.join(FILE_NAME), text).unwrap();
        folder
    }

    // These call the write itself: the package build's sandbox has no nix-instantiate.
    #[test]
    fn writes_the_file_and_keeps_its_mode() {
        use std::os::unix::fs::PermissionsExt;
        let folder = folder_with_configuration("writes", "old");
        let path = folder.join(FILE_NAME);

        write_keeping_permissions(&path, "new", std::fs::Permissions::from_mode(0o640)).unwrap();

        assert_eq!(std::fs::read_to_string(&path).unwrap(), "new");
        assert_eq!(
            std::fs::metadata(&path).unwrap().permissions().mode() & 0o777,
            0o640
        );
        assert!(!folder.join("configuration.nix.new").exists());
        std::fs::remove_dir_all(&folder).unwrap();
    }

    #[test]
    fn never_writes_through_a_link_in_the_way() {
        let folder = folder_with_configuration("in-the-way", "old");
        let path = folder.join(FILE_NAME);
        let outside = folder.join("outside.nix");
        std::fs::write(&outside, "outside").unwrap();
        std::os::unix::fs::symlink(&outside, folder.join("configuration.nix.new")).unwrap();

        let permissions = std::fs::metadata(&path).unwrap().permissions();
        assert!(write_keeping_permissions(&path, "new", permissions).is_err());
        assert_eq!(std::fs::read_to_string(&path).unwrap(), "old");
        assert_eq!(std::fs::read_to_string(&outside).unwrap(), "outside");

        std::fs::remove_file(&path).unwrap();
        std::os::unix::fs::symlink(&outside, &path).unwrap();
        assert!(add_to_configuration(&folder, IMPORT).is_err());
        assert_eq!(std::fs::read_to_string(&outside).unwrap(), "outside");
        std::fs::remove_dir_all(&folder).unwrap();
    }

    #[test]
    fn adds_a_line_to_a_list_spanning_lines() {
        let text = "{ pkgs, ... }:\n{\n  imports = [\n    ./hardware.nix # the disks\n  ];\n}\n";

        assert_eq!(
            added(text),
            "{ pkgs, ... }:\n{\n  imports = [\n    ./hardware.nix # the disks\n    \
             ./nixos-configuration-panel/laptop.nix\n  ];\n}\n"
        );
    }

    #[test]
    fn adds_to_a_list_on_one_line() {
        assert_eq!(
            added("{ ... }: { imports = [ ./a.nix ]; }"),
            "{ ... }: { imports = [ ./a.nix ./nixos-configuration-panel/laptop.nix ]; }"
        );
        assert_eq!(
            added("{ imports = []; }"),
            "{ imports = [ ./nixos-configuration-panel/laptop.nix ]; }"
        );
    }

    #[test]
    fn adds_an_imports_line_when_there_is_none() {
        assert_eq!(
            added("{ config, ... }:\n{\n  # Machine\n  networking.hostName = \"laptop\";\n}\n"),
            "{ config, ... }:\n{\n  # Machine\n  imports = [ ./nixos-configuration-panel/laptop.nix ];\n  \
             networking.hostName = \"laptop\";\n}\n"
        );
        assert_eq!(
            added("{ }"),
            "{ imports = [ ./nixos-configuration-panel/laptop.nix ]; }"
        );
    }

    #[test]
    fn leaves_a_list_that_has_the_import_alone() {
        let text = format!("{{ imports = [ {IMPORT} ]; }}");

        assert_eq!(add_import(&text, IMPORT), Ok(Added::AlreadyThere));
    }

    #[test]
    fn refuses_files_of_another_shape() {
        for text in [
            "{ imports = [ ./a.nix ] ++ extra; }",
            "import ./other.nix",
            "{ ... }: let x = 1; in { }",
            "{ imports = [ ./a.nix ; }",
            "{ imports = [\u{c}]; }",
            "{ imports = [\u{a0}]; }",
        ] {
            assert!(add_import(text, IMPORT).is_err(), "{text:?}");
        }
    }

    #[test]
    fn keeps_the_line_endings_of_the_file() {
        assert_eq!(
            added("{\r\n  imports = [\r\n    ./a.nix\r\n  ];\r\n}\r\n"),
            "{\r\n  imports = [\r\n    ./a.nix\r\n    ./nixos-configuration-panel/laptop.nix\r\n  ];\r\n}\r\n"
        );
    }

    #[test]
    fn treats_quoted_imports_as_imports_and_refuses_imports_in_parts() {
        assert_eq!(
            added("{ \"imports\" = [ ]; }"),
            "{ \"imports\" = [ ./nixos-configuration-panel/laptop.nix ]; }"
        );
        assert!(add_import("{ imports.x = 1; }", IMPORT).is_err());
        assert!(add_import("{ inherit ({}) imports; }", IMPORT).is_err());
        assert!(add_import("{ imports = [ ]; imports = [ ]; }", IMPORT).is_err());
    }

    #[test]
    fn counts_only_a_top_level_imports() {
        assert_eq!(
            added("{ config.imports = [ ]; }"),
            "{ imports = [ ./nixos-configuration-panel/laptop.nix ]; config.imports = [ ]; }"
        );
    }
}
