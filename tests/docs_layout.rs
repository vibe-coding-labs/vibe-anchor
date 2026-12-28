//! 文档组织约定守卫（`docs/README.md` 里的约定要有测试兜底，而不是靠自觉）：
//!
//! 1. `docs/` 根只允许 `README.md`，其余条目必须是约定的类别目录；
//! 2. 类别目录里的每篇文档名为 `YYYY-MM-DD-<lowercase-slug>.md`；
//! 3. 每篇文档在 `docs/README.md` 里有一行 `](<类别>/<文件名>)` 索引；
//! 4. 索引里的相对链接都能落到真实文件（防止改名后索引腐烂）。

use std::fs;
use std::path::{Path, PathBuf};

const CATEGORIES: [&str; 7] = [
    "plans", "audits", "design", "ops", "guides", "notes", "archive",
];

fn docs_dir() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("docs")
}

fn index_text() -> String {
    fs::read_to_string(docs_dir().join("README.md")).expect("docs/README.md 必须存在")
}

/// `YYYY-MM-DD-<lowercase-ascii-slug>.md`
fn is_dated_slug(name: &str) -> bool {
    let Some(stem) = name.strip_suffix(".md") else {
        return false;
    };
    let b = stem.as_bytes();
    if b.len() < 13 {
        return false;
    }
    let date_ok = b[..10].iter().enumerate().all(|(i, c)| match i {
        4 | 7 => *c == b'-',
        _ => c.is_ascii_digit(),
    });
    if !date_ok || b[10] != b'-' {
        return false;
    }
    let slug = &stem[11..];
    slug.chars()
        .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '-')
        && slug.chars().any(|c| c.is_ascii_alphanumeric())
}

#[test]
fn docs_root_holds_only_the_index_and_category_dirs() {
    let dir = docs_dir();
    assert!(dir.is_dir(), "docs/ 目录不存在");
    for entry in fs::read_dir(&dir).expect("读取 docs/ 失败") {
        let path = entry.expect("读取 docs/ 条目失败").path();
        let name = path.file_name().unwrap().to_string_lossy().to_string();
        if path.is_dir() {
            assert!(
                CATEGORIES.contains(&name.as_str()),
                "docs/{name}/ 不在约定的类别目录里（允许：{CATEGORIES:?}）"
            );
        } else {
            assert_eq!(
                name, "README.md",
                "docs/ 根只允许 README.md 索引，发现平铺文件 docs/{name}"
            );
        }
    }
}

#[test]
fn every_doc_is_dated_slug_and_indexed() {
    let dir = docs_dir();
    let index = index_text();
    let mut count = 0usize;
    for cat in CATEGORIES {
        let sub = dir.join(cat);
        if !sub.is_dir() {
            continue;
        }
        for entry in fs::read_dir(&sub).expect("读取类别目录失败") {
            let path = entry.expect("读取类别目录条目失败").path();
            if !path.is_file() {
                continue;
            }
            let name = path.file_name().unwrap().to_string_lossy().to_string();
            if name == ".gitkeep" {
                continue;
            }
            assert!(
                is_dated_slug(&name),
                "docs/{cat}/{name} 不符合 `YYYY-MM-DD-<slug>.md` 命名"
            );
            let rel = format!("{cat}/{name}");
            assert!(
                index.contains(&format!("]({rel})")),
                "docs/{cat}/{name} 没有在 docs/README.md 里补索引（应为 `]({rel})`）"
            );
            count += 1;
        }
    }
    assert!(count > 0, "docs/ 下没有任何长期文档");
}

#[test]
fn index_links_resolve_to_existing_files() {
    let dir = docs_dir();
    let index = index_text();
    let mut checked = 0usize;
    let mut rest = index.as_str();
    while let Some(pos) = rest.find("](") {
        rest = &rest[pos + 2..];
        let Some(end) = rest.find(')') else { break };
        let target = rest[..end].trim();
        rest = &rest[end..];
        if target.starts_with("http") || target.starts_with('#') || target.is_empty() {
            continue;
        }
        let path = dir.join(target);
        assert!(
            path.is_file(),
            "docs/README.md 索引链接 `{target}` 指向不存在的文件"
        );
        checked += 1;
    }
    assert!(checked > 0, "docs/README.md 没有任何文档链接");
}
