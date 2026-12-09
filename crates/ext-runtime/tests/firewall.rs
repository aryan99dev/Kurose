//! Fails if a content-site hostname is hardcoded in Kurose source or manifests.
//!
//! The denylist below is a test fixture. It is not shipped configuration, and this
//! file is excluded from the scan.

use std::path::{Path, PathBuf};

/// Content/aggregator hostnames that must never be compiled into the app. This list
/// is intentionally test-only: user extensions live outside the repository.
const DENYLIST: &[&str] = &[
    "anikoto",
    "aniwatch",
    "gogoanime",
    "zoro.to",
    "9anime",
    "animixplay",
    "consumet",
    "mangadex.org",
    "manganato",
    "comick.fun",
    "kickassanime",
];

fn repo_root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .and_then(Path::parent)
        .expect("crate lives in <repo>/crates/ext-runtime")
        .to_path_buf()
}

fn collect(dir: &Path, out: &mut Vec<PathBuf>) {
    let Ok(entries) = std::fs::read_dir(dir) else {
        return;
    };
    for entry in entries.flatten() {
        let path = entry.path();
        let name = entry.file_name();
        let name = name.to_string_lossy();
        if name == "target" || name == ".git" || name == "tests" || name == ".tmp-reference" {
            continue;
        }
        if path.is_dir() {
            collect(&path, out);
        } else {
            let ext = path
                .extension()
                .and_then(|e| e.to_str())
                .unwrap_or_default();
            if matches!(ext, "rs" | "toml" | "json") {
                out.push(path);
            }
        }
    }
}

#[test]
fn no_content_sites_in_tracked_source() {
    let root = repo_root();
    let mut files = Vec::new();
    for dir in ["crates", "kurose"] {
        collect(&root.join(dir), &mut files);
    }
    assert!(
        !files.is_empty(),
        "scan found no source files under {root:?}"
    );

    let mut hits = Vec::new();
    for file in &files {
        let Ok(text) = std::fs::read_to_string(file) else {
            continue;
        };
        let lower = text.to_ascii_lowercase();
        for blocked in DENYLIST {
            if lower.contains(blocked) {
                hits.push(format!("{} contains {blocked:?}", file.display()));
            }
        }
    }
    assert!(
        hits.is_empty(),
        "DMCA firewall: content-site references in tracked source:\n{}",
        hits.join("\n")
    );
}

#[test]
fn binary_crate_has_no_site_manifest() {
    let root = repo_root();
    let mut files = Vec::new();
    collect(&root.join("kurose"), &mut files);
    for file in files {
        let text = std::fs::read_to_string(&file).unwrap_or_default();
        assert!(
            !text.contains("\"mirror_domains\"") && !text.contains("\"base_domain\""),
            "{} embeds an extension manifest",
            file.display()
        );
    }
}
