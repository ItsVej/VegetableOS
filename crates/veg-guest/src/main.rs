use serde::Serialize;
use std::os::unix::fs::MetadataExt;
use std::{
    env, fs,
    path::{Path, PathBuf},
    process::{Command, ExitCode},
    time::Instant,
};
use veg_guest::{
    Prepared, git, output, register, relocate, validate_name, validate_source, validate_tree,
};

const USAGE: &str = "veg-guest 0.1.0\nusage: veg-guest worktree init <repository> | new <name> [--from <worktree>] [--json] | list [--json] | rm <name> [--force]";

fn text(path: &Path) -> Result<&str, String> {
    path.to_str().ok_or_else(|| "non UTF-8 path".into())
}
fn btrfs(args: &[&str]) -> Result<String, String> {
    output(Command::new("btrfs").arg("subvolume").args(args))
}
fn subvolume(path: &Path) -> Result<(), String> {
    let meta = fs::symlink_metadata(path).map_err(|e| e.to_string())?;
    // Inode 256 is a btrfs subvolume root. Unlike `subvolume show`, stat and
    // findmnt do not perform a privileged B-tree search on the entire volume.
    if !meta.is_dir()
        || meta.ino() != 256
        || output(Command::new("findmnt").args(["-rn", "-T", text(path)?, "-o", "FSTYPE"]))?
            != "btrfs"
    {
        return Err("worktree must be a btrfs subvolume, not a directory or symlink".into());
    }
    Ok(())
}

fn repository() -> Result<PathBuf, String> {
    let cwd = env::current_dir().map_err(|e| e.to_string())?;
    let common = fs::canonicalize(git(
        &cwd,
        &["rev-parse", "--path-format=absolute", "--git-common-dir"],
    )?)
    .map_err(|e| e.to_string())?;
    let root = common.parent().ok_or("no repository parent")?;
    if root.parent() != Some(Path::new("/workspace"))
        || common.file_name().is_none_or(|n| n != ".git")
        || fs::read_to_string(root.join(".veg-worktrees"))
            .ok()
            .as_deref()
            != Some("1\n")
    {
        return Err("run inside a repository created by veg-guest worktree init".into());
    }
    Ok(root.to_path_buf())
}
fn lock(root: &Path) -> Result<fs::File, String> {
    let file = fs::OpenOptions::new()
        .create(true)
        .truncate(false)
        .write(true)
        .open(root.join(".lock"))
        .map_err(|e| e.to_string())?;
    file.try_lock()
        .map_err(|e| format!("worktree operation already in progress: {e}"))?;
    Ok(file)
}
#[derive(Debug, Serialize)]
struct Worktree {
    name: String,
    path: String,
    head: String,
    branch: String,
}
fn row(path: &Path) -> Result<Worktree, String> {
    Ok(Worktree {
        name: path
            .file_name()
            .ok_or("no name")?
            .to_string_lossy()
            .into_owned(),
        path: text(path)?.into(),
        head: git(path, &["rev-parse", "HEAD"])?,
        branch: git(path, &["branch", "--show-current"])?,
    })
}
fn emit(rows: &[Worktree], json: bool, elapsed: Option<f64>) -> Result<(), String> {
    if json {
        println!(
            "{}",
            serde_json::to_string(
                &serde_json::json!({"schema_version":1,"worktrees":rows,"elapsed_seconds":elapsed})
            )
            .map_err(|e| e.to_string())?
        );
    } else {
        for r in rows {
            println!("{}\t{}\t{}\t{}", r.name, r.path, r.branch, r.head);
        }
    }
    Ok(())
}
#[allow(clippy::too_many_lines)] // Command dispatch is kept together.
fn run() -> Result<(), String> {
    let args: Vec<_> = env::args().skip(1).collect();
    if args == ["mcp"] {
        return veg_guest::mcp::serve(std::io::stdin().lock(), std::io::stdout().lock());
    }
    if args == ["--version"] {
        println!("veg-guest 0.1.0");
        return Ok(());
    }
    if args.is_empty() || args == ["--help"] {
        println!("{USAGE}");
        return Ok(());
    }
    if args.first().is_none_or(|a| a != "worktree") {
        return Err(USAGE.into());
    }
    let args = &args[1..];
    if let [action, name] = args
        && action == "init"
    {
        validate_name(name)?;
        let root = Path::new("/workspace").join(name);
        fs::create_dir(&root).map_err(|e| e.to_string())?;
        let _lock = lock(&root)?;
        let main = root.join("main");
        btrfs(&["create", text(&main)?])?;
        git(
            &root,
            &["init", "--bare", "-b", "main", text(&root.join(".git"))?],
        )?;
        git(
            &root,
            &[
                "--git-dir",
                text(&root.join(".git"))?,
                "worktree",
                "add",
                "--orphan",
                "-b",
                "main",
                text(&main)?,
            ],
        )?;
        fs::write(root.join(".veg-worktrees"), "1\n").map_err(|e| e.to_string())?;
        println!("{}", main.display());
        return Ok(());
    }
    let root = repository()?;
    let _lock = lock(&root)?;
    let main = root.join("main");
    match args.first().map(String::as_str) {
        Some("list") if args.len() == 1 || args == ["list", "--json"] => {
            if root.join(".register").exists() {
                for entry in fs::read_dir(root.join(".register")).map_err(|e| e.to_string())? {
                    let entry = entry.map_err(|e| e.to_string())?;
                    eprintln!(
                        "veg-guest: incomplete registration: {}",
                        entry.path().display()
                    );
                }
            }
            let list = git(&main, &["worktree", "list", "--porcelain"])?;
            let mut rows = Vec::new();
            for record in list.split("\n\n") {
                if record.lines().any(|line| line == "bare") {
                    continue;
                }
                let field = |prefix: &str| {
                    record
                        .lines()
                        .find_map(|line| line.strip_prefix(prefix))
                        .ok_or("invalid Git worktree listing")
                };
                let path = Path::new(field("worktree ")?);
                if path.starts_with(root.join(".register")) {
                    continue;
                }
                if path.parent() != Some(root.as_path()) {
                    return Err("unexpected worktree outside managed layout".into());
                }
                rows.push(Worktree {
                    name: path
                        .file_name()
                        .ok_or("missing name")?
                        .to_string_lossy()
                        .into_owned(),
                    path: text(path)?.into(),
                    head: field("HEAD ")?.into(),
                    branch: field("branch refs/heads/").unwrap_or("").into(),
                });
            }
            emit(&rows, args.len() == 2, None)
        }
        Some("new") if args.len() >= 2 => {
            let started = Instant::now();
            let name = &args[1];
            validate_name(name)?;
            let mut from = "main";
            let mut json = false;
            let mut options = args[2..].iter();
            while let Some(option) = options.next() {
                match option.as_str() {
                    "--json" if !json => json = true,
                    "--from" if from == "main" => {
                        from = options.next().ok_or("--from requires a name")?;
                    }
                    _ => return Err(USAGE.into()),
                }
            }
            if from != "main" {
                validate_name(from)?;
            }
            let source = root.join(from);
            let target = root.join(name);
            subvolume(&source)?;
            let expected_gitdir = root.join(".git/worktrees").join(from);
            if Path::new(&git(&source, &["rev-parse", "--absolute-git-dir"])?) != expected_gitdir
                || Path::new(&git(
                    &source,
                    &["rev-parse", "--path-format=absolute", "--git-common-dir"],
                )?) != root.join(".git")
            {
                return Err("source is not a registered worktree of this repository".into());
            }
            validate_tree(&source)?;
            if root
                .join(".git/worktrees")
                .join(name)
                .symlink_metadata()
                .is_ok()
                || root.join(".register").join(name).symlink_metadata().is_ok()
            {
                return Err(
                    "stale worktree registration exists; inspect with git worktree list/prune"
                        .into(),
                );
            }
            if target.symlink_metadata().is_ok() {
                return Err("destination already exists".into());
            }
            validate_source(&source)?;
            if git(
                &source,
                &["show-ref", "--verify", &format!("refs/heads/{name}")],
            )
            .is_ok()
            {
                return Err("branch already exists; choose a new name".into());
            }
            // Submodules and nested subvolumes are not recursively snapshotted.
            if source.join(".gitmodules").exists() {
                return Err("submodules are not supported".into());
            }
            // Capture Git state immediately before the snapshot ioctl. Callers
            // must still quiesce writers: Git and btrfs are not one transaction.
            let prepared = Prepared::read(&source)?;
            btrfs(&["snapshot", text(&source)?, text(&target)?])?;
            let result = relocate(&target, &source)
                .and_then(|()| register(&source, &target, name, &prepared));
            if let Err(error) = result {
                btrfs(&["delete", text(&target)?])
                    .map_err(|cleanup| format!("{error}; cleanup failed: {cleanup}"))?;
                return Err(error);
            }
            emit(
                &[row(&target)?],
                json,
                Some(started.elapsed().as_secs_f64()),
            )
        }
        Some("rm") if args.len() == 2 || args.len() == 3 && args[2] == "--force" => {
            let name = &args[1];
            validate_name(name)?;
            let path = root.join(name);
            subvolume(&path)?;
            let gitdir = PathBuf::from(git(&path, &["rev-parse", "--absolute-git-dir"])?);
            if gitdir != root.join(".git/worktrees").join(name) {
                return Err("unexpected Git metadata path".into());
            }
            if gitdir.join("locked").exists() {
                return Err("worktree is locked".into());
            }
            if args.len() != 3
                && !git(&path, &["status", "--porcelain", "--untracked-files=all"])?.is_empty()
            {
                return Err("worktree has uncommitted changes; use --force".into());
            }
            btrfs(&["delete", text(&path)?])?;
            fs::remove_dir_all(gitdir).map_err(|e| {
                format!("subvolume removed; remove stale Git metadata manually: {e}")
            })?;
            println!("removed {name}; branch retained");
            Ok(())
        }
        _ => Err(USAGE.into()),
    }
}
fn main() -> ExitCode {
    match run() {
        Ok(()) => ExitCode::SUCCESS,
        Err(e) => {
            eprintln!("veg-guest: {e}");
            ExitCode::FAILURE
        }
    }
}
