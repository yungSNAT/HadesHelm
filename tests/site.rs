// Copyright 2026 Ryan Duguid
// SPDX-License-Identifier: AGPL-3.0-or-later
// Additional terms under AGPL-3.0 section 7(b): see NOTICE.

use std::path::Path;

use hadeshelm::core::register::parse_register;
use hadeshelm::io;

/// A text file of the repository, by its path from the root, with LF line endings.
fn read(path: &str) -> String {
    let path = Path::new(env!("CARGO_MANIFEST_DIR")).join(path);
    std::fs::read_to_string(&path)
        .unwrap_or_else(|e| panic!("read {}: {e}", path.display()))
        .replace("\r\n", "\n")
}

// The site states how many current entries the register holds, so adding or retiring one
// must update it.
#[test]
fn the_site_states_the_register_size() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR"));
    let files = io::register::load(&root.join("registry/au")).expect("read register");
    let html = read("site/index.html");
    let register = parse_register(&files).expect("parse register");
    let current = register.entries.values().filter(|e| e.obsolete.is_none());
    let stated = format!(
        "<strong id=\"register-entries\">{}</strong>",
        current.count()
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
        let head = svg.split('>').next().expect("opening tag");
        let size = |side: &str| {
            let (_, rest) = head.split_once(&format!(" {side}=\"")).expect("a size");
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

// A long command, letter line or word wraps, so none is cut off or widens a phone's page.
#[test]
fn commands_and_letters_wrap() {
    let css = read("site/style.css");
    assert!(rule(&css, "pre").contains("white-space: pre-wrap;"));
    assert!(rule(&css, "pre").contains("overflow-x: auto;"));
    assert!(rule(&css, "body").contains("overflow-wrap: break-word;"));
    assert!(rule(&css, ".flag").contains("white-space: nowrap;"));
    assert!(read("site/index.html").contains("<span class=\"flag\">--locked</span>"));
    let demo = read("site/demo.html");
    assert_eq!(demo.matches("<td><code class=\"flag\">HH-").count(), 3);
}

// A phone stacks each row's cells, so the stylesheet repeats the column names. A row the
// search hides must stay hidden there.
#[test]
fn a_phone_names_each_stacked_cell_by_its_column() {
    let css = read("site/style.css");
    for (table, page) in [("register", "register.html"), ("tracker", "demo.html")] {
        let html = read(&format!("site/{page}"));
        assert!(html.contains(&format!("<table id=\"{table}\">")));
        let columns: Vec<&str> = html
            .split("<th scope=\"col\">")
            .skip(1)
            .filter_map(|rest| rest.split("</th>").next())
            .collect();
        for (i, column) in columns.iter().enumerate().skip(1) {
            let cell = format!("  #{table} td:nth-child({})::before", i + 1);
            let label = format!("content: \"{column}: \";");
            assert!(rule(&css, &cell).contains(&label), "{cell} needs {label}");
        }
        let extra = format!("#{table} td:nth-child({})", columns.len() + 1);
        assert!(!css.contains(&extra), "{table} has no such column: {extra}");
    }
    let (_, phone) = css
        .split_once("@media (max-width: 44em) {")
        .expect("phone media query");
    assert!(phone.contains("  #register tr:not([hidden]),\n"));
    assert!(phone.contains("  #tracker tr:not([hidden]),\n"));
}

// A search that matches nothing shows its message without an empty table under it.
#[test]
fn a_search_with_no_match_hides_the_table() {
    let css = read("site/style.css");
    let empty = rule(&css, ".table-wrap:not(:has(tbody tr:not([hidden])))");
    assert!(empty.contains("display: none;"));
    assert!(read("site/register.html").contains("<div class=\"table-wrap\""));
}

// The page is black, so the browser's own controls and scroll bars must be its dark ones.
#[test]
fn the_browser_draws_its_controls_for_a_dark_page() {
    assert!(rule(&read("site/style.css"), ":root").contains("color-scheme: dark;"));
}

const PAGES: [&str; 3] = ["index.html", "demo.html", "register.html"];

#[test]
fn each_page_opens_with_a_link_to_its_main_content() {
    for page in PAGES {
        let html = read(&format!("site/{page}"));
        assert!(
            html.contains("<body>\n<a class=\"button skip\" href=\"#main\">"),
            "{page}"
        );
        assert!(
            html.contains("\n<main id=\"main\" tabindex=\"-1\">\n"),
            "{page}"
        );
    }
    let css = read("site/style.css");
    assert!(rule(&css, ".skip:not(:focus)").contains("transform: translateY(-200%);"));
}

/// Whether the Pages workflow copies `name` to the site it publishes.
fn is_published(name: &str) -> bool {
    let workflow = read(".github/workflows/pages.yml");
    let copy = workflow
        .lines()
        .find(|line| line.trim_start().starts_with("cp site/index.html "))
        .expect("the workflow copies the site");
    copy.split_whitespace()
        .any(|path| path.ends_with(&format!("/{name}")))
}

// A file a page uses but the workflow does not copy would be missing from the site.
#[test]
fn the_workflow_publishes_each_file_the_pages_use() {
    for page in PAGES {
        let html = read(&format!("site/{page}"));
        assert!(html.contains("<link rel=\"icon\" href=\"icon.svg\" type=\"image/svg+xml\">"));
        for attribute in [" href=\"", " src=\"", " srcset=\""] {
            for rest in html.split(attribute).skip(1) {
                let link = rest.split('"').next().expect("a link ends");
                if link.starts_with("https://") || link.starts_with('#') || link == "./" {
                    continue;
                }
                assert!(
                    is_published(link),
                    "{page} uses {link}, which is not published"
                );
            }
        }
    }
}

// A shared link shows this picture. Services want a full address and 1,200 by 630 pixels.
#[test]
fn each_page_names_the_published_social_picture() {
    for page in PAGES {
        let html = read(&format!("site/{page}"));
        let image = concat!(
            "<meta property=\"og:image\" ",
            "content=\"https://yungsnat.github.io/HadesHelm/social.png\">"
        );
        assert!(html.contains(image), "{page}");
        assert!(
            html.contains("<meta property=\"og:image:width\" content=\"1200\">"),
            "{page}"
        );
        assert!(
            html.contains("<meta property=\"og:image:height\" content=\"630\">"),
            "{page}"
        );
        let address = if page == "index.html" { "" } else { page };
        let url = format!(
            "property=\"og:url\" content=\"https://yungsnat.github.io/HadesHelm/{address}\""
        );
        assert!(html.contains(&url), "{page}");
    }
    assert!(is_published("social.png"));
    let path = Path::new(env!("CARGO_MANIFEST_DIR")).join("site/social.png");
    let png = std::fs::read(path).expect("read the picture");
    assert!(png.len() >= 24);
    assert_eq!(&png[..8], b"\x89PNG\r\n\x1a\n");
    assert_eq!(&png[12..16], b"IHDR");
    assert_eq!(&png[16..24], &[0, 0, 0x04, 0xb0, 0, 0, 0x02, 0x76]);
}
