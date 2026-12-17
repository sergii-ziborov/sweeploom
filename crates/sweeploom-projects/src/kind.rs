//! Project kinds, from marker names.

use serde::{Deserialize, Serialize};

/// The ecosystem a project (or member) belongs to.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
pub enum Kind {
    /// Rust (`Cargo.toml`).
    Cargo,
    /// JavaScript / TypeScript (`package.json`).
    Npm,
    /// Deno (`deno.json`).
    Deno,
    /// Python (`pyproject.toml`, `setup.py`, `Pipfile`).
    Python,
    /// Go (`go.mod`).
    Go,
    /// PHP (`composer.json`).
    Php,
    /// Ruby (`Gemfile`).
    Ruby,
    /// .NET (`*.sln`, `*.csproj`, `*.fsproj`, `*.vbproj`).
    Dotnet,
    /// Maven or Gradle.
    Jvm,
    /// Swift and Xcode (`Package.swift`, `Podfile`, `*.xcodeproj`, ...).
    Swift,
    /// Dart / Flutter (`pubspec.yaml`).
    Dart,
    /// Elixir (`mix.exs`).
    Elixir,
    /// CMake (`CMakeLists.txt`).
    Cmake,
    /// Zig (`build.zig`).
    Zig,
    /// A git repository root (`.git` directory or file).
    Git,
    /// A kind written by a newer version.
    #[serde(other)]
    Other,
}

impl Kind {
    /// The kind a marker file or directory name stands for, if any.
    #[must_use]
    pub fn from_marker(name: &str) -> Option<Self> {
        let kind = match name {
            "Cargo.toml" => Self::Cargo,
            "package.json" => Self::Npm,
            "deno.json" => Self::Deno,
            "pyproject.toml" | "setup.py" | "Pipfile" => Self::Python,
            "go.mod" => Self::Go,
            "composer.json" => Self::Php,
            "Gemfile" => Self::Ruby,
            "pom.xml"
            | "build.gradle"
            | "build.gradle.kts"
            | "settings.gradle"
            | "settings.gradle.kts" => Self::Jvm,
            "Package.swift" | "Podfile" => Self::Swift,
            "pubspec.yaml" => Self::Dart,
            "mix.exs" => Self::Elixir,
            "CMakeLists.txt" => Self::Cmake,
            "build.zig" => Self::Zig,
            ".git" => Self::Git,
            _ => return Self::from_extension(name),
        };
        Some(kind)
    }

    fn from_extension(name: &str) -> Option<Self> {
        let (stem, ext) = name.rsplit_once('.')?;
        if stem.is_empty() {
            return None;
        }
        let ext = ext.to_ascii_lowercase();
        match ext.as_str() {
            "sln" | "csproj" | "fsproj" | "vbproj" => Some(Self::Dotnet),
            "xcodeproj" | "xcworkspace" | "playground" => Some(Self::Swift),
            _ => None,
        }
    }
}

/// Sort and dedupe a kind list.
pub(crate) fn tidy(kinds: &mut Vec<Kind>) {
    kinds.sort_unstable();
    kinds.dedup();
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_storage_marker_has_a_kind() {
        for name in sweeploom_storage::PROJECT_MARKERS {
            assert!(Kind::from_marker(name).is_some(), "{name}");
        }
        for ext in sweeploom_storage::PROJECT_MARKER_EXTENSIONS {
            assert!(Kind::from_marker(&format!("App.{ext}")).is_some(), "{ext}");
        }
    }

    #[test]
    fn non_markers_have_no_kind() {
        for name in ["README.md", ".sln", "Cargo.lock", "id_rsa", "key.pem"] {
            assert_eq!(Kind::from_marker(name), None, "{name}");
        }
        assert_eq!(Kind::from_marker("A.CSPROJ"), Some(Kind::Dotnet));
    }

    #[test]
    fn unknown_kind_deserializes_as_other() {
        let kinds: Vec<Kind> = serde_json::from_str(r#"["Cargo","Haskell"]"#).unwrap();
        assert_eq!(kinds, vec![Kind::Cargo, Kind::Other]);
    }
}
