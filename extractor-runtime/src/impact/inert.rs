/// Returns `true` when a repo-relative path belongs to a file that can never affect
/// compilation, test execution, or runtime behaviour, regardless of its content.
///
/// Changes to inert paths produce no `ChangedElement` and never trigger a conservative
/// fallback.  The criteria are:
///
/// * **AI/agent tooling directories** — `.claude/`, `.codex/`, `.cursor/`, `.amazonq/`,
///   `.codeium/`, `.continue/`, `.aider/`, `.mentat/`.  These directories may contain
///   `.py`, `.ts`, or `.js` files that are development helpers, not production code.
/// * **IDE directories** — `.idea/`, `.vscode/`.
/// * **GitHub CI/meta** — `.github/`.  Workflow YAML and repo-management files here are
///   never loaded by the application test runtime.
/// * **Documentation extensions** — `.md`, `.adoc`, and `.rst` are inert only at the
///   repo root or directly under a top-level `docs/` directory.  Files deeper in the tree
///   are excluded: `.md` files may be classpath resources or Markdown doctests, `.adoc`
///   files may be included with `include::`, and `.rst` files under `tests/` may be
///   doctest sources executed by pytest or used by `setup.py`.
/// * **Known-inert stems** — `LICENSE`, `NOTICE`, `CHANGELOG`, `AUTHORS`, `CONTRIBUTORS`
///   (with any extension, e.g. `LICENSE.txt`).
/// * **Known-inert dotfiles** — `.gitignore`, `.gitattributes`, `.mailmap`, `CODEOWNERS`,
///   `.editorconfig`.
pub(super) fn is_inert_path(path: &str) -> bool {
    // Directory prefix check runs first so that extension rules do not misclassify files
    // inside these directories (e.g. a .rst file under .github/ is always inert).
    if [
        ".claude/",
        ".codex/",
        ".cursor/",
        ".amazonq/",
        ".codeium/",
        ".continue/",
        ".aider/",
        ".mentat/",
        ".idea/",
        ".vscode/",
        ".github/",
    ]
    .iter()
    .any(|prefix| path.starts_with(prefix))
    {
        return true;
    }

    let name = std::path::Path::new(path)
        .file_name()
        .and_then(|n| n.to_str())
        .unwrap_or("");
    let (stem, ext) = name.rsplit_once('.').unwrap_or((name, ""));

    // .md, .adoc, and .rst are inert only at the repo root or under a top-level docs/ folder.
    if matches!(ext, "md" | "adoc" | "rst") {
        return !path.contains('/') || path.starts_with("docs/");
    }

    if matches!(
        stem,
        "LICENSE" | "NOTICE" | "CHANGELOG" | "AUTHORS" | "CONTRIBUTORS"
    ) {
        return true;
    }

    matches!(
        name,
        ".gitignore" | ".gitattributes" | ".mailmap" | "CODEOWNERS" | ".editorconfig"
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn documentation_extensions_are_inert() {
        assert!(is_inert_path("README.md"));
        assert!(is_inert_path("docs/ARCHITECTURE.md"));
        assert!(is_inert_path("docs/specs/api.adoc"));
        assert!(is_inert_path("spec.adoc"));
        // .rst inert only at root or top-level docs/
        assert!(is_inert_path("CONTRIBUTING.rst"));
        assert!(is_inert_path("docs/guides/api.rst"));
    }

    #[test]
    fn rst_deeper_than_root_or_docs_is_not_inert() {
        assert!(!is_inert_path("orders/docs/api.rst"));
        assert!(!is_inert_path("tests/example.rst"));
        assert!(!is_inert_path("service/README.rst"));
    }

    #[test]
    fn md_and_adoc_deeper_than_root_or_docs_is_not_inert() {
        // These may be classpath resources, Markdown doctests, or include_str! targets.
        assert!(!is_inert_path("orders/docs/api.md"));
        assert!(!is_inert_path("src/main/resources/templates/email.md"));
        assert!(!is_inert_path("service/README.md"));
        assert!(!is_inert_path("orders/docs/api.adoc"));
        assert!(!is_inert_path("service/spec.adoc"));
    }

    #[test]
    fn known_inert_stems_are_inert_regardless_of_extension() {
        assert!(is_inert_path("LICENSE"));
        assert!(is_inert_path("LICENSE.txt"));
        assert!(is_inert_path("NOTICE"));
        assert!(is_inert_path("NOTICE.md"));
        assert!(is_inert_path("CHANGELOG"));
        assert!(is_inert_path("CHANGELOG.md"));
        assert!(is_inert_path("AUTHORS"));
        assert!(is_inert_path("CONTRIBUTORS"));
    }

    #[test]
    fn known_inert_dotfiles_are_inert() {
        assert!(is_inert_path(".gitignore"));
        assert!(is_inert_path(".gitattributes"));
        assert!(is_inert_path(".mailmap"));
        assert!(is_inert_path("CODEOWNERS"));
        assert!(is_inert_path(".editorconfig"));
    }

    #[test]
    fn ai_tooling_directories_are_inert_regardless_of_extension() {
        // .py files in .claude/ are hooks/skills, not production code
        assert!(is_inert_path(".claude/agents/researcher.md"));
        assert!(is_inert_path(".claude/hooks/pre-tool.py"));
        assert!(is_inert_path(".claude/settings.json"));
        assert!(is_inert_path(".codex/config.json"));
        assert!(is_inert_path(".cursor/rules/style.mdc"));
        assert!(is_inert_path(".amazonq/dev-agent.json"));
        assert!(is_inert_path(".codeium/config.yaml"));
        assert!(is_inert_path(".continue/config.ts"));
        assert!(is_inert_path(".aider/.aider.conf.yml"));
        assert!(is_inert_path(".mentat/config.yaml"));
    }

    #[test]
    fn ide_and_github_directories_are_inert() {
        assert!(is_inert_path(".idea/workspace.xml"));
        assert!(is_inert_path(".vscode/settings.json"));
        assert!(is_inert_path(".github/workflows/ci.yml"));
        assert!(is_inert_path(".github/CODEOWNERS"));
        assert!(is_inert_path(".github/pull_request_template.md"));
    }

    #[test]
    fn source_and_build_files_are_not_inert() {
        assert!(!is_inert_path("src/main/java/Service.java"));
        assert!(!is_inert_path("service/app.py"));
        assert!(!is_inert_path("main.go"));
        assert!(!is_inert_path("pom.xml"));
        assert!(!is_inert_path("build.gradle"));
        assert!(!is_inert_path("settings.gradle"));
        assert!(!is_inert_path("src/main/resources/application.yml"));
        assert!(!is_inert_path("src/main/resources/application.properties"));
    }

    #[test]
    fn ambiguous_extensions_are_not_inert() {
        // requirements.txt is a Python dependency spec
        assert!(!is_inert_path("requirements.txt"));
        // config YAML/JSON may be loaded at runtime
        assert!(!is_inert_path("config.yaml"));
        assert!(!is_inert_path("data.json"));
        assert!(!is_inert_path("schema.sql"));
        // scripts/ outside known-inert prefixes is not automatically inert
        assert!(!is_inert_path("scripts/helper.py"));
        assert!(!is_inert_path("tools/build.sh"));
    }
}
