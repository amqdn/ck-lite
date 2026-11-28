use anyhow::Result;
use ignore::{WalkBuilder, overrides::OverrideBuilder};
use std::collections::HashSet;
use std::io::Read;
use std::path::{Component, Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};

const MAX_PROBE_ENTRIES: usize = 2_000;
const VCS_METADATA_DIRS: [&str; 3] = [".git", ".svn", ".hg"];

#[derive(Debug, Clone, Default)]
pub struct CollectedFiles {
    pub files: Vec<PathBuf>,
    pub skipped_hidden_files: Vec<PathBuf>,
    pub hidden_probe_truncated: bool,
    pub skipped_default_excluded_files: Vec<PathBuf>,
    pub default_exclude_probe_truncated: bool,
}

fn build_overrides(
    base_path: &Path,
    exclude_patterns: &[String],
) -> Result<ignore::overrides::Override> {
    let mut builder = OverrideBuilder::new(base_path);

    for pattern in exclude_patterns {
        if pattern.starts_with('!') {
            builder.add(pattern)?;
        } else {
            builder.add(&format!("!{pattern}"))?;
        }
    }

    Ok(builder.build()?)
}

pub fn is_text_file(path: &Path) -> bool {
    const BUFFER_SIZE: usize = 8192;

    match std::fs::File::open(path) {
        Ok(mut file) => {
            let mut buffer = vec![0; BUFFER_SIZE];
            match file.read(&mut buffer) {
                Ok(bytes_read) => {
                    if bytes_read == 0 {
                        return true;
                    }
                    !buffer[..bytes_read].contains(&0)
                }
                Err(_) => false,
            }
        }
        Err(_) => false,
    }
}

fn should_include_file(entry: &ignore::DirEntry) -> bool {
    let path = entry.path();
    entry.file_type().is_some_and(|ft| ft.is_file()) && is_text_file(path)
}

fn filter_and_collect_files(walker: ignore::Walk) -> Vec<PathBuf> {
    walker
        .filter_map(std::result::Result::ok)
        .filter(should_include_file)
        .map(|entry| entry.path().to_path_buf())
        .collect()
}

fn is_hidden_relative_to(entry_path: &Path, root: &Path) -> bool {
    let rel = entry_path.strip_prefix(root).unwrap_or(entry_path);
    rel.components().any(|component| match component {
        Component::Normal(name) => name.to_string_lossy().starts_with('.'),
        _ => false,
    })
}

fn is_default_excluded_relative_to(
    entry_path: &Path,
    is_dir: bool,
    root: &Path,
    default_overrides: &ignore::overrides::Override,
) -> bool {
    if default_overrides.matched(entry_path, is_dir).is_ignore() {
        return true;
    }

    let mut current = entry_path.parent();
    while let Some(dir) = current {
        if dir == root || !dir.starts_with(root) {
            break;
        }
        if default_overrides.matched(dir, true).is_ignore() {
            return true;
        }
        current = dir.parent();
    }

    false
}

#[cfg(windows)]
fn has_windows_hidden_attr(entry: &ignore::DirEntry) -> bool {
    use std::os::windows::fs::MetadataExt;
    const FILE_ATTRIBUTE_HIDDEN: u32 = 0x2;
    entry
        .metadata()
        .is_ok_and(|md| md.file_attributes() & FILE_ATTRIBUTE_HIDDEN != 0)
}

#[cfg(not(windows))]
fn has_windows_hidden_attr(_entry: &ignore::DirEntry) -> bool {
    false
}

fn configure_walker(
    path: &Path,
    options: &ck_core::FileCollectionOptions,
    include_default_excludes: bool,
    ignore_hidden: bool,
    exclude_vcs_metadata: bool,
) -> Result<WalkBuilder> {
    let gitignore_active = options.respect_gitignore && ck_core::has_gitignore(path);

    let mut all_patterns = Vec::new();
    if !gitignore_active {
        all_patterns.extend(ck_core::get_gitignore_fallback_patterns());
    }
    all_patterns.extend(options.exclude_patterns.iter().cloned());
    if include_default_excludes {
        all_patterns.extend(ck_core::get_default_exclude_patterns());
    } else if exclude_vcs_metadata {
        all_patterns.extend(VCS_METADATA_DIRS.iter().map(|s| (*s).to_string()));
    }

    let overrides = build_overrides(path, &all_patterns)?;

    let mut walker_builder = WalkBuilder::new(path);
    walker_builder
        .git_ignore(gitignore_active)
        .git_global(gitignore_active)
        .git_exclude(gitignore_active)
        .require_git(false)
        .hidden(ignore_hidden);

    if options.use_ckignore {
        walker_builder.add_custom_ignore_filename(".ckignore");
    }

    walker_builder.overrides(overrides);
    Ok(walker_builder)
}

pub fn collect_files(
    path: &Path,
    options: &ck_core::FileCollectionOptions,
) -> Result<Vec<PathBuf>> {
    if path.is_file() {
        return Ok(vec![path.to_path_buf()]);
    }

    let walker_builder = configure_walker(
        path,
        options,
        options.use_default_excludes,
        !options.show_hidden,
        false,
    )?;
    Ok(filter_and_collect_files(walker_builder.build()))
}

pub fn collect_files_detailed(
    path: &Path,
    options: &ck_core::FileCollectionOptions,
) -> Result<CollectedFiles> {
    collect_files_detailed_with_limit(path, options, MAX_PROBE_ENTRIES)
}

fn collect_files_detailed_with_limit(
    path: &Path,
    options: &ck_core::FileCollectionOptions,
    max_probe_entries: usize,
) -> Result<CollectedFiles> {
    if path.is_file() {
        return Ok(CollectedFiles {
            files: vec![path.to_path_buf()],
            ..Default::default()
        });
    }

    let files = collect_files(path, options)?;
    let probe_hidden = !options.show_hidden;
    let probe_default_excludes = options.use_default_excludes;

    if !probe_hidden && !probe_default_excludes {
        return Ok(CollectedFiles {
            files,
            ..Default::default()
        });
    }

    let visible_set: HashSet<&Path> = files.iter().map(PathBuf::as_path).collect();
    let hidden_entries = Arc::new(AtomicUsize::new(0));
    let hidden_truncated = Arc::new(AtomicBool::new(false));
    let default_exclude_entries = Arc::new(AtomicUsize::new(0));
    let default_exclude_truncated = Arc::new(AtomicBool::new(false));

    let default_patterns = if probe_default_excludes {
        ck_core::get_default_exclude_patterns()
    } else {
        Vec::new()
    };
    let default_overrides = Arc::new(build_overrides(path, &default_patterns)?);

    let hidden_entries_filter = Arc::clone(&hidden_entries);
    let hidden_truncated_filter = Arc::clone(&hidden_truncated);
    let default_exclude_entries_filter = Arc::clone(&default_exclude_entries);
    let default_exclude_truncated_filter = Arc::clone(&default_exclude_truncated);
    let default_overrides_filter = Arc::clone(&default_overrides);
    let root_owned = path.to_path_buf();

    let mut probe_builder = configure_walker(path, options, false, false, true)?;
    probe_builder.filter_entry(move |entry| {
        if entry.depth() == 0 {
            return true;
        }
        let is_dir = entry.file_type().is_some_and(|ft| ft.is_dir());
        let hidden = probe_hidden
            && (is_hidden_relative_to(entry.path(), &root_owned) || has_windows_hidden_attr(entry));
        let default_excluded = probe_default_excludes
            && is_default_excluded_relative_to(
                entry.path(),
                is_dir,
                &root_owned,
                &default_overrides_filter,
            );

        if !hidden && !default_excluded {
            return true;
        }

        let mut keep_for_hidden = false;
        if hidden {
            let seen = hidden_entries_filter.fetch_add(1, Ordering::Relaxed) + 1;
            if seen <= max_probe_entries {
                keep_for_hidden = true;
            } else {
                hidden_truncated_filter.store(true, Ordering::Relaxed);
            }
        }

        let mut keep_for_default_exclude = false;
        if default_excluded {
            let seen = default_exclude_entries_filter.fetch_add(1, Ordering::Relaxed) + 1;
            if seen <= max_probe_entries {
                keep_for_default_exclude = true;
            } else {
                default_exclude_truncated_filter.store(true, Ordering::Relaxed);
            }
        }

        keep_for_hidden || keep_for_default_exclude
    });

    let mut skipped_hidden_files = Vec::new();
    let mut skipped_default_excluded_files = Vec::new();
    let mut hidden_cap_hit = false;
    let mut default_exclude_cap_hit = false;

    for entry in probe_builder.build().flatten() {
        if entry.depth() == 0 {
            continue;
        }
        let entry_path = entry.path();
        if visible_set.contains(entry_path) {
            continue;
        }
        let is_dir = entry.file_type().is_some_and(|ft| ft.is_dir());
        let hidden = probe_hidden
            && (is_hidden_relative_to(entry_path, path) || has_windows_hidden_attr(&entry));
        let default_excluded = probe_default_excludes
            && is_default_excluded_relative_to(entry_path, is_dir, path, &default_overrides);

        if !hidden && !default_excluded {
            continue;
        }
        if !should_include_file(&entry) {
            continue;
        }

        if hidden {
            if skipped_hidden_files.len() < max_probe_entries {
                skipped_hidden_files.push(entry_path.to_path_buf());
            } else {
                hidden_cap_hit = true;
            }
        }
        if default_excluded {
            if skipped_default_excluded_files.len() < max_probe_entries {
                skipped_default_excluded_files.push(entry_path.to_path_buf());
            } else {
                default_exclude_cap_hit = true;
            }
        }
    }

    Ok(CollectedFiles {
        files,
        skipped_hidden_files,
        hidden_probe_truncated: hidden_truncated.load(Ordering::Relaxed) || hidden_cap_hit,
        skipped_default_excluded_files,
        default_exclude_probe_truncated: default_exclude_truncated.load(Ordering::Relaxed)
            || default_exclude_cap_hit,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs::{self, File};
    use std::io::Write;
    use tempfile::TempDir;

    #[test]
    fn test_is_text_file() {
        let temp_dir = TempDir::new().unwrap();
        let temp_path = temp_dir.path();

        let text_file = temp_path.join("test.txt");
        let mut file = File::create(&text_file).unwrap();
        file.write_all(b"Hello world\nThis is text content")
            .unwrap();
        assert!(is_text_file(&text_file));

        let binary_file = temp_path.join("test.bin");
        let mut file = File::create(&binary_file).unwrap();
        file.write_all(&[
            0x48, 0x65, 0x6C, 0x6C, 0x6F, 0x00, 0x57, 0x6F, 0x72, 0x6C, 0x64,
        ])
        .unwrap();
        assert!(!is_text_file(&binary_file));

        let empty_file = temp_path.join("empty.txt");
        File::create(&empty_file).unwrap();
        assert!(is_text_file(&empty_file));

        let nonexistent = temp_path.join("nonexistent.txt");
        assert!(!is_text_file(&nonexistent));
    }

    #[test]
    fn test_collect_files_single_file() {
        let temp_dir = TempDir::new().unwrap();
        let file_path = temp_dir.path().join("a.txt");
        fs::write(&file_path, "content").unwrap();

        let options = ck_core::FileCollectionOptions::default();
        let collected = collect_files(&file_path, &options).unwrap();
        assert_eq!(collected, vec![file_path]);
    }

    #[test]
    fn test_collect_files_directory() {
        let temp_dir = TempDir::new().unwrap();
        let file_a = temp_dir.path().join("a.txt");
        let file_b = temp_dir.path().join("b.rs");
        fs::write(&file_a, "alpha").unwrap();
        fs::write(&file_b, "beta").unwrap();

        let options = ck_core::FileCollectionOptions::default();
        let mut collected = collect_files(temp_dir.path(), &options).unwrap();
        collected.sort();

        let mut expected = vec![file_a, file_b];
        expected.sort();
        assert_eq!(collected, expected);
    }

    #[test]
    fn test_collect_files_uses_fallback_when_no_gitignore() {
        let temp_dir = TempDir::new().unwrap();
        let nm_dir = temp_dir.path().join("node_modules");
        fs::create_dir(&nm_dir).unwrap();
        fs::write(nm_dir.join("pkg.js"), "module.exports = 1;").unwrap();
        let src_file = temp_dir.path().join("main.rs");
        fs::write(&src_file, "fn main() {}").unwrap();

        let options = ck_core::FileCollectionOptions::default();
        let collected = collect_files(temp_dir.path(), &options).unwrap();
        assert_eq!(collected, vec![src_file]);
    }

    #[test]
    fn test_collect_files_uses_gitignore_when_present() {
        let temp_dir = TempDir::new().unwrap();
        fs::write(temp_dir.path().join(".gitignore"), "custom_build/\n").unwrap();
        let custom_dir = temp_dir.path().join("custom_build");
        fs::create_dir(&custom_dir).unwrap();
        fs::write(custom_dir.join("artifact.txt"), "built").unwrap();
        let json_file = temp_dir.path().join("data.json");
        fs::write(&json_file, "{\"a\": 1}").unwrap();
        let src_file = temp_dir.path().join("main.rs");
        fs::write(&src_file, "fn main() {}").unwrap();

        let options = ck_core::FileCollectionOptions {
            exclude_patterns: ck_core::get_default_exclude_patterns(),
            ..Default::default()
        };
        let collected = collect_files(temp_dir.path(), &options).unwrap();
        assert_eq!(collected, vec![src_file]);
    }

    #[test]
    fn test_collect_files_detailed_tracks_skipped_hidden_and_respects_whitelist() {
        let temp_dir = TempDir::new().unwrap();
        fs::write(
            temp_dir.path().join(".gitignore"),
            ".env*\n!.env.example\n.ignored-hidden\n",
        )
        .unwrap();
        let visible = temp_dir.path().join("main.rs");
        let whitelisted = temp_dir.path().join(".env.example");
        let ignored_hidden = temp_dir.path().join(".ignored-hidden");
        let skipped_dotfile = temp_dir.path().join(".secret.toml");
        let hidden_dir = temp_dir.path().join(".github");
        fs::create_dir(&hidden_dir).unwrap();
        let skipped_in_dir = hidden_dir.join("ci.yml");

        fs::write(&visible, "fn main() {}").unwrap();
        fs::write(&whitelisted, "EXAMPLE=1").unwrap();
        fs::write(&ignored_hidden, "IGNORED=1").unwrap();
        fs::write(&skipped_dotfile, "SECRET=1").unwrap();
        fs::write(&skipped_in_dir, "name: CI").unwrap();

        let options = ck_core::FileCollectionOptions {
            exclude_patterns: ck_core::get_default_exclude_patterns(),
            ..Default::default()
        };
        let mut detailed = collect_files_detailed(temp_dir.path(), &options).unwrap();
        detailed.files.sort();
        detailed.skipped_hidden_files.sort();

        let mut expected_visible = vec![visible, whitelisted];
        expected_visible.sort();
        assert_eq!(detailed.files, expected_visible);

        let mut expected_skipped = vec![
            temp_dir.path().join(".gitignore"),
            skipped_dotfile,
            skipped_in_dir,
        ];
        expected_skipped.sort();
        assert_eq!(detailed.skipped_hidden_files, expected_skipped);
        assert!(!detailed.hidden_probe_truncated);
    }

    #[test]
    fn test_collect_files_detailed_truncates_when_hidden_limit_exceeded() {
        let temp_dir = TempDir::new().unwrap();
        fs::write(temp_dir.path().join("visible.txt"), "ok").unwrap();
        let hidden_dir = temp_dir.path().join(".many");
        fs::create_dir(&hidden_dir).unwrap();
        for i in 0..5 {
            fs::write(hidden_dir.join(format!("f{i}.txt")), "hidden").unwrap();
        }

        let options = ck_core::FileCollectionOptions::default();
        let detailed = collect_files_detailed_with_limit(temp_dir.path(), &options, 2).unwrap();
        assert!(detailed.hidden_probe_truncated);
        assert_eq!(detailed.files, vec![temp_dir.path().join("visible.txt")]);
    }

    #[test]
    fn test_collect_files_detailed_tracks_skipped_default_excludes() {
        let temp_dir = TempDir::new().unwrap();
        fs::write(temp_dir.path().join(".gitignore"), "ignored.json\n").unwrap();

        let visible = temp_dir.path().join("main.rs");
        let sql_file = temp_dir.path().join("schema.sql");
        let json_file = temp_dir.path().join("config.json");
        let ignored_json = temp_dir.path().join("ignored.json");
        let user_excluded = temp_dir.path().join("custom.sql");
        let vendor_dir = temp_dir.path().join("vendor");
        fs::create_dir(&vendor_dir).unwrap();
        let vendor_file = vendor_dir.join("lib.go");
        let git_dir = temp_dir.path().join(".git");
        fs::create_dir(&git_dir).unwrap();
        fs::write(git_dir.join("HEAD"), "ref: refs/heads/main\n").unwrap();

        fs::write(&visible, "fn main() {}").unwrap();
        fs::write(&sql_file, "SELECT 1;").unwrap();
        fs::write(&json_file, "{\"k\": 1}").unwrap();
        fs::write(&ignored_json, "{\"ignored\": true}").unwrap();
        fs::write(&user_excluded, "SELECT 2;").unwrap();
        fs::write(&vendor_file, "package vendor").unwrap();

        let options = ck_core::FileCollectionOptions {
            use_default_excludes: true,
            exclude_patterns: vec!["custom.sql".to_string()],
            ..Default::default()
        };
        let mut detailed = collect_files_detailed(temp_dir.path(), &options).unwrap();
        detailed.skipped_default_excluded_files.sort();

        assert_eq!(detailed.files, vec![visible]);
        let mut expected_default_skipped = vec![json_file, sql_file, vendor_file];
        expected_default_skipped.sort();
        assert_eq!(
            detailed.skipped_default_excluded_files,
            expected_default_skipped
        );
        assert_eq!(
            detailed.skipped_hidden_files,
            vec![temp_dir.path().join(".gitignore")]
        );
        assert!(!detailed.default_exclude_probe_truncated);
        assert!(!detailed.hidden_probe_truncated);
    }

    #[test]
    fn test_collect_files_detailed_truncates_default_excludes_independently() {
        let temp_dir = TempDir::new().unwrap();
        fs::write(temp_dir.path().join("visible.rs"), "fn main() {}").unwrap();
        fs::write(temp_dir.path().join(".hidden.txt"), "hidden").unwrap();
        let vendor_dir = temp_dir.path().join("vendor");
        fs::create_dir(&vendor_dir).unwrap();
        for i in 0..5 {
            fs::write(vendor_dir.join(format!("f{i}.go")), "package vendor").unwrap();
        }

        let options = ck_core::FileCollectionOptions {
            use_default_excludes: true,
            ..Default::default()
        };
        let detailed = collect_files_detailed_with_limit(temp_dir.path(), &options, 2).unwrap();
        assert!(detailed.default_exclude_probe_truncated);
        assert!(!detailed.hidden_probe_truncated);
        assert_eq!(
            detailed.skipped_hidden_files,
            vec![temp_dir.path().join(".hidden.txt")]
        );
    }
}
