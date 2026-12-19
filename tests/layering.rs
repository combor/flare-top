//! Layer boundaries, checked by reading the source (docs/design.md, section 4.2).
//!
//! Each layer knows only the layers below it: `model` knows no terminal, HTTP or
//! NVML; `ui` knows no Flare, GPU, HTTP or NVML; one file each may touch NVML
//! and Flare's header status. Comments are ignored, so a doc comment may name a
//! forbidden crate. A directory that does not exist yet passes.

use std::{
    fs,
    path::{Path, PathBuf},
};

/// `(directory, forbidden text)`: no code under the directory may contain it.
const RULES: &[(&str, &[&str])] = &[
    (
        "src/model",
        &["ratatui", "crossterm", "ureq", "nvml_wrapper"],
    ),
    (
        "src/ui",
        &["ureq", "nvml_wrapper", "crate::flare", "crate::gpu"],
    ),
    ("src/flare", &["nvml_wrapper"]),
];

/// `(forbidden text, the one file allowed to contain it)`, checked over all of `src/`.
const ONLY_IN: &[(&str, &str)] = &[
    ("nvml_wrapper", "src/gpu/nvml.rs"),
    ("flare::status", "src/app/draw.rs"),
];

/// The NVML file reads and never writes: no setter calls and no mutable device.
const NVML_FILE: &str = "src/gpu/nvml.rs";
const NVML_WRITES: &[&str] = &[".set_", ".reset_", ".clear_", "mut Device"];

fn root() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
}

/// Every `.rs` file under `dir`, recursively; empty if `dir` does not exist.
fn rust_files(dir: &Path) -> Vec<PathBuf> {
    let mut files = Vec::new();
    let mut stack = vec![dir.to_path_buf()];
    while let Some(dir) = stack.pop() {
        let Ok(entries) = fs::read_dir(&dir) else {
            continue;
        };
        for entry in entries {
            let path = entry.expect("a readable directory entry").path();
            if path.is_dir() {
                stack.push(path);
            } else if path.extension().is_some_and(|e| e == "rs") {
                files.push(path);
            }
        }
    }
    files.sort();
    files
}

/// `(line number, code)` for each line, with `//` comments removed.
fn code_lines(path: &Path) -> Vec<(usize, String)> {
    let source = fs::read_to_string(path).expect("a readable source file");
    source
        .lines()
        .enumerate()
        .map(|(i, line)| (i + 1, line.split("//").next().unwrap_or("").to_owned()))
        .collect()
}

fn relative(path: &Path) -> String {
    path.strip_prefix(root())
        .unwrap_or(path)
        .display()
        .to_string()
}

fn find(files: &[PathBuf], needle: &str) -> Vec<String> {
    let mut hits = Vec::new();
    for file in files {
        for (line, code) in code_lines(file) {
            if code.contains(needle) {
                hits.push(format!("{}:{line}: {}", relative(file), code.trim()));
            }
        }
    }
    hits
}

#[test]
fn layers_import_only_what_they_may() {
    let mut violations = Vec::new();
    for (dir, forbidden) in RULES {
        let files = rust_files(&root().join(dir));
        for needle in *forbidden {
            for hit in find(&files, needle) {
                violations.push(format!("{dir} must not use {needle}: {hit}"));
            }
        }
    }
    assert!(
        violations.is_empty(),
        "layering violations:\n{}",
        violations.join("\n")
    );
}

#[test]
fn single_file_imports() {
    let files = rust_files(&root().join("src"));
    let mut violations = Vec::new();
    for (needle, allowed) in ONLY_IN {
        let others: Vec<PathBuf> = files
            .iter()
            .filter(|f| relative(f) != *allowed)
            .cloned()
            .collect();
        for hit in find(&others, needle) {
            violations.push(format!("only {allowed} may use {needle}: {hit}"));
        }
    }
    assert!(
        violations.is_empty(),
        "layering violations:\n{}",
        violations.join("\n")
    );
}

#[test]
fn nvml_is_read_only() {
    let path = root().join(NVML_FILE);
    if !path.exists() {
        return;
    }
    let files = [path];
    let hits: Vec<String> = NVML_WRITES
        .iter()
        .flat_map(|needle| find(&files, needle))
        .collect();
    assert!(
        hits.is_empty(),
        "{NVML_FILE} must not change a GPU:\n{}",
        hits.join("\n")
    );
}

#[test]
fn the_rules_catch_a_violation() {
    let dir = PathBuf::from(env!("CARGO_TARGET_TMPDIR")).join("layering-self-test");
    fs::create_dir_all(&dir).expect("a temporary directory");
    let file = dir.join("bad.rs");
    fs::write(&file, "// ureq in a comment is fine\nuse ureq::Agent;\n").expect("a temporary file");
    let hits = find(&rust_files(&dir), "ureq");
    fs::remove_dir_all(&dir).expect("the temporary directory is removed");
    assert_eq!(hits.len(), 1, "{hits:?}");
    assert!(hits[0].ends_with(":2: use ureq::Agent;"), "{hits:?}");
}
