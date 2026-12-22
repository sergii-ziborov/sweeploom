//! Path category classification. Data, not an LLM.

use std::path::Path;

/// High-level folder category for the inspector.
#[derive(Clone, Copy, Debug, Hash, Eq, PartialEq, serde::Serialize, serde::Deserialize)]
pub enum PathCategory {
    /// User source.
    Source,
    /// Generated build output.
    Generated,
    /// Dependency trees.
    Dependencies,
    /// Caches.
    Cache,
    /// User data (documents, downloads).
    UserData,
    /// Unclassified.
    Unknown,
}

impl PathCategory {
    /// Short UI label.
    #[must_use]
    pub const fn label(self) -> &'static str {
        match self {
            Self::Source => "Source",
            Self::Generated => "Generated",
            Self::Dependencies => "Dependencies",
            Self::Cache => "Cache",
            Self::UserData => "User data",
            Self::Unknown => "Unknown",
        }
    }
}

/// Classify a single path component (file or directory name).
#[must_use]
pub fn classify_path_component(name: &str) -> PathCategory {
    let lower = name.to_ascii_lowercase();
    match lower.as_str() {
        "target" | "build" | "dist" | "out" | "coverage" | ".next" | ".nuxt" | ".turbo"
        | ".vite" | ".parcel-cache" | "__pycache__" | ".pytest_cache" | ".mypy_cache"
        | ".ruff_cache" | "deriveddata" => PathCategory::Generated,
        "node_modules" | ".venv" | "venv" | "vendor" | ".gradle" | ".pnpm-store" => {
            PathCategory::Dependencies
        }
        // `xcodebuild -derivedDataPath DerivedDataUI` and friends.
        name if name.starts_with("deriveddata") => PathCategory::Generated,
        "cache" | ".cache" | "caches" | "docker" | "overlay2" => PathCategory::Cache,
        "downloads" | "documents" | "desktop" | "pictures" => PathCategory::UserData,
        _ => PathCategory::Unknown,
    }
}

/// True when the inspector should keep nested folders under `path`.
///
/// Caches, dependency trees, and Windows package payloads stay one row so a
/// home scan cannot freeze the UI with a hundred-thousand-node tree.
#[must_use]
pub fn keep_nested_children(path: &Path) -> bool {
    // Accept both separators: a Windows path can arrive in a scan report
    // inspected on a Unix host, where `Path::file_name` treats '\\' as text.
    let text = path.to_string_lossy();
    let Some(name) = text.rsplit(['/', '\\']).find(|part| !part.is_empty()) else {
        return true;
    };
    if is_umbrella_cache(&text, name) {
        return true;
    }
    if matches!(
        classify_path_component(name),
        PathCategory::Generated | PathCategory::Dependencies | PathCategory::Cache
    ) {
        return false;
    }
    let lower = name.to_ascii_lowercase();
    if matches!(
        lower.as_str(),
        ".git"
            | "inetcache"
            | "code cache"
            | "gpucache"
            | "shadercache"
            | "cacheddata"
            | "blob_storage"
            | "localstate"
            | "tempstate"
            | "containers"
    ) {
        return false;
    }
    parent_text(&text).is_none_or(|parent| {
        let parent_name = last_part(parent).unwrap_or("");
        !parent_name.eq_ignore_ascii_case("packages") && !is_umbrella_cache(parent, parent_name)
    })
}

fn last_part(text: &str) -> Option<&str> {
    text.rsplit(['/', '\\']).find(|part| !part.is_empty())
}

/// The folder that holds `text`.
fn parent_text(text: &str) -> Option<&str> {
    text.trim_end_matches(['/', '\\'])
        .rsplit_once(['/', '\\'])
        .map(|(parent, _)| parent)
}

/// `~/.cache` and `~/Library/Caches` hold one folder per tool, so they keep those folders
/// as rows (the way `Packages` does); the tool folders themselves stay leaves.
fn is_umbrella_cache(text: &str, name: &str) -> bool {
    name == ".cache"
        || (name.eq_ignore_ascii_case("caches")
            && parent_text(text)
                .and_then(last_part)
                .is_some_and(|parent| parent.eq_ignore_ascii_case("library")))
}

/// True when `path` is a known project marker (file, Xcode bundle or `.git`).
#[must_use]
pub fn is_project_marker(path: &Path) -> bool {
    path.file_name()
        .and_then(|name| name.to_str())
        .is_some_and(is_project_marker_name)
}

/// True when a directory entry named `name` marks its parent as a project.
#[must_use]
pub fn is_project_marker_name(name: &str) -> bool {
    crate::PROJECT_MARKERS.contains(&name)
        || name.rsplit_once('.').is_some_and(|(stem, ext)| {
            !stem.is_empty()
                && crate::PROJECT_MARKER_EXTENSIONS
                    .iter()
                    .any(|item| ext.eq_ignore_ascii_case(item))
        })
}

/// True when the file looks like user source rather than generated output.
#[must_use]
pub fn is_source_extension(path: &Path) -> bool {
    const SOURCE: &[&str] = &[
        "rs", "go", "ts", "tsx", "js", "jsx", "py", "cs", "java", "kt", "swift", "cpp", "cc", "h",
        "hpp", "c", "toml", "json", "yml", "yaml", "md", "sql",
    ];
    path.extension()
        .and_then(|ext| ext.to_str())
        .is_some_and(|ext| SOURCE.iter().any(|item| ext.eq_ignore_ascii_case(item)))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::Path;

    #[test]
    fn target_is_generated_and_rs_is_source() {
        assert_eq!(classify_path_component("target"), PathCategory::Generated);
        assert!(is_source_extension(Path::new("src/lib.rs")));
        assert!(is_project_marker(Path::new("/work/app/Cargo.toml")));
        assert!(is_project_marker(Path::new("/work/ios/App.xcodeproj")));
        assert!(is_project_marker(Path::new("/work/ios/App.xcworkspace")));
        assert!(is_project_marker(Path::new("/work/swift/Package.swift")));
        assert!(is_project_marker(Path::new("/work/net/App.sln")));
        assert!(is_project_marker(Path::new("/work/repo/.git")));
        assert!(!is_project_marker(Path::new("/work/repo/.xcodeproj")));
        assert!(!is_project_marker(Path::new("/work/repo/notes.md")));
        assert_eq!(
            classify_path_component("DerivedDataUI"),
            PathCategory::Generated
        );
    }

    #[test]
    fn bulky_windows_trees_are_leaves() {
        assert!(!keep_nested_children(Path::new(
            r"C:/Users/me/AppData/Local/Docker"
        )));
        assert!(!keep_nested_children(Path::new(
            r"C:/Users/me/AppData/Local/Packages/Claude_x"
        )));
        assert!(keep_nested_children(Path::new(
            r"C:/Users/me/AppData/Local/Packages"
        )));
        assert!(keep_nested_children(Path::new(
            r"C:/Users/me/Documents/GitHub"
        )));
    }

    #[test]
    fn umbrella_caches_keep_rows_one_level_deep() {
        assert!(keep_nested_children(Path::new("/home/me/.cache")));
        assert!(!keep_nested_children(Path::new("/home/me/.cache/pip")));
        assert!(keep_nested_children(Path::new("/Users/me/Library/Caches")));
        assert!(!keep_nested_children(Path::new(
            "/Users/me/Library/Caches/com.app"
        )));
        assert!(!keep_nested_children(Path::new("/Users/me/app/Caches")));
        assert!(!keep_nested_children(Path::new("/work/app/node_modules")));
    }
}
