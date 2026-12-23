// Copyright 2026 Ryan Duguid
// SPDX-License-Identifier: AGPL-3.0-or-later
// Additional terms under AGPL-3.0 section 7(b): see NOTICE.

use std::path::Path;

use hadeshelm::io;

/// A text file of the repository, by its path from the root, with LF line endings.
fn read(path: &str) -> String {
    let path = Path::new(env!("CARGO_MANIFEST_DIR")).join(path);
    std::fs::read_to_string(&path)
        .unwrap_or_else(|e| panic!("read {}: {e}", path.display()))
        .replace("\r\n", "\n")
}

// The site states the register's size, so adding or removing an entry must update it.
#[test]
fn the_site_states_the_register_size() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR"));
    let files = io::register::load(&root.join("registry/au")).expect("read register");
    let html = read("site/index.html");
    let stated = format!(
        "<strong id=\"register-entries\">{}</strong>",
        files.entries.len()
    );
    assert!(
        html.contains(&stated),
        "site/index.html should contain {stated}"
    );
}

// Without its size, each banner pushes the page down when it loads.
#[test]
fn the_home_page_states_each_banner_size() {
    let html = read("site/index.html");
    for (tag, name) in [
        ("srcset=\"banner-phone.svg\"", "banner-phone.svg"),
        ("src=\"banner.svg\"", "banner.svg"),
    ] {
        let svg = read(&format!(".github/assets/{name}"));
        let size = |side: &str| {
            let (_, rest) = svg.split_once(&format!(" {side}=\"")).expect("a size");
            rest.split('"').next().expect("a size").to_owned()
        };
        let stated = format!(
            "{tag} width=\"{}\" height=\"{}\"",
            size("width"),
            size("height")
        );
        assert!(
            html.contains(&stated),
            "the home page should contain {stated}"
        );
    }
}

/// The declarations of the first rule in `css` that opens with `selector`.
fn rule<'a>(css: &'a str, selector: &str) -> &'a str {
    let (_, rest) = css
        .split_once(&format!("\n{selector} {{"))
        .unwrap_or_else(|| panic!("site/style.css should have a rule for {selector}"));
    rest.split('}').next().expect("a rule ends")
}

// A long command or letter line wraps, so none is cut off or widens a phone's page.
#[test]
fn commands_and_letters_wrap() {
    let css = read("site/style.css");
    assert!(rule(&css, "pre").contains("white-space: pre-wrap;"));
    assert!(rule(&css, "code").contains("overflow-wrap: break-word;"));
}
