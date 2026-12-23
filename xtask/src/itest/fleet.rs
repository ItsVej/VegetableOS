//! A disposable fleet in Docker/KVM: one hub and two members, broken on purpose.
use super::{commit, directory, execute, iso_path, lock, output, validate_iso_args, workspace};
use std::{fs, path::Path, process::Command};

const IMAGE: &str = "vegetableos-itest:fleet";
/// The same, with a Debian PC for the drill that adds one.
const PC_IMAGE: &str = "vegetableos-itest:fleet-pc";
const BUILDER: &str = "vegetableos-itest:fleet-builder";
const USAGE: &str = "usage: cargo xtask itest fleet create [--iso <path>]
       cargo xtask itest fleet image <name> <docker tag> [--iso <path>]
       cargo xtask itest fleet drill [--image=<name>] [--to=<name>] <drill>...
       cargo xtask itest fleet open [--image=<name>]

  create  Install three machines from one stick and enrol them. Drills use throwaway copies.
          Run it from the checkout of the last release to start drills from there.
  image   Export an image, such as veg:dev from `cargo xtask image`, as an update for the fleet.
          The hub-rebuilt and pc drills also need its ISO, from `cargo xtask iso`.
  drill   Break the fleet and watch it recover. --image updates it first.
          Update drills offer --to as a signed release, or --image again without it.
          Drills are the functions in xtask/itest/fleet/drills.py.
          The soak drill takes SOAK_HOURS (72) and SOAK_SEED (72) from the environment.
  open    Keep a fleet running and serve its Canopy at https://127.0.0.1:8443/bench/sign-in
          for a browser that resolves vegos.example.com to it (see docs/dev-bench.md).
Results: target/itest/fleet/drills/<drill>-<image>/result.json. Nothing leaves the container.";

fn docker(args: &[&str], root: &Path) -> Result<(), String> {
    execute(Command::new("docker").current_dir(root).args(args))
}
fn owner() -> Result<String, String> {
    Ok(format!(
        "{}:{}",
        output(Command::new("id").arg("-u"))?,
        output(Command::new("id").arg("-g"))?
    ))
}
fn bench(root: &Path, out: &Path, args: &[String]) -> Result<(), String> {
    let pc = args.iter().any(|a| a == "pc");
    let mount = |from: &Path, to: &str| format!("type=bind,src={},dst={to}", from.display());
    execute(
        Command::new("docker")
            .args(["run", "--rm", "--init", "--network", "none"])
            // The machines' own LAN lives inside this container; its shells use vsock.
            .args([
                "--cap-add",
                "NET_ADMIN",
                "--security-opt",
                "seccomp=unconfined",
            ])
            .args(["--device", "/dev/kvm", "--device", "/dev/net/tun"])
            .args(["--device", "/dev/vhost-vsock"])
            .args(["--env", &format!("OWNER={}", owner()?)])
            .args([
                "--env",
                "PYTHONDONTWRITEBYTECODE=1",
                "--env",
                "PYTHONUNBUFFERED=1",
            ])
            .args(["--env", "SOAK_HOURS", "--env", "SOAK_SEED"])
            .args(commit(root)?.map(|c| format!("--env=COMMIT={c}")))
            .args(["--mount", &mount(out, "/work")])
            .args([
                "--mount",
                &format!(
                    "{},readonly",
                    mount(&root.join("xtask/itest/fleet"), "/suite")
                ),
            ])
            .args([
                if pc { PC_IMAGE } else { IMAGE },
                "python3",
                "/suite/bench.py",
            ])
            .args(args),
    )
}
/// What drills need to act as the owner of an image: this checkout's `veg` command, and its hub
/// with the bench-only Access key source, which refuses to run outside a virtual machine.
fn owner_programs(root: &Path, out: &Path, image: &str) -> Result<(), String> {
    docker(
        &[
            "build",
            "--target",
            "node",
            "-t",
            BUILDER,
            "-f",
            "image/Containerfile",
            ".",
        ],
        root,
    )?;
    let target = directory(&out.join("build"), root)?;
    execute(
        Command::new("docker")
            .args(["run", "--rm", "--user", &owner()?, "--env", "HOME=/tmp"])
            .args([
                "--env",
                "CARGO_HOME=/build/cargo",
                "--env",
                "CARGO_TARGET_DIR=/build/target",
            ])
            .arg("--mount")
            .arg(format!("type=bind,src={},dst=/build", target.display()))
            // The image's own source leaves out what only the command line needs.
            .arg("--mount")
            .arg(format!(
                "type=bind,src={},dst=/src,readonly",
                root.display()
            ))
            .args([
                BUILDER,
                "cargo",
                "build",
                "--locked",
                "-p",
                "veg-hub",
                "-p",
                "veg-cli",
                "--profile",
                "drill",
            ])
            .args(["--config", "profile.drill.inherits=\"release\""])
            .args(["--config", "profile.drill.debug-assertions=true"]),
    )?;
    let files = directory(&out.join("files"), root)?;
    for (program, name) in [("veg-hub", "veg-hub-drill"), ("veg", "veg")] {
        fs::copy(
            target.join("target/drill").join(program),
            files.join(format!("{name}-{image}")),
        )
        .map_err(|e| e.to_string())?;
    }
    Ok(())
}
fn create(root: &Path, out: &Path, iso: &[String]) -> Result<(), String> {
    let iso = iso_path(root, iso)?;
    let (_, sha256) =
        veg_common::release::checksum(fs::File::open(&iso).map_err(|e| e.to_string())?)?;
    // An update must start from what the caller named, not from what an earlier run left here.
    let (stick, source) = (out.join("stick.img"), out.join("stick.iso.sha256"));
    if stick.exists() && fs::read_to_string(&source).ok().as_deref() != Some(&*sha256) {
        return Err(format!(
            "the machines in {0} come from another installer; remove stick.img, installed and base there first",
            out.display()
        ));
    }
    owner_programs(root, out, "base")?;
    bench(root, out, &["prepare".into()])?;
    if !stick.exists() {
        fs::write(&source, &sha256).map_err(|e| e.to_string())?;
        execute(
            Command::new("cargo")
                .current_dir(root)
                .args([
                    "run",
                    "--locked",
                    "-p",
                    "veg-cli",
                    "--",
                    "iso",
                    "personalize",
                    "--iso",
                ])
                .arg(iso)
                .arg("--config")
                .arg(out.join("fleet.toml"))
                .arg("--out")
                .arg(&stick),
        )?;
    }
    bench(root, out, &["create".into()])
}
fn export(root: &Path, out: &Path, name: &str, tag: &str, iso: &[String]) -> Result<(), String> {
    if !name
        .bytes()
        .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-')
    {
        return Err("image names use a-z, 0-9 and -".into());
    }
    owner_programs(root, out, name)?;
    let images = directory(&out.join("images"), root)?;
    let archive = images.join(format!("{name}.tar"));
    let layout = directory(&images.join(name), root)?;
    execute(
        Command::new("docker")
            .args(["save", "-o"])
            .arg(&archive)
            .arg(tag),
    )?;
    execute(
        Command::new("tar")
            .arg("-xf")
            .arg(&archive)
            .arg("-C")
            .arg(&layout),
    )?;
    fs::remove_file(archive).map_err(|e| e.to_string())?;
    if !iso.is_empty() {
        let copy = directory(&out.join("isos"), root)?.join(format!("{name}.iso"));
        fs::copy(iso_path(root, iso)?, copy).map_err(|e| e.to_string())?;
    }
    Ok(())
}
/// The fleet's container has no network. A second one, on loopback, shows its hub to a browser.
fn open(root: &Path, out: &Path, args: &[String]) -> Result<(), String> {
    let window = output(
        Command::new("docker")
            .args(["run", "--detach", "--rm", "--init"])
            .args(["--security-opt", "seccomp=unconfined"]) // For vsock.
            .args(["--publish", "127.0.0.1:8443:8443"])
            .args(["--env", "PYTHONDONTWRITEBYTECODE=1", "--mount"])
            .arg(format!(
                "type=bind,src={},dst=/work,readonly",
                out.display()
            ))
            .arg("--mount")
            .arg(format!(
                "type=bind,src={},dst=/suite,readonly",
                root.join("xtask/itest/fleet").display()
            ))
            .args([IMAGE, "python3", "/suite/canopy.py", "/work"]),
    )?;
    let fleet = bench(root, out, args);
    docker(&["rm", "--force", window.trim()], root)?;
    fleet
}

pub fn run(args: &[String]) -> Result<(), String> {
    let known = match args.first().map(String::as_str) {
        Some("create") => validate_iso_args(&args[1..]).is_ok(),
        Some("image") => args.len() >= 3 && validate_iso_args(&args[3..]).is_ok(),
        Some("open") => args.len() <= 2,
        Some("drill") => args.iter().skip(1).any(|a| !a.starts_with("--")),
        _ => false,
    };
    if !known {
        return Err(USAGE.into());
    }
    let root = workspace()?;
    let out = directory(&root.join("target/itest/fleet"), &root)?;
    let _lock = lock(&out)?;
    docker(
        &[
            "build",
            "-q",
            "-t",
            IMAGE,
            "-f",
            "xtask/itest/fleet/Containerfile",
            "xtask/itest/fleet",
        ],
        &root,
    )?;
    if args.iter().any(|a| a == "pc") {
        docker(
            &[
                "build",
                "-q",
                "-t",
                PC_IMAGE,
                "-f",
                "xtask/itest/fleet/Containerfile.pc",
                "xtask/itest/fleet",
            ],
            &root,
        )?;
    }
    match args[0].as_str() {
        "create" => create(&root, &out, &args[1..]),
        "image" => export(&root, &out, &args[1], &args[2], &args[3..]),
        "open" => open(&root, &out, args),
        _ => bench(&root, &out, args),
    }
}
