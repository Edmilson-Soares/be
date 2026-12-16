//! Projects: `be new`, `be init` and the `be.toml` file.
//!
//! `be.toml` says where a program starts, so that `be run` needs no file. It is a small subset of
//! TOML: one `key = "value"` per line, and comments.

use std::path::{Path, PathBuf};

pub const MANIFEST: &str = "be.toml";
const ENTRY: &str = "src/main.bex";

#[derive(Debug, PartialEq)]
pub struct Project {
    pub root: PathBuf,
    pub name: String,
    pub entry: PathBuf,
}

impl Project {
    /// The executable that `be build` writes.
    pub fn executable(&self) -> PathBuf {
        self.root.join("build").join(&self.name)
    }
}

/// `be new <path>`: creates the folder and the project in it.
pub fn create(path: &str) -> Result<(), String> {
    let root = Path::new(path);
    let name = root.file_name().and_then(|n| n.to_str()).unwrap_or_default();
    check_name(name)?;
    if root.exists() {
        return Err(format!("'{path}' already exists: use 'be init' inside it"));
    }
    std::fs::create_dir_all(root).map_err(|e| format!("{path}: {e}"))?;
    write_files(root, name)?;
    println!("created project '{name}'\n\n    cd {path}\n    be run");
    Ok(())
}

/// `be init`: the same in the current folder, without replacing any file.
pub fn init() -> Result<(), String> {
    let root = std::env::current_dir().map_err(|e| e.to_string())?;
    if root.join(MANIFEST).exists() {
        return Err(format!("this folder already has a {MANIFEST}"));
    }
    let name = root.file_name().and_then(|n| n.to_str()).unwrap_or_default().replace([' ', '.'], "-");
    check_name(&name)?;
    write_files(&root, &name)?;
    println!("created project '{name}' in this folder\n\n    be run");
    Ok(())
}

fn check_name(name: &str) -> Result<(), String> {
    let valid = name.starts_with(|c: char| c.is_ascii_alphabetic())
        && name.chars().all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '_');
    if valid {
        return Ok(());
    }
    Err(format!("invalid project name '{name}': start with a letter; letters, digits, '-' and '_' only"))
}

fn write_files(root: &Path, name: &str) -> Result<(), String> {
    let files = [
        (MANIFEST, format!("name = \"{name}\"\nversion = \"0.1.0\"\nentry = \"{ENTRY}\"\n")),
        (ENTRY, format!("fn main() {{\n    print(\"Hello from {name}!\")\n}}\n")),
        (".gitignore", "/build/\n".to_string()),
    ];
    for (file, text) in files {
        let path = root.join(file);
        if path.exists() {
            println!("kept {file}");
            continue;
        }
        let dir = path.parent().unwrap_or(root);
        std::fs::create_dir_all(dir)
            .and_then(|_| std::fs::write(&path, text))
            .map_err(|e| format!("{}: {e}", path.display()))?;
    }
    Ok(())
}

/// The project that contains `dir`: the closest `be.toml`, going up.
pub fn find(dir: &Path) -> Result<Option<Project>, String> {
    for root in dir.ancestors() {
        let file = root.join(MANIFEST);
        if file.is_file() {
            let text = std::fs::read_to_string(&file).map_err(|e| format!("{}: {e}", file.display()))?;
            return parse(&text, root).map(Some).map_err(|e| format!("{}:{e}", file.display()));
        }
    }
    Ok(None)
}

fn parse(text: &str, root: &Path) -> Result<Project, String> {
    let (mut name, mut entry) = (None, ENTRY.to_string());
    for (i, line) in text.lines().enumerate() {
        let line = line.trim();
        if line.is_empty() || line.starts_with('#') {
            continue;
        }
        let fail = |message: String| Err(format!("{}: {message}", i + 1));
        let Some((key, rest)) = line.split_once('=') else {
            return fail("expected key = \"value\"".into());
        };
        let Some((value, after)) = rest.trim().strip_prefix('"').and_then(|r| r.split_once('"')) else {
            return fail("expected a value between quotes".into());
        };
        if !(after.trim().is_empty() || after.trim().starts_with('#')) {
            return fail("unexpected text after the value".into());
        }
        match key.trim() {
            "name" => {
                if let Err(e) = check_name(value) {
                    return fail(e);
                }
                name = Some(value.to_string());
            }
            "entry" => entry = value.to_string(),
            "version" => {}
            other => return fail(format!("unknown key '{other}' (name, version, entry)")),
        }
    }
    let name = name.ok_or("1: missing 'name'")?;
    Ok(Project { root: root.to_path_buf(), name, entry: root.join(entry) })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_the_manifest() {
        let p = parse("# app\nname = \"hello\" # here\nversion = \"0.1.0\"\nentry = \"app.bex\"\n", Path::new("/p")).unwrap();
        assert_eq!(p.entry, Path::new("/p/app.bex"));
        assert_eq!(p.executable(), Path::new("/p/build/hello"));
        assert_eq!(parse("name = \"a\"", Path::new("/p")).unwrap().entry, Path::new("/p/src/main.bex"));
    }

    #[test]
    fn rejects_bad_manifests_with_the_line() {
        let err = |text: &str| parse(text, Path::new("/p")).unwrap_err();
        assert!(err("").contains("missing 'name'"));
        assert!(err("name = \"a\"\nnam = \"b\"").starts_with("2: unknown key"));
        assert!(err("name = hello").contains("between quotes"));
        assert!(err("name = \"../x\"").contains("invalid project name"));
        assert!(err("name").contains("expected key"));
    }

    #[test]
    fn project_names() {
        for ok in ["a", "my-app", "my_app2"] {
            assert!(check_name(ok).is_ok(), "{ok}");
        }
        for bad in ["", "2x", "-a", "a b", "a/b", "ação", "a\"b"] {
            assert!(check_name(bad).is_err(), "{bad}");
        }
    }
}
