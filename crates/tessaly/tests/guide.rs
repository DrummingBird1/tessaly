//! Checks on the guide in `docs/guide` that its doc tests cannot make:
//! chapter 2 quotes `examples/first_game.rs` exactly, and every link
//! between the repository's files leads to a file that exists. The other
//! chapters' Rust examples run as doc tests of this crate.

use std::path::{Path, PathBuf};

fn repository() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../..")
}

fn guide() -> PathBuf {
    repository().join("docs/guide")
}

fn read(path: &Path) -> String {
    std::fs::read_to_string(path)
        .unwrap_or_else(|e| panic!("{}: {e}", path.display()))
        // A checkout on Windows may have CRLF line endings.
        .replace("\r\n", "\n")
}

/// The fenced code blocks of `markdown` in `language`.
fn code_blocks<'a>(markdown: &'a str, language: &str) -> Vec<&'a str> {
    let fence = format!("```{language}\n");
    let mut blocks = Vec::new();
    let mut rest = markdown;
    while let Some(start) = rest.find(&fence) {
        let body = &rest[start + fence.len()..];
        let end = body.find("```").expect("every code block is closed");
        blocks.push(&body[..end]);
        rest = &body[end + 3..];
    }
    blocks
}

#[test]
fn chapter_two_quotes_the_example_exactly() {
    let chapter = read(&guide().join("02-first-game.md"));
    let example = read(&Path::new(env!("CARGO_MANIFEST_DIR")).join("examples/first_game.rs"));
    let blocks = code_blocks(&chapter, "rust");
    assert!(blocks.len() >= 5, "chapter 2 quotes the example");
    for block in blocks {
        assert!(
            example.contains(block),
            "docs/guide/02-first-game.md quotes code that examples/first_game.rs no longer has:\n{block}"
        );
    }
}

#[test]
fn links_in_the_guide_lead_to_files() {
    let mut chapters = 0;
    for entry in std::fs::read_dir(guide()).expect("docs/guide exists") {
        let path = entry.expect("a directory entry").path();
        if path.extension().is_none_or(|ext| ext != "md") {
            continue;
        }
        chapters += 1;
        let text = read(&path);
        let mut rest = text.as_str();
        while let Some(start) = rest.find("](") {
            let link = &rest[start + 2..];
            let end = link.find(')').expect("every link is closed");
            let target = &link[..end];
            rest = &link[end..];
            if target.contains("://") || target.starts_with('#') {
                continue;
            }
            let file = target.split('#').next().unwrap_or(target);
            let resolved = path.parent().expect("a chapter's folder").join(file);
            assert!(
                resolved.exists(),
                "{} links to {target}, which does not exist",
                path.display()
            );
        }
    }
    assert!(
        chapters >= 14,
        "the index and 13 chapters: found {chapters}"
    );
}
