//! Project file walk and Pass 1 over it, shared by the CLIs.

use std::collections::HashSet;
use std::fs;
use std::path::{Path, PathBuf};

use anyhow::Result;
use models::ir::{language::Language, syntax::FileRecord};

use super::dispatch_syntactic;
use crate::language_rules::rules;

/// Every file below `dir`, skipping `.git`, `target` and third-party code, sorted so the
/// order does not depend on the filesystem.
pub fn collect_files(dir: &Path) -> Result<Vec<PathBuf>> {
    let mut out = walk(dir)?;
    out.sort();
    let skipped = third_party(&out, &|path| fs::read_to_string(path).ok());
    out.retain(|path| !skipped.contains(path));
    Ok(out)
}

/// The files among `paths` that the rules of their language call third-party code.
pub fn third_party(paths: &[PathBuf], read: &dyn Fn(&Path) -> Option<String>) -> HashSet<PathBuf> {
    let languages = Language::ALL.into_iter();
    languages
        .flat_map(|language| rules(language).third_party(paths, read))
        .collect()
}

fn walk(dir: &Path) -> Result<Vec<PathBuf>> {
    let mut out = Vec::new();
    if dir.is_dir() {
        for entry in fs::read_dir(dir)? {
            let entry = entry?;
            let path = entry.path();
            if matches!(entry.file_name().to_str(), Some(".git" | "target")) {
                continue;
            }
            if path.is_dir() {
                out.extend(walk(&path)?);
            } else {
                out.push(path);
            }
        }
    }
    Ok(out)
}

/// Pass 1 on each path; unreadable files are skipped with a warning.
pub fn collect_syntactic_records(
    paths: Vec<PathBuf>,
    report_progress: bool,
) -> Result<Vec<FileRecord>> {
    let total = paths.len();
    if report_progress {
        println!("Total files found: {total}");
    }
    let mut records = Vec::new();
    for (i, path) in paths.iter().enumerate() {
        let code = match fs::read_to_string(path) {
            Ok(content) => content,
            Err(e) => {
                eprintln!(
                    "Skipping file {:?}: {e}",
                    path.file_name().unwrap_or_default()
                );
                continue;
            }
        };
        if report_progress {
            println!(
                "Extracting ({}/{total}): {:?}",
                i + 1,
                path.file_name().unwrap_or_default()
            );
        }
        // A failing file is skipped with a warning, not fatal (#70).
        match dispatch_syntactic(&code, path.to_str().unwrap_or_default()) {
            Ok(Some(record)) => records.push(record),
            Ok(None) => {}
            Err(e) => eprintln!(
                "Skipping file {:?}: {e}",
                path.file_name().unwrap_or_default()
            ),
        }
    }
    Ok(records)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn files_sorted_and_skips_git() {
        let dir = tempfile::tempdir().expect("tempdir");
        for f in ["b.py", "a/c.py", ".git/x", "target/y"] {
            let p = dir.path().join(f);
            fs::create_dir_all(p.parent().expect("parent")).expect("mkdir");
            fs::write(&p, "").expect("write");
        }
        let got: Vec<_> = collect_files(dir.path())
            .expect("walks")
            .into_iter()
            .map(|p| p.strip_prefix(dir.path()).expect("prefix").to_path_buf())
            .collect();
        assert_eq!(got, vec![PathBuf::from("a/c.py"), PathBuf::from("b.py")]);
    }

    #[test]
    fn asks_the_language_rules_for_third_party_code() {
        let dir = tempfile::tempdir().expect("tempdir");
        for (f, text) in [
            ("go.mod", "module github.com/acme/shop\n"),
            ("vendor/modules.txt", "# github.com/lib/mq v1.0.0\n"),
            ("vendor/github.com/lib/mq/mq.go", ""),
            ("vendor/github.com/lib/mq/mq.py", ""),
        ] {
            let p = dir.path().join(f);
            fs::create_dir_all(p.parent().expect("parent")).expect("mkdir");
            fs::write(&p, text).expect("write");
        }
        let got = collect_files(dir.path()).expect("walks");
        let sources = got.iter().filter(|p| p.to_string_lossy().contains("mq."));
        let names: Vec<_> = sources.filter_map(|p| p.file_name()).collect();
        assert_eq!(names, ["mq.py"]);
    }
}
