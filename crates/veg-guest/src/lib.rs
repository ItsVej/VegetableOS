//! Guest-local warm worktrees. No transport or host execution counterpart.
use std::{fs, path::Path, process::Command};

/// Validate a managed worktree name.
/// # Errors
/// Returns an error for reserved, unsafe or oversized names.
pub fn validate_name(name: &str) -> Result<(), String> {
    if name.is_empty()
        || name.len() > 64
        || !name.as_bytes()[0].is_ascii_lowercase()
        || !name
            .bytes()
            .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b"-_.".contains(&b))
        || name.ends_with('.')
        || Path::new(name).extension().is_some_and(|ext| ext == "lock")
        || name.contains("..")
        || name == "main"
    {
        return Err("name must be 1–64 lowercase ASCII letters/digits/-_., start with a letter, and not be main, end in . or .lock, or contain ..".into());
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn names_cannot_escape_or_be_git_options() {
        for name in [
            "", "../x", "a/b", "-x", ".git", "a.lock", "a..b", "a b", "main", "HEAD",
        ] {
            assert!(validate_name(name).is_err(), "{name}");
        }
        for name in ["fix", "task-123", "a_b", "a.b"] {
            assert!(validate_name(name).is_ok());
        }
    }
}

/// Run Git without inherited repository selectors or hooks from this helper.
/// # Errors
/// Returns an error if the filesystem or child command fails.
pub fn git(path: &Path, args: &[&str]) -> Result<String, String> {
    let mut command = Command::new("git");
    command
        .current_dir(path)
        .args(["-c", "core.hooksPath=/dev/null"]);
    for (key, _) in std::env::vars_os() {
        if key.to_string_lossy().starts_with("GIT_") {
            command.env_remove(key);
        }
    }
    output(command.args(args))
}

/// # Errors
/// Returns an error if the filesystem or child command fails.
pub fn output(command: &mut Command) -> Result<String, String> {
    let result = command.output().map_err(|e| e.to_string())?;
    if !result.status.success() {
        return Err(format!(
            "{command:?}: {}",
            String::from_utf8_lossy(&result.stderr)
        ));
    }
    String::from_utf8(result.stdout)
        .map(|s| s.trim_end().to_owned())
        .map_err(|e| e.to_string())
}

/// Git state captured before the snapshot; registration never rereads the source index.
#[derive(Debug)]
pub struct Prepared {
    head: String,
    index: CapturedFile,
    shared: Vec<(std::ffi::OsString, CapturedFile)>,
}

// Preserve the index clock: Git uses it to detect same-second (racy) edits.
#[derive(Debug)]
struct CapturedFile {
    bytes: Vec<u8>,
    modified: std::time::SystemTime,
}
impl CapturedFile {
    fn read(path: &Path) -> Result<Self, String> {
        use std::io::Read;
        let mut file = fs::File::open(path).map_err(|e| e.to_string())?;
        let modified = file
            .metadata()
            .and_then(|m| m.modified())
            .map_err(|e| e.to_string())?;
        let mut bytes = Vec::new();
        file.read_to_end(&mut bytes).map_err(|e| e.to_string())?;
        Ok(Self { bytes, modified })
    }
    fn write(&self, path: &Path) -> Result<(), String> {
        fs::write(path, &self.bytes).map_err(|e| e.to_string())?;
        fs::File::options()
            .write(true)
            .open(path)
            .and_then(|f| f.set_times(fs::FileTimes::new().set_modified(self.modified)))
            .map_err(|e| e.to_string())
    }
}

/// Refuse per-worktree state that cannot safely accompany a snapshot.
/// # Errors
/// Returns an error for unfinished operations, sparse checkout or conflicts.
pub fn validate_source(source: &Path) -> Result<(), String> {
    let gitdir = git(source, &["rev-parse", "--absolute-git-dir"])?;
    let dir = Path::new(&gitdir);
    for entry in fs::read_dir(dir).map_err(|e| e.to_string())? {
        let name = entry.map_err(|e| e.to_string())?.file_name();
        let name = name.to_string_lossy();
        if [
            "MERGE_HEAD",
            "CHERRY_PICK_HEAD",
            "REVERT_HEAD",
            "BISECT_LOG",
        ]
        .contains(&name.as_ref())
            || name.starts_with("rebase-")
        {
            return Err(format!("source has an operation in progress: {name}"));
        }
    }
    let sparse = git(
        source,
        &[
            "rev-parse",
            "--path-format=absolute",
            "--git-path",
            "info/sparse-checkout",
        ],
    )?;
    if Path::new(&sparse).exists()
        || git(source, &["config", "--bool", "core.sparseCheckout"]).is_ok_and(|s| s == "true")
        || !git(source, &["ls-files", "--unmerged"])?.is_empty()
    {
        return Err("source has sparse checkout or unmerged index entries".into());
    }
    Ok(())
}

impl Prepared {
    /// Capture HEAD, the index and all shared indexes before the snapshot.
    /// # Errors
    /// Returns an error if Git state cannot be read.
    pub fn read(source: &Path) -> Result<Self, String> {
        let head = git(source, &["rev-parse", "--verify", "HEAD"])?;
        let index_path = git(
            source,
            &["rev-parse", "--path-format=absolute", "--git-path", "index"],
        )?;
        let index_path = Path::new(&index_path);
        let index = CapturedFile::read(index_path)?;
        let mut shared = Vec::new();
        // Copy every shared index so a concurrent split-index rotation cannot
        // select a different shared file than the captured index references.
        for entry in fs::read_dir(index_path.parent().ok_or("no index parent")?)
            .map_err(|e| e.to_string())?
        {
            let entry = entry.map_err(|e| e.to_string())?;
            if entry
                .file_name()
                .to_string_lossy()
                .starts_with("sharedindex.")
            {
                shared.push((entry.file_name(), CapturedFile::read(&entry.path())?));
            }
        }
        Ok(Self {
            head,
            index,
            shared,
        })
    }
}

/// Register an already copied/snapshotted tree using pre-snapshot Git state.
/// # Errors
/// Returns an error if the filesystem or child command fails.
pub fn register(
    source: &Path,
    target: &Path,
    name: &str,
    prepared: &Prepared,
) -> Result<(), String> {
    register_with(source, target, name, prepared, || Ok(()))
}

fn register_with(
    source: &Path,
    target: &Path,
    name: &str,
    prepared: &Prepared,
    after_rewrite: impl FnOnce() -> Result<(), String>,
) -> Result<(), String> {
    validate_name(name)?;
    let parent = target.parent().ok_or("no parent")?;
    let staging = parent.join(".register");
    fs::create_dir_all(&staging).map_err(|e| e.to_string())?;
    let temporary = staging.join(name);
    let common = git(
        source,
        &["rev-parse", "--path-format=absolute", "--git-common-dir"],
    )?;
    let gitdir = Path::new(&common).join("worktrees").join(name);
    if gitdir.symlink_metadata().is_ok() {
        return Err("worktree admin directory already exists".into());
    }
    git(
        source,
        &[
            "worktree",
            "add",
            "--no-checkout",
            "-b",
            name,
            temporary.to_str().ok_or("non UTF-8 path")?,
            &prepared.head,
        ],
    )?;
    // Clean up by the admin basename even after its gitdir points at the snapshot.
    let result = (|| {
        prepared.index.write(&gitdir.join("index"))?;
        for (name, file) in &prepared.shared {
            file.write(&gitdir.join(name))?;
        }
        fs::remove_file(target.join(".git")).map_err(|e| e.to_string())?;
        fs::copy(temporary.join(".git"), target.join(".git")).map_err(|e| e.to_string())?;
        fs::write(
            gitdir.join("gitdir"),
            format!("{}\n", target.join(".git").display()),
        )
        .map_err(|e| e.to_string())?;
        after_rewrite()?;
        git(
            target,
            &["update-index", "--no-split-index", "--no-fsmonitor"],
        )?;
        fs::remove_dir_all(&temporary).map_err(|e| e.to_string())?;
        Ok(())
    })();
    if let Err(error) = result {
        fs::remove_dir_all(&gitdir).map_err(|e| format!("{error}; admin cleanup: {e}"))?;
        if temporary.exists() {
            fs::remove_dir_all(&temporary).map_err(|e| format!("{error}; staging cleanup: {e}"))?;
        }
        git(source, &["branch", "-D", name])
            .map_err(|e| format!("{error}; branch cleanup: {e}"))?;
        return Err(error);
    }
    Ok(())
}

#[cfg(test)]
mod metadata_tests {
    use super::*;
    #[test]
    fn same_second_edits_remain_visible_with_full_and_split_indexes() {
        use std::time::{Duration, SystemTime};
        let root = std::env::temp_dir().join(format!("veg-guest-racy-{}", std::process::id()));
        fs::create_dir(&root).unwrap();
        let source = root.join("main");
        git(&root, &["init", "-b", "main", source.to_str().unwrap()]).unwrap();
        git(&source, &["config", "core.trustctime", "false"]).unwrap();
        git(&source, &["config", "core.checkStat", "minimal"]).unwrap();
        let tracked = source.join("tracked");
        let stamp = SystemTime::UNIX_EPOCH + Duration::from_secs(1_700_000_000);
        let times = fs::FileTimes::new().set_modified(stamp);
        let set_time = |path: &Path| {
            fs::File::options()
                .write(true)
                .open(path)
                .unwrap()
                .set_times(times)
                .unwrap();
        };
        fs::write(&tracked, "before\n").unwrap();
        set_time(&tracked);
        git(&source, &["add", "."]).unwrap();
        git(
            &source,
            &[
                "-c",
                "user.name=Fixture",
                "-c",
                "user.email=fixture@example.invalid",
                "commit",
                "-m",
                "initial",
            ],
        )
        .unwrap();
        for (name, split) in [("full", false), ("split", true)] {
            fs::write(&tracked, "before\n").unwrap();
            set_time(&tracked);
            git(&source, &["add", "."]).unwrap();
            if split {
                git(&source, &["update-index", "--split-index"]).unwrap();
            }
            let admin = Path::new(&git(&source, &["rev-parse", "--absolute-git-dir"]).unwrap())
                .to_path_buf();
            for entry in fs::read_dir(&admin).unwrap() {
                let entry = entry.unwrap();
                if entry.file_name() == "index"
                    || entry
                        .file_name()
                        .to_string_lossy()
                        .starts_with("sharedindex.")
                {
                    set_time(&entry.path());
                }
            }
            // Same size and mtime as the indexed blob; only the index clock
            // makes Git re-read the content (ctime/inode checking is disabled).
            fs::write(&tracked, "after!\n").unwrap();
            set_time(&tracked);
            let prepared = Prepared::read(&source).unwrap();
            assert_eq!(prepared.index.modified, stamp);
            assert!(prepared.shared.iter().all(|(_, f)| f.modified == stamp));
            assert_eq!(
                git(&source, &["status", "--porcelain"]).unwrap(),
                " M tracked"
            );
            let target = root.join(name);
            output(Command::new("cp").args([
                "-a",
                source.to_str().unwrap(),
                target.to_str().unwrap(),
            ]))
            .unwrap();
            // Ordinary repositories have a directory here, managed snapshots a file.
            fs::remove_dir_all(target.join(".git")).unwrap();
            fs::write(target.join(".git"), "placeholder").unwrap();
            register(&source, &target, name, &prepared).unwrap();
            assert_eq!(
                git(&target, &["status", "--porcelain"]).unwrap(),
                " M tracked",
                "{name}"
            );
            assert!(git(&target, &["diff"]).unwrap().contains("+after!"));
        }
        fs::remove_dir_all(root).unwrap();
    }

    #[test]
    #[allow(clippy::too_many_lines)] // One Git lifecycle fixture, including rollback and captured state.
    fn snapshot_has_independent_branch_and_index_and_survives_prune() {
        let root = std::env::temp_dir().join(format!("veg-guest-git-{}", std::process::id()));
        fs::create_dir(&root).unwrap();
        let source = root.join("main");
        fs::create_dir(&source).unwrap();
        git(
            &root,
            &[
                "init",
                "--bare",
                "-b",
                "main",
                root.join("common").to_str().unwrap(),
            ],
        )
        .unwrap();
        git(
            &root,
            &[
                "--git-dir",
                root.join("common").to_str().unwrap(),
                "worktree",
                "add",
                "--orphan",
                "-b",
                "main",
                source.to_str().unwrap(),
            ],
        )
        .unwrap();
        fs::write(source.join("tracked"), "original").unwrap();
        git(&source, &["add", "."]).unwrap();
        git(
            &source,
            &[
                "-c",
                "user.name=Fixture",
                "-c",
                "user.email=fixture@example.invalid",
                "commit",
                "-m",
                "initial",
            ],
        )
        .unwrap();
        fs::write(source.join("tracked"), "staged").unwrap();
        git(&source, &["add", "."]).unwrap();
        fs::write(source.join("tracked"), "unstaged").unwrap();
        fs::write(source.join("untracked"), "untracked").unwrap();
        git(&source, &["update-index", "--split-index"]).unwrap();
        validate_source(&source).unwrap();
        let prepared = Prepared::read(&source).unwrap();
        let captured_head = prepared.head.clone();
        let target = root.join("feature");
        output(Command::new("cp").args(["-a", source.to_str().unwrap(), target.to_str().unwrap()]))
            .unwrap();
        // A copied .git symlink must not redirect the write into the source.
        fs::remove_file(target.join(".git")).unwrap();
        std::os::unix::fs::symlink(source.join(".git"), target.join(".git")).unwrap();
        // Source HEAD/index/shared index change after capture, before registration.
        git(&source, &["add", "tracked"]).unwrap();
        git(
            &source,
            &[
                "-c",
                "user.name=Fixture",
                "-c",
                "user.email=fixture@example.invalid",
                "commit",
                "-m",
                "later",
            ],
        )
        .unwrap();
        register(&source, &target, "feature", &prepared).unwrap();
        assert_eq!(git(&target, &["rev-parse", "HEAD"]).unwrap(), captured_head);
        for marker in [
            "MERGE_HEAD",
            "CHERRY_PICK_HEAD",
            "REVERT_HEAD",
            "BISECT_LOG",
            "rebase-merge",
            "rebase-apply",
            "info/sparse-checkout",
        ] {
            let dir = git(&source, &["rev-parse", "--absolute-git-dir"]).unwrap();
            let path = Path::new(&dir).join(marker);
            fs::create_dir_all(path.parent().unwrap()).unwrap();
            fs::write(&path, "fixture").unwrap();
            assert!(validate_source(&source).is_err(), "{marker}");
            fs::remove_file(path).unwrap();
        }
        let failed = root.join("failed");
        output(Command::new("cp").args(["-a", source.to_str().unwrap(), failed.to_str().unwrap()]))
            .unwrap();
        assert!(
            register_with(&source, &failed, "failed", &prepared, || Err(
                "injected after gitdir rewrite".into()
            ))
            .is_err()
        );
        assert!(!root.join("common/worktrees/failed").exists());
        assert!(!root.join(".register/failed").exists());
        assert!(git(&source, &["show-ref", "--verify", "refs/heads/failed"]).is_err());
        assert_eq!(git(&source, &["branch", "--show-current"]).unwrap(), "main");
        assert_eq!(
            git(&target, &["branch", "--show-current"]).unwrap(),
            "feature"
        );
        assert_eq!(
            git(&target, &["status", "--porcelain"]).unwrap(),
            "MM tracked\n?? untracked"
        );
        git(&source, &["worktree", "prune", "--expire", "now"]).unwrap();
        assert!(
            git(&source, &["worktree", "list", "--porcelain"])
                .unwrap()
                .contains(&format!("worktree {}\nHEAD", source.display()))
        );
        assert!(
            git(&source, &["worktree", "list"])
                .unwrap()
                .contains("[feature]")
        );
        assert!(register(&source, &root.join("other"), "feature", &prepared).is_err());
        fs::remove_dir_all(root).unwrap();
    }
}

fn replace_path(text: &str, source: &str, target: &str) -> String {
    let mut result = String::new();
    let mut cursor = 0;
    for (offset, _) in text.match_indices(source) {
        let end = offset + source.len();
        let before = text[..offset]
            .strip_suffix("file://")
            .unwrap_or(&text[..offset])
            .chars()
            .next_back();
        let after = text[end..].chars().next();
        let boundary = |c: char| c.is_whitespace() || "!\"'=:;()[]{}".contains(c);
        if before.is_none_or(boundary) && after.is_none_or(|c| c == '/' || boundary(c)) {
            result.push_str(&text[cursor..offset]);
            result.push_str(target);
            cursor = end;
        }
    }
    result.push_str(&text[cursor..]);
    result
}

/// Relocate generated Python/pnpm paths without reading package payloads.
/// # Errors
/// Returns an error if the filesystem cannot be updated.
pub fn relocate(tree: &Path, source: &Path) -> Result<(), String> {
    fn walk(
        path: &Path,
        tree: &Path,
        source: &Path,
        environment: bool,
        targets: &mut Vec<std::path::PathBuf>,
    ) -> Result<(), String> {
        for entry in fs::read_dir(path).map_err(|e| e.to_string())? {
            let entry = entry.map_err(|e| e.to_string())?;
            let kind = entry.file_type().map_err(|e| e.to_string())?;
            let path = entry.path();
            let name = entry.file_name();
            if kind.is_symlink() && environment {
                let link = fs::read_link(&path).map_err(|e| e.to_string())?;
                if let Ok(relative) = link.strip_prefix(source) {
                    fs::remove_file(&path).map_err(|e| e.to_string())?;
                    std::os::unix::fs::symlink(tree.join(relative), &path)
                        .map_err(|e| e.to_string())?;
                }
            } else if kind.is_dir() {
                if name == ".git" {
                    continue;
                }
                if cargo_target(&path) {
                    targets.push(path);
                    continue;
                }
                walk(
                    &path,
                    tree,
                    source,
                    environment || name == "node_modules" || name == ".venv",
                    targets,
                )?;
            } else if kind.is_file()
                && (environment
                    || name == ".pnp.cjs"
                    || name == ".pnp.loader.mjs"
                    || path
                        .parent()
                        .is_some_and(|p| p.file_name().is_some_and(|n| n == ".cargo")))
                && (path.components().any(|c| c.as_os_str() == ".bin")
                    || path.starts_with(tree.join(".venv/bin"))
                    || name == "pyvenv.cfg"
                    || name == "direct_url.json"
                    || name == "config.toml"
                    || name == "config"
                    || (name.to_string_lossy().starts_with("__editable__")
                        && name.to_string_lossy().ends_with("finder.py"))
                    || name == ".modules.yaml"
                    || name == "lock.yaml"
                    || name.to_string_lossy().starts_with(".pnpm-")
                    || name == ".pnp.cjs"
                    || name == ".pnp.loader.mjs"
                    || path
                        .extension()
                        .is_some_and(|n| n == "pth" || n == "egg-link"))
                && let Ok(text) = fs::read_to_string(&path)
            {
                let rewritten = replace_path(
                    &text,
                    source.to_str().ok_or("non UTF-8 source")?,
                    tree.to_str().ok_or("non UTF-8 target")?,
                );
                if text != rewritten {
                    fs::write(&path, rewritten).map_err(|e| e.to_string())?;
                    if name.to_string_lossy().starts_with("__editable__")
                        && name.to_string_lossy().ends_with("finder.py")
                    {
                        let cache = path.parent().ok_or("no finder parent")?.join("__pycache__");
                        if cache.is_dir() {
                            let stem = format!(
                                "{}.",
                                path.file_stem().ok_or("no finder stem")?.to_string_lossy()
                            );
                            for entry in fs::read_dir(cache).map_err(|e| e.to_string())? {
                                let entry = entry.map_err(|e| e.to_string())?;
                                if entry.file_name().to_string_lossy().starts_with(&stem)
                                    && entry.path().extension().is_some_and(|e| e == "pyc")
                                {
                                    fs::remove_file(entry.path()).map_err(|e| e.to_string())?;
                                }
                            }
                        }
                    }
                }
            }
        }
        Ok(())
    }
    let mut targets = Vec::new();
    walk(tree, tree, source, false, &mut targets)?;
    let packages = cargo_packages(tree)?;
    for target in targets {
        invalidate_target(&target, source.as_os_str().as_encoded_bytes(), &packages)?;
    }
    Ok(())
}

// ponytail: conservatively select every in-tree package, rather than parse Rust
// macros or build-script inputs. Registry packages remain warm (name collisions
// may over-invalidate). Cargo propagates dirty dependencies on the next build.
fn cargo_packages(tree: &Path) -> Result<std::collections::BTreeSet<String>, String> {
    fn walk(path: &Path, packages: &mut std::collections::BTreeSet<String>) -> Result<(), String> {
        let manifest = path.join("Cargo.toml");
        if manifest.is_file() {
            let bytes = fs::read(&manifest).map_err(|e| e.to_string())?;
            let text = String::from_utf8_lossy(&bytes);
            // A manifest that does not parse (templates, deliberately invalid
            // fixtures, a typo in progress) must not fail `new`, but units built
            // while it was valid may still be in the target: scan for its name.
            match toml::from_str::<toml::Value>(&text) {
                Ok(value) => {
                    if let Some(name) = value
                        .get("package")
                        .and_then(|p| p.get("name"))
                        .and_then(toml::Value::as_str)
                    {
                        packages.insert(name.to_owned());
                    }
                }
                Err(e) => {
                    eprintln!("veg-guest: unparsable {}: {e}", manifest.display());
                    packages.extend(scanned_package_name(&text));
                }
            }
        }
        walk_children(path, packages)
    }
    fn walk_children(
        path: &Path,
        packages: &mut std::collections::BTreeSet<String>,
    ) -> Result<(), String> {
        for entry in fs::read_dir(path).map_err(|e| e.to_string())? {
            let entry = entry.map_err(|e| e.to_string())?;
            if entry.file_type().map_err(|e| e.to_string())?.is_dir()
                && ![".git", "node_modules", ".venv"]
                    .iter()
                    .any(|n| entry.file_name() == *n)
                && !cargo_target(&entry.path())
            {
                walk(&entry.path(), packages)?;
            }
        }
        Ok(())
    }
    let mut packages = std::collections::BTreeSet::new();
    walk(tree, &mut packages)?;
    Ok(packages)
}

/// Best-effort `[package] name = "…"` from a manifest TOML cannot parse.
/// Over-invalidating only costs a rebuild.
fn scanned_package_name(text: &str) -> Option<String> {
    let mut in_package = false;
    for line in text.lines().map(str::trim) {
        if line.starts_with('[') {
            in_package = line == "[package]";
        } else if in_package {
            let Some((key, value)) = line.split_once('=') else {
                continue;
            };
            if key.trim() != "name" {
                continue;
            }
            let value = value.trim();
            let quote = value.chars().next().filter(|c| matches!(c, '"' | '\''))?;
            let name = value[1..].split(quote).next()?;
            return (!name.is_empty()).then(|| name.to_owned());
        }
    }
    None
}

fn package_unit(unit: &str, packages: &std::collections::BTreeSet<String>) -> bool {
    // Cargo names fingerprint directories <package-name>-<hash>, including
    // custom lib/bin names and every build-script/test/profile unit.
    unit.rsplit_once('-')
        .is_some_and(|(name, _)| packages.contains(name))
}

fn cargo_target(path: &Path) -> bool {
    let profile = |path: &Path| path.join(".fingerprint").is_dir() && path.join("deps").is_dir();
    (path.join("CACHEDIR.TAG").is_file() && path.join(".rustc_info.json").is_file())
        || profile(path)
        || profile(&path.join("debug"))
        || profile(&path.join("release"))
}

fn invalidate_target(
    path: &Path,
    source: &[u8],
    packages: &std::collections::BTreeSet<String>,
) -> Result<(), String> {
    if !path.exists() {
        return Ok(());
    }
    for entry in fs::read_dir(path).map_err(|e| e.to_string())? {
        let entry = entry.map_err(|e| e.to_string())?;
        if entry.file_type().map_err(|e| e.to_string())?.is_dir() {
            let path = entry.path();
            if entry.file_name() == ".fingerprint" {
                for unit in fs::read_dir(&path).map_err(|e| e.to_string())? {
                    let unit = unit.map_err(|e| e.to_string())?.path();
                    if !unit.is_dir() {
                        continue;
                    }
                    if package_unit(
                        &unit.file_name().ok_or("no unit name")?.to_string_lossy(),
                        packages,
                    ) {
                        fs::remove_dir_all(&unit).map_err(|e| e.to_string())?;
                        continue;
                    }
                    for meta in fs::read_dir(&unit).map_err(|e| e.to_string())? {
                        let meta = meta.map_err(|e| e.to_string())?;
                        if meta.file_name().to_string_lossy().starts_with("dep-")
                            || meta.path().extension().is_some_and(|e| e == "json")
                        {
                            let bytes = fs::read(meta.path()).map_err(|e| e.to_string())?;
                            if bytes.windows(source.len()).any(|w| w == source) {
                                fs::remove_dir_all(&unit).map_err(|e| e.to_string())?;
                                break;
                            }
                        }
                    }
                }
            } else if !["deps", "build", "incremental", "examples"]
                .iter()
                .any(|n| entry.file_name() == *n)
            {
                invalidate_target(&path, source, packages)?;
            }
        }
    }
    Ok(())
}

#[cfg(test)]
mod path_tests {
    use super::*;
    use std::os::unix::fs::symlink;
    #[test]
    fn replacement_respects_path_components() {
        assert_eq!(
            replace_path(
                "/workspace/x/main/a:/workspace/x/main2/a '/workspace/x/main' /other/workspace/x/main/a",
                "/workspace/x/main",
                "/new"
            ),
            "/new/a:/workspace/x/main2/a '/new' /other/workspace/x/main/a"
        );
    }
    #[test]
    fn virtualenv_scripts_and_internal_links_relocate_without_following_external_links() {
        let root = std::env::temp_dir().join(format!("veg-guest-path-{}", std::process::id()));
        fs::create_dir_all(root.join(".venv/bin")).unwrap();
        fs::create_dir(root.join("node_modules")).unwrap();
        fs::write(
            root.join(".venv/bin/pip"),
            "#!/workspace/repo/main/.venv/bin/python\n",
        )
        .unwrap();
        fs::write(
            root.join(".venv/pyvenv.cfg"),
            "command = /workspace/repo/main/.venv\n",
        )
        .unwrap();
        symlink(
            "/workspace/repo/main/node_modules/.pnpm/pkg",
            root.join("node_modules/pkg"),
        )
        .unwrap();
        symlink("/usr/bin/python3", root.join(".venv/bin/python")).unwrap();
        symlink("/nonexistent/external", root.join("node_modules/external")).unwrap();
        fs::create_dir_all(root.join("packages/nested/node_modules/.bin")).unwrap();
        fs::write(
            root.join("packages/nested/node_modules/.bin/tool"),
            "NODE_PATH=/workspace/repo/main/node_modules:/workspace/repo/main2/node_modules",
        )
        .unwrap();
        fs::write(
            root.join("node_modules/.pnpm-workspace-state-v1.json"),
            r#"{"projects":{"/workspace/repo/main/packages/nested":{}}}"#,
        )
        .unwrap();
        fs::create_dir_all(root.join(".venv/__pycache__")).unwrap();
        fs::write(
            root.join(".venv/__pycache__/__editable___pkg_finder.cpython-314.pyc"),
            b"stale mapping",
        )
        .unwrap();
        fs::create_dir_all(root.join(".cargo")).unwrap();
        fs::write(
            root.join(".cargo/config.toml"),
            "[build]\ntarget-dir = '/workspace/repo/main/custom-cache'\n",
        )
        .unwrap();
        for name in ["__editable___pkg_finder.py", "direct_url.json"] {
            fs::write(root.join(".venv").join(name), r#"{"MAPPING":"/workspace/repo/main/pkg", "url":"file:///workspace/repo/main/pkg"}"#).unwrap();
        }
        relocate(&root, Path::new("/workspace/repo/main")).unwrap();
        assert!(
            !root
                .join(".venv/__pycache__/__editable___pkg_finder.cpython-314.pyc")
                .exists()
        );
        assert!(
            fs::read_to_string(root.join(".cargo/config.toml"))
                .unwrap()
                .contains(&format!("'{}/custom-cache'", root.display()))
        );
        for name in ["__editable___pkg_finder.py", "direct_url.json"] {
            let text = fs::read_to_string(root.join(".venv").join(name)).unwrap();
            assert!(!text.contains("/workspace/repo/main/"), "{name}: {text}");
            assert!(text.contains(&format!("file://{}/pkg", root.display())));
        }
        assert!(
            !fs::read_to_string(root.join("node_modules/.pnpm-workspace-state-v1.json"))
                .unwrap()
                .contains("/workspace/repo/main")
        );
        assert_eq!(
            fs::read_to_string(root.join("packages/nested/node_modules/.bin/tool")).unwrap(),
            format!(
                "NODE_PATH={}/node_modules:/workspace/repo/main2/node_modules",
                root.display()
            )
        );
        assert_eq!(
            fs::read_to_string(root.join(".venv/bin/pip")).unwrap(),
            format!("#!{}/.venv/bin/python\n", root.display())
        );
        assert_eq!(
            fs::read_link(root.join("node_modules/pkg")).unwrap(),
            root.join("node_modules/.pnpm/pkg")
        );
        assert_eq!(
            fs::read_link(root.join(".venv/bin/python")).unwrap(),
            Path::new("/usr/bin/python3")
        );
        fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn cargo_selects_all_in_tree_packages_but_keeps_registry_units() {
        let root = std::env::temp_dir().join(format!("veg-guest-packages-{}", std::process::id()));
        for name in ["manifest-dir", "build-script", "dependent", "plain"] {
            let package = root.join(name);
            fs::create_dir_all(&package).unwrap();
            fs::write(
                package.join("Cargo.toml"),
                format!("[package]\nname='{name}'\nversion='0.1.0'\n"),
            )
            .unwrap();
        }
        for name in ["node_modules", ".venv", "target"] {
            let path = root.join(name);
            fs::create_dir_all(&path).unwrap();
            fs::write(path.join("Cargo.toml"), "[package]\nname='registry'\n").unwrap();
        }
        let fingerprints = root.join("target/debug/.fingerprint");
        fs::create_dir_all(root.join("target/debug/deps")).unwrap();
        for unit in [
            "manifest-dir-123",
            "build-script-456",
            "dependent-789",
            "plain-abc",
            "registry-def",
            "plain-extra-012",
        ] {
            fs::create_dir_all(fingerprints.join(unit)).unwrap();
            fs::write(
                fingerprints.join(unit).join("dep-lib-custom_name"),
                b"src/lib.rs\0",
            )
            .unwrap();
        }
        // An unparsable manifest (e.g. a cargo-generate template) is skipped,
        // and valid packages below it are still found.
        fs::create_dir_all(root.join("template/nested")).unwrap();
        fs::write(
            root.join("template/Cargo.toml"),
            "[package]\nname = \"{{project-name}}\"\n{% if x %}\n",
        )
        .unwrap();
        fs::write(
            root.join("template/nested/Cargo.toml"),
            "[package]\nname='nested'\nversion='0.1.0'\n",
        )
        .unwrap();
        // A manifest broken elsewhere still yields its readable package name.
        fs::create_dir_all(root.join("broken")).unwrap();
        fs::write(
            root.join("broken/Cargo.toml"),
            "[package]\nname = 'broken'\nversion = '0.1.0'\n[dependencies\n",
        )
        .unwrap();
        fs::create_dir_all(fingerprints.join("broken-345")).unwrap();
        fs::write(
            fingerprints.join("broken-345/dep-lib-broken"),
            b"src/lib.rs\0",
        )
        .unwrap();
        let packages = cargo_packages(&root).unwrap();
        // The template's placeholder name matches no fingerprint directory.
        assert!(packages.contains("broken") && packages.contains("nested"));
        assert!(packages.contains("{{project-name}}"));
        assert_eq!(packages.len(), 7);
        relocate(&root, Path::new("/workspace/repo/main")).unwrap();
        for unit in [
            "manifest-dir-123",
            "build-script-456",
            "dependent-789",
            "plain-abc",
            "broken-345",
        ] {
            assert!(!fingerprints.join(unit).exists(), "{unit}");
        }
        assert!(fingerprints.join("registry-def").exists());
        assert!(fingerprints.join("plain-extra-012").exists());
        fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn cargo_only_invalidates_units_with_source_paths() {
        let root = std::env::temp_dir().join(format!("veg-guest-cargo-{}", std::process::id()));
        for directory in [
            "target",
            "fuzz/target",
            "xtask/target",
            "configured-cache",
            "env-cache",
            "custom-layout",
        ] {
            let target = root.join(directory);
            let profile = if ["configured-cache", "custom-layout"].contains(&directory) {
                "custom"
            } else {
                "debug"
            };
            let fingerprints = target.join(profile).join(".fingerprint");
            fs::create_dir_all(target.join(profile).join("deps")).unwrap();
            for unit in ["safe", "outside", "script"] {
                fs::create_dir_all(fingerprints.join(unit)).unwrap();
            }
            if !["xtask/target", "custom-layout"].contains(&directory) {
                fs::write(
                    target.join("CACHEDIR.TAG"),
                    "Signature: 8a477f597d28d172789f06886806bc55\n",
                )
                .unwrap();
                fs::write(target.join(".rustc_info.json"), "{}").unwrap();
            }
            fs::write(fingerprints.join("safe/dep-lib-safe"), b"src/lib.rs\0").unwrap();
            fs::write(
                fingerprints.join("outside/dep-bin-outside"),
                b"\0/workspace/repo/main/fuzz/src/../../README.md\0",
            )
            .unwrap();
            fs::write(
                fingerprints.join("script/run-build-script.json"),
                r#"{"path":"/workspace/repo/main/input"}"#,
            )
            .unwrap();
        }
        fs::write(
            root.join("fuzz/Cargo.toml"),
            "[workspace]\n[package]\nname='nested'\nversion='0.1.0'\n",
        )
        .unwrap();
        // A directory name alone must not turn arbitrary repo data into a cache.
        fs::create_dir_all(root.join("ordinary/.fingerprint/keep")).unwrap();
        fs::write(
            root.join("ordinary/.fingerprint/keep/dep-data"),
            b"/workspace/repo/main/input",
        )
        .unwrap();
        // Exercise production discovery during relocation, then its public scanner.
        relocate(&root, Path::new("/workspace/repo/main")).unwrap();

        for directory in [
            "target/debug",
            "fuzz/target/debug",
            "xtask/target/debug",
            "configured-cache/custom",
            "env-cache/debug",
            "custom-layout/custom",
        ] {
            let fingerprints = root.join(directory).join(".fingerprint");
            assert!(fingerprints.join("safe/dep-lib-safe").exists());
            assert!(!fingerprints.join("outside").exists());
            assert!(!fingerprints.join("script").exists());
        }
        assert!(root.join("ordinary/.fingerprint/keep/dep-data").exists());
        fs::remove_dir_all(root).unwrap();
    }
}

/// Refuse nested subvolumes: btrfs snapshots do not include their contents.
/// # Errors
/// Returns an error for a nested subvolume or unreadable directory.
pub fn validate_tree(source: &Path) -> Result<(), String> {
    use std::os::unix::fs::MetadataExt;
    for entry in fs::read_dir(source).map_err(|e| e.to_string())? {
        let entry = entry.map_err(|e| e.to_string())?;
        if entry.file_type().map_err(|e| e.to_string())?.is_dir() {
            let metadata = entry.metadata().map_err(|e| e.to_string())?;
            if metadata.ino() == 256 {
                return Err(format!(
                    "nested subvolume is not supported: {}",
                    entry.path().display()
                ));
            }
            validate_tree(&entry.path())?;
        }
    }
    Ok(())
}
