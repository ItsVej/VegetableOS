//! What was tested before a signature: one small JSON record per run, for one exact image.
use super::output;
use serde_json::{Value, json};
use std::{
    fs,
    path::{Path, PathBuf},
    process::Command,
};
use veg_common::release::Manifest;

/// `gate` is `mise run check`, `installer` is `cargo xtask itest installer`; the rest are drills
/// from `cargo xtask itest fleet`.
/// A soak takes days, so it counts when it ran but is not required.
const REQUIRED: [&str; 16] = [
    "gate",
    "certificates",
    "hub-hang",
    "hub-lost",
    "hub-rebuilt",
    "installer",
    "lost-passkey",
    "machine-returns",
    "pc",
    "pc-added",
    "power-cuts",
    "update",
    "update-bad-network",
    "update-broken-boot",
    "update-broken-hub",
    "update-broken-member",
];
/// Drills that install a machine. They count only for the exact installer that is signed.
const INSTALL: [&str; 4] = ["hub-rebuilt", "installer", "pc", "pc-added"];
pub(super) const FILE: &str = "evidence.json";

/// The image as machines boot it, and the commit it was built from.
pub(super) struct Image {
    pub digest: String,
    pub commit: String,
}
pub(super) fn image(reference: &str) -> Result<Image, String> {
    // Docker may wrap the image in an index. Machines report the manifest inside it.
    let found = output(Command::new("docker").args([
        "image",
        "inspect",
        "--platform",
        "linux/amd64",
        "--format",
        "{{json .}}",
        reference,
    ]))?;
    let found: Value = serde_json::from_str(&found).map_err(|e| e.to_string())?;
    let text = |value: &Value, what: &str| {
        value
            .as_str()
            .map(str::to_owned)
            .ok_or_else(|| format!("{reference} has no {what}"))
    };
    Ok(Image {
        digest: text(
            &found["Descriptor"]["digest"],
            "manifest digest; Docker needs its containerd image store",
        )?,
        commit: text(
            &found["Config"]["Labels"]["org.opencontainers.image.revision"],
            "org.opencontainers.image.revision label",
        )?,
    })
}
/// Run the full check on the commit the image was built from, and record the result.
pub(super) fn gate(reference: &str) -> Result<(), String> {
    let root = crate::image::workspace_root();
    let image = image(reference)?;
    let git = |args: &[&str]| output(Command::new("git").current_dir(&root).args(args));
    if git(&["rev-parse", "HEAD"])? != image.commit || !git(&["status", "--porcelain"])?.is_empty()
    {
        return Err(format!(
            "check out {} without local changes: {reference} was built from it",
            image.commit
        ));
    }
    let folder = root.join("target/itest/gate");
    fs::create_dir_all(&folder).map_err(|e| e.to_string())?;
    // An interrupted check must not leave the previous one's result.
    match fs::remove_file(folder.join("result.json")) {
        Err(e) if e.kind() != std::io::ErrorKind::NotFound => return Err(e.to_string()),
        _ => {}
    }
    let started = super::now()?;
    let passed = Command::new("mise")
        .args(["run", "check"])
        .current_dir(&root)
        .status()
        .map_err(|e| e.to_string())?
        .success();
    let record = json!({
        "drill": "gate",
        "digest": image.digest,
        "commit": image.commit,
        "started": started,
        "result": if passed { "pass" } else { "fail" },
    });
    write(&folder.join("result.json"), &record)?;
    if passed {
        Ok(())
    } else {
        Err("mise run check failed".into())
    }
}
/// The records below a `target/itest` folder that are about this image. The installer's own suite
/// knows only the ISO that it ran.
pub(super) fn collect(itest: &Path, digest: &str) -> Result<Value, String> {
    let mut files = ["gate", "installer"]
        .map(|d| itest.join(d).join("result.json"))
        .to_vec();
    if let Ok(drills) = fs::read_dir(itest.join("fleet/drills")) {
        files.extend(drills.flatten().map(|d| d.path().join("result.json")));
    }
    files.sort();
    let mut runs = Vec::new();
    for file in files.iter().filter(|f| f.exists()) {
        let run: Value = fs::read(file)
            .map_err(|e| e.to_string())
            .and_then(|b| serde_json::from_slice(&b).map_err(|e| e.to_string()))
            .map_err(|e| format!("{}: {e}", file.display()))?;
        if run["digest"] == digest || run["drill"] == "installer" {
            runs.push(run);
        }
    }
    Ok(json!({ "runs": runs }))
}
/// Why this evidence is not enough for this release; empty when it is.
fn problems(evidence: &Value, m: &Manifest) -> Vec<String> {
    let runs = evidence["runs"].as_array().map_or(&[][..], Vec::as_slice);
    let about = |run: &&Value| {
        (run["digest"] == *m.image.digest || run["drill"] == "installer")
            // A drill from other sources may ask less than this release's.
            && run["commit"] == *m.commit
            && (run["iso"].is_null() || run["iso"] == *m.iso.sha256)
            // The others start on the image itself. This one shows that the last release can get there.
            && (run["drill"] != "update" || run["image"] == "base" && run["from"].is_string())
            && run["started"].is_string()
    };
    // Only the newest run of each drill counts, so a later failure is not hidden.
    let newest = |drill: &str| {
        runs.iter()
            .filter(about)
            .filter(|r| r["drill"] == drill)
            .max_by_key(|r| r["started"].as_str())
    };
    let mut drills: Vec<_> = runs.iter().filter_map(|r| r["drill"].as_str()).collect();
    drills.extend(REQUIRED);
    drills.sort_unstable();
    drills.dedup();
    drills
        .into_iter()
        .filter_map(|drill| match newest(drill) {
            Some(run) if run["result"] == "pass" => (INSTALL.contains(&drill)
                && run["iso"].is_null())
            .then(|| format!("{drill} does not say which installer it used")),
            Some(_) => Some(format!("{drill} failed")),
            None => REQUIRED
                .contains(&drill)
                .then(|| format!("{drill} did not run on this build")),
        })
        .collect()
}
fn path(dir: &Path) -> PathBuf {
    dir.join(FILE)
}
pub(super) fn read(dir: &Path) -> Result<Value, String> {
    fs::read(path(dir))
        .map_err(|e| e.to_string())
        .and_then(|b| serde_json::from_slice(&b).map_err(|e| e.to_string()))
        .map_err(|e| format!("{FILE}: {e}"))
}
pub(super) fn write(path: &Path, value: &Value) -> Result<(), String> {
    let text = serde_json::to_string_pretty(value).map_err(|e| e.to_string())?;
    fs::write(path, text + "\n").map_err(|e| format!("{}: {e}", path.display()))
}
/// Say what is still missing while there is time to run it.
pub(super) fn report(evidence: &Value, m: &Manifest) {
    for problem in problems(evidence, m) {
        println!("Not ready to sign: {problem}");
    }
}
/// Refuse a release that was not tested, unless the owner says why in the record.
pub(super) fn require(dir: &Path, m: &Manifest, reason: Option<&str>) -> Result<(), String> {
    let mut evidence = read(dir)?;
    let problems = problems(&evidence, m);
    if let Some(reason) = reason {
        if problems.is_empty() {
            return Err("nothing to override: every required run passed".into());
        }
        evidence["override"] = json!({
            "reason": reason,
            "digest": m.image.digest,
            "problems": problems,
            "at": super::now()?,
        });
        return write(&path(dir), &evidence);
    }
    let overridden = &evidence["override"];
    if problems.is_empty()
        || overridden["digest"] == *m.image.digest && overridden["problems"] == json!(problems)
    {
        return Ok(());
    }
    Err(format!(
        "{} was not fully tested:\n  {}\nRun what is missing and make the manifest again, or sign with --override \"why\". The reason is published with the release.",
        m.image.digest,
        problems.join("\n  ")
    ))
}
#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::*;
    const DIGEST: &str = "sha256:bbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbb";
    fn manifest() -> Manifest {
        veg_common::release::parse(include_bytes!("../../../fixtures/releases/good.json")).unwrap()
    }
    fn record(itest: &Path, folder: &str, run: &Value) {
        let folder = itest.join(folder);
        fs::create_dir_all(&folder).unwrap();
        write(&folder.join("result.json"), run).unwrap();
    }
    fn run(drill: &str) -> Value {
        let mut run = json!({"drill": drill, "digest": DIGEST, "commit": "a".repeat(40),
               "image": "base", "started": "2026-12-22T10:00:00Z", "result": "pass"});
        if drill == "update" {
            run["from"] = json!("sha256:older");
        }
        if INSTALL.contains(&drill) {
            run["iso"] = json!(manifest().iso.sha256);
        }
        if drill == "installer" {
            run["digest"] = Value::Null;
        }
        run
    }
    fn tested(itest: &Path) {
        record(itest, "gate", &run("gate"));
        for drill in &REQUIRED[1..] {
            record(
                itest,
                &format!("fleet/drills/{drill}-candidate"),
                &run(drill),
            );
        }
    }
    fn found(itest: &Path) -> Vec<String> {
        problems(&collect(itest, DIGEST).unwrap(), &manifest())
    }
    #[test]
    fn every_required_run_must_pass_on_this_exact_image() {
        assert_eq!(manifest().image.digest, DIGEST);
        let tmp = tempfile::tempdir().unwrap();
        let itest = tmp.path();
        assert_eq!(found(itest).len(), REQUIRED.len());
        tested(itest);
        assert!(found(itest).is_empty());
        let changed = |folder: &str, drill: &str, key: &str, value: Value| {
            let mut run = run(drill);
            run[key] = value;
            record(itest, folder, &run);
            let found = found(itest);
            record(itest, folder, &self::run(drill));
            found
        };
        let (gate, hang) = ("gate", "fleet/drills/hub-hang-candidate");
        let rebuilt = "fleet/drills/hub-rebuilt-candidate";
        let (update, suite) = (
            "fleet/drills/update-candidate",
            "fleet/drills/installer-candidate",
        );
        let missing = "did not run on this build";
        for (folder, drill, key, value, problem) in [
            (hang, "hub-hang", "digest", json!("sha256:other"), missing),
            (hang, "hub-hang", "digest", Value::Null, missing),
            (hang, "hub-hang", "result", json!("fail"), "failed"),
            (gate, "gate", "commit", json!("c".repeat(40)), missing),
            (gate, "gate", "started", Value::Null, missing),
            (hang, "hub-hang", "commit", Value::Null, missing),
            (update, "update", "image", json!("candidate"), missing),
            (update, "update", "from", Value::Null, missing),
            (suite, "installer", "iso", json!("other"), missing),
            (rebuilt, "hub-rebuilt", "iso", json!("other"), missing),
            (
                rebuilt,
                "hub-rebuilt",
                "iso",
                Value::Null,
                "does not say which installer it used",
            ),
        ] {
            assert_eq!(
                changed(folder, drill, key, value),
                [format!("{drill} {problem}")]
            );
        }
        // The newest run counts, also of a drill that is not required.
        for (drill, started, problems) in [
            ("hub-hang", "2026-12-21T10:00:00Z", vec![]),
            ("hub-hang", "2026-12-23T10:00:00Z", vec!["hub-hang failed"]),
            ("soak", "2026-12-23T10:00:00Z", vec!["soak failed"]),
        ] {
            let mut again = run(drill);
            again["started"] = json!(started);
            again["result"] = json!("fail");
            record(itest, "fleet/drills/again", &again);
            assert_eq!(found(itest), problems);
        }
        fs::write(itest.join("gate/result.json"), "{").unwrap();
        assert!(collect(itest, DIGEST).is_err());
    }
    #[test]
    fn an_override_is_written_down_and_covers_only_what_it_names() {
        let (dir, itest) = (tempfile::tempdir().unwrap(), tempfile::tempdir().unwrap());
        let (dir, itest, m) = (dir.path(), itest.path(), manifest());
        assert!(require(dir, &m, None).is_err(), "no evidence file");
        tested(itest);
        write(&path(dir), &collect(itest, DIGEST).unwrap()).unwrap();
        require(dir, &m, None).unwrap();
        assert!(require(dir, &m, Some("no need")).is_err());
        fs::remove_dir_all(itest.join("fleet/drills/hub-lost-candidate")).unwrap();
        write(&path(dir), &collect(itest, DIGEST).unwrap()).unwrap();
        let error = require(dir, &m, None).unwrap_err();
        assert!(
            error.contains("hub-lost did not run on this build"),
            "{error}"
        );
        require(dir, &m, Some("no third machine")).unwrap();
        require(dir, &m, None).unwrap();
        let mut evidence = read(dir).unwrap();
        assert_eq!(evidence["override"]["reason"], "no third machine");
        assert_eq!(
            evidence["override"]["problems"],
            json!(["hub-lost did not run on this build"])
        );
        evidence["runs"].as_array_mut().unwrap().pop();
        write(&path(dir), &evidence).unwrap();
        assert!(require(dir, &m, None).is_err(), "less was tested");
        let mut other = manifest();
        other.image.digest = "sha256:other".into();
        assert!(require(dir, &other, None).is_err(), "another image");
    }
}
