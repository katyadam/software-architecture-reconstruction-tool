//! Takes the directory of the project out of texts: the page names files as the project does.

use std::path::{Path, PathBuf};

pub struct Paths {
    given: PathBuf,
    absolute: Option<PathBuf>,
}

impl Paths {
    pub fn new(project: &Path) -> Self {
        Self {
            given: project.to_path_buf(),
            absolute: project.canonicalize().ok(),
        }
    }

    /// The directory name of the project.
    pub fn project_name(&self) -> String {
        let path = self.absolute.as_ref().unwrap_or(&self.given);
        path.file_name()
            .map_or_else(String::new, |n| n.to_string_lossy().into_owned())
    }

    /// `path` below the project.
    pub fn file(&self, path: &str) -> String {
        let roots = [Some(&self.given), self.absolute.as_ref()];
        let below = |root: &PathBuf| Path::new(path).strip_prefix(root).ok()?.to_str();
        match roots.into_iter().flatten().find_map(below) {
            Some(below) => below.to_string(),
            None => self.text(path),
        }
    }

    /// `text` without the project directory. One given as `shop`, `.` or `/app` stays: it says
    /// nothing about the machine, and could be any word or url of the text.
    pub fn text(&self, text: &str) -> String {
        let roots = [self.absolute.as_ref(), Some(&self.given)];
        let roots = roots.into_iter().flatten().map(|r| r.to_string_lossy());
        roots.fold(text.to_string(), |text, root| {
            let root = root.trim_end_matches('/');
            let is_absolute = root.starts_with('/') && root.matches('/').count() > 1;
            match is_absolute || root.starts_with("../") {
                true => without(&text, root),
                false => text,
            }
        })
    }
}

/// `root/a` becomes `a`, and `root` alone `.`; `rooted` is another name. So is `x/root` for a
/// short root like `/w/shop`; a deeper one is the project also in `-I/home/me/shop`.
fn without(text: &str, root: &str) -> String {
    let in_name = |c: char| c.is_alphanumeric() || matches!(c, '_' | '-' | '.');
    let is_deep = root.starts_with('/') && root.matches('/').count() > 2;
    let (mut out, mut rest) = (String::new(), text);
    while let Some(at) = rest.find(root) {
        let (before, found) = rest.split_at(at);
        let after = &found[root.len()..];
        out += before;
        let starts_inside =
            !is_deep && (out.ends_with(in_name) || (root.starts_with('.') && out.ends_with('/')));
        // Not the full stop of a sentence.
        let goes_on = after.trim_start_matches('.').starts_with(in_name);
        if starts_inside || goes_on {
            out += root;
            rest = after;
        } else if let Some(below) = after.strip_prefix('/') {
            rest = below;
        } else {
            out.push('.');
            rest = after;
        }
    }
    out + rest
}

#[cfg(test)]
mod tests {
    use super::*;

    fn paths(given: &str, absolute: &str) -> Paths {
        Paths {
            given: given.into(),
            absolute: Some(absolute.into()),
        }
    }

    #[test]
    fn files_are_below_the_project() {
        for (given, file) in [
            ("/w/shop", "/w/shop/cart/app.py"),
            ("/w/shop/", "/w/shop/cart/app.py"),
            ("../shop", "../shop/cart/app.py"),
            ("shop", "shop/cart/app.py"),
            (".", "./cart/app.py"),
            (".", "/w/shop/cart/app.py"),
        ] {
            assert_eq!(paths(given, "/w/shop").file(file), "cart/app.py", "{given}");
        }
    }

    #[test]
    fn texts_lose_the_project_only() {
        let p = paths("../shop", "/w/shop");
        assert_eq!(p.text("in ../shop/a.yml"), "in a.yml");
        assert_eq!(p.text("at /w/shop, file:///w/shop/a"), "at ., file://a");
        for other in ["/w/shops/a", "/new/w/shop.old", "../../shop/a", "a/b"] {
            assert_eq!(p.text(other), other);
        }
        assert_eq!(
            paths("/app", "/app").text("GET /app/items"),
            "GET /app/items"
        );
        let deep = paths(".", "/home/me/shop");
        assert_eq!(deep.text("-I/home/me/shop/inc"), "-Iinc");
        assert_eq!(deep.text("\\n/home/me/shop/a"), "\\na");
        assert_eq!(deep.text("see /home/me/shop."), "see ..");
        assert_eq!(deep.text("/home/me/shops"), "/home/me/shops");
        assert_eq!(paths(".", "/").text("GET /a ./b"), "GET /a ./b");
        assert_eq!(paths("shop", "/w/shop").text("shop/a"), "shop/a");
    }
}
