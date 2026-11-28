//! レイヤー間の依存方向を静的に検証するテスト。

#[cfg(test)]
mod tests {
    use std::path::{Path, PathBuf};

    fn source_root() -> PathBuf {
        Path::new(env!("CARGO_MANIFEST_DIR")).join("src")
    }

    fn rust_sources(directory: &Path, sources: &mut Vec<PathBuf>) {
        for entry in std::fs::read_dir(directory).expect("read source directory") {
            let entry = entry.expect("read source entry");
            let path = entry.path();
            if path.is_dir() {
                rust_sources(&path, sources);
            } else if path.extension().and_then(|extension| extension.to_str()) == Some("rs") {
                sources.push(path);
            }
        }
    }

    fn production_source(path: &Path) -> String {
        let source = std::fs::read_to_string(path).expect("read Rust source");
        match source.split_once("#[cfg(test)]\nmod tests") {
            Some((production, _)) => production.to_string(),
            None => source,
        }
    }

    fn assert_no_forbidden_imports(layer: &str, forbidden: &[&str]) {
        let mut sources = Vec::new();
        rust_sources(&source_root().join(layer), &mut sources);
        assert!(!sources.is_empty(), "{layer} にソースがない");

        for path in sources {
            let source = production_source(&path);
            for dependency in forbidden {
                assert!(
                    !source.contains(dependency),
                    "{} が {dependency} に依存しています",
                    path.display()
                );
            }
        }
    }

    #[test]
    fn domain_does_not_depend_on_outer_layers() {
        assert_no_forbidden_imports(
            "domain",
            &[
                "gpui",
                "crate::application",
                "crate::composition",
                "crate::infrastructure",
                "crate::presentation",
            ],
        );
    }

    #[test]
    fn application_does_not_depend_on_adapters_or_ui() {
        assert_no_forbidden_imports(
            "application",
            &[
                "gpui",
                "crate::composition",
                "crate::infrastructure",
                "crate::presentation",
            ],
        );
    }

    #[test]
    fn infrastructure_does_not_depend_on_ui() {
        assert_no_forbidden_imports(
            "infrastructure",
            &["gpui", "crate::composition", "crate::presentation"],
        );
    }

    #[test]
    fn presentation_does_not_depend_on_infrastructure() {
        assert_no_forbidden_imports(
            "presentation",
            &[
                "crate::composition",
                "crate::infrastructure",
                "std::fs",
                "std::process",
                "ureq",
            ],
        );
    }
}
