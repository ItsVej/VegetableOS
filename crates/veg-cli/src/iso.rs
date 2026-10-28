//! Offline ISO personalisation. Only the validated third GPT partition is changed.
use std::{
    fs::File,
    io::{Read, Seek, SeekFrom, Write},
    path::Path,
};
use veg_common::install_config::InstallConfig;
use zeroize::Zeroizing;

use crate::fat;
mod github;
mod wizard;
use std::sync::atomic::{AtomicBool, Ordering};
static INTERRUPTED: AtomicBool = AtomicBool::new(false);
fn install_interrupt_handler() -> Result<(), String> {
    ctrlc::set_handler(|| INTERRUPTED.store(true, Ordering::Relaxed)).map_err(|e| e.to_string())
}
fn check_interrupted() -> Result<(), String> {
    if INTERRUPTED.load(Ordering::Relaxed) {
        Err("Setup cancelled. No partial ISO was kept.".into())
    } else {
        Ok(())
    }
}
fn validate_input(path: &Path) -> Result<(), String> {
    let mut source = File::open(path).map_err(|e| e.to_string())?;
    let partition = locate(&mut source)?;
    read_config(&mut source, &partition)?;
    Ok(())
}
fn parent(path: &Path) -> &Path {
    path.parent()
        .filter(|p| !p.as_os_str().is_empty())
        .unwrap_or(Path::new("."))
}
fn save_config(path: &Path, text: &str) -> Result<(), String> {
    let mut temp = tempfile::NamedTempFile::new_in(parent(path)).map_err(|e| e.to_string())?;
    temp.write_all(text.as_bytes()).map_err(|e| e.to_string())?;
    temp.as_file().sync_all().map_err(|e| e.to_string())?;
    check_interrupted()?;
    temp.persist_noclobber(path)
        .map_err(|e| e.error.to_string())?;
    Ok(())
}
pub const USAGE: &str = "usage: veg iso personalize [--iso <generic>] [--config <vegos.toml>] [--out <personal>] [--plain] | veg iso inspect <iso>";
const BASIC_DATA: [u8; 16] = [
    0xa2, 0xa0, 0xd0, 0xeb, 0xe5, 0xb9, 0x33, 0x44, 0x87, 0xc0, 0x68, 0xb6, 0xb7, 0x26, 0x99, 0xc7,
];

#[derive(Debug, PartialEq, Eq)]
struct Partition {
    offset: u64,
    size: u64,
}
fn number(b: &[u8], at: usize, len: usize) -> u64 {
    b[at..at + len]
        .iter()
        .rev()
        .fold(0, |v, n| (v << 8) | u64::from(*n))
}
fn read_at(file: &mut File, offset: u64, size: usize) -> Result<Vec<u8>, String> {
    file.seek(SeekFrom::Start(offset))
        .map_err(|e| e.to_string())?;
    let mut bytes = vec![0; size];
    file.read_exact(&mut bytes).map_err(|e| e.to_string())?;
    Ok(bytes)
}
fn header(file: &mut File, lba: u64, sectors: u64) -> Result<Vec<u8>, String> {
    let mut b = read_at(file, lba * 512, 512)?;
    let size = number(&b, 12, 4);
    if &b[..8] != b"EFI PART"
        || number(&b, 8, 4) != 0x0001_0000
        || !(92..=512).contains(&size)
        || number(&b, 24, 8) != lba
        || number(&b, 32, 8) >= sectors
        || number(&b, 40, 8) > number(&b, 48, 8)
        || number(&b, 48, 8) >= sectors
    {
        return Err("invalid GPT header".into());
    }
    let crc = number(&b, 16, 4);
    b[16..20].fill(0);
    if u64::from(crc32fast::hash(
        &b[..usize::try_from(size).map_err(|_| "GPT header size")?],
    )) != crc
    {
        return Err("GPT header checksum mismatch".into());
    }
    Ok(b)
}
fn table(file: &mut File, h: &[u8], sectors: u64) -> Result<Vec<u8>, String> {
    let (count, size, start) = (number(h, 80, 4), number(h, 84, 4), number(h, 72, 8));
    if !(3..=4096).contains(&count)
        || size != 128
        || start < 2
        || start >= sectors
        || count * size > (sectors - start) * 512
    {
        return Err("unsupported GPT partition table".into());
    }
    let bytes = read_at(
        file,
        start * 512,
        usize::try_from(count * size).map_err(|_| "GPT table size")?,
    )?;
    if u64::from(crc32fast::hash(&bytes)) != number(h, 88, 4) {
        return Err("GPT partition checksum mismatch".into());
    }
    Ok(bytes)
}
fn locate(file: &mut File) -> Result<Partition, String> {
    let len = file.metadata().map_err(|e| e.to_string())?.len();
    if len < 4096 || !len.is_multiple_of(512) {
        return Err("invalid ISO size".into());
    }
    let sectors = len / 512;
    let h = header(file, 1, sectors)?;
    let backup = number(&h, 32, 8);
    if backup != sectors - 1 {
        return Err("GPT backup is not at end of ISO".into());
    }
    let entries = table(file, &h, sectors)?;
    let bh = header(file, backup, sectors)?;
    if number(&bh, 32, 8) != 1 || h[40..72] != bh[40..72] || entries != table(file, &bh, sectors)? {
        return Err("GPT primary and backup disagree".into());
    }
    let e = &entries[256..384];
    let (start, end) = (number(e, 32, 8), number(e, 40, 8));
    if e[..16] != BASIC_DATA
        || start < number(&h, 40, 8)
        || end > number(&h, 48, 8)
        || end < start
        || end - start + 1 != (fat::SIZE as u64) / 512
    {
        return Err("expected 16 MiB basic-data GPT partition 3".into());
    }
    for (i, other) in entries.as_chunks::<128>().0.iter().enumerate() {
        if i == 2 || other[..16] == [0; 16] {
            continue;
        }
        let (a, b) = (number(other, 32, 8), number(other, 40, 8));
        if a > b || a < number(&h, 40, 8) || b > number(&h, 48, 8) || a <= end && b >= start {
            return Err("GPT config partition overlaps another partition or invalid extent".into());
        }
    }
    let p = Partition {
        offset: start * 512,
        size: (end - start + 1) * 512,
    };
    // Verify filesystem identity before any output is created.
    let boot = read_at(file, p.offset, 512)?;
    if &boot[43..54] != b"VEGCONFIG  " || &boot[510..512] != b"\x55\xaa" {
        return Err("partition 3 is not VEGCONFIG FAT16".into());
    }
    Ok(p)
}
fn read_config(file: &mut File, p: &Partition) -> Result<Option<Zeroizing<String>>, String> {
    fat::config(&Zeroizing::new(read_at(file, p.offset, fat::SIZE)?))
}

fn personalize(input: &Path, config: &Path, output: &Path) -> Result<(), String> {
    let mut text = Zeroizing::new(String::new());
    File::open(config)
        .map_err(|e| e.to_string())?
        .take(1024 * 1024 + 1)
        .read_to_string(&mut text)
        .map_err(|_| "cannot read UTF-8 vegos.toml")?;
    let p = personalize_text(input, &text, output)?;
    println!(
        "Personalised ISO verified; VEGCONFIG bytes {}..{}. Treat media like a password until installed.",
        p.offset,
        p.offset + p.size
    );
    Ok(())
}
fn personalize_text(input: &Path, text: &str, output: &Path) -> Result<Partition, String> {
    personalize_text_with_progress(input, text, output, |_, _| {})
}
fn personalize_text_with_progress(
    input: &Path,
    text: &str,
    output: &Path,
    mut progress: impl FnMut(u64, u64),
) -> Result<Partition, String> {
    check_interrupted()?;
    let mut source = File::open(input).map_err(|e| e.to_string())?;
    let p = locate(&mut source)?;
    if std::fs::symlink_metadata(output).is_ok() {
        return Err("Output already exists; choose a new path.".into());
    }
    let _config = InstallConfig::parse(text)?;
    let bytes = fat::image(text)?;
    if fat::config(&bytes)?.as_ref().map(|s| s.as_str()) != Some(text) {
        return Err("FAT verification failed".into());
    }
    // Private staging file in the destination directory; publish only after
    // verification, without replacing existing files. Ctrl-C follows this same
    // error path, letting NamedTempFile remove the incomplete staging file.
    let mut temporary =
        tempfile::NamedTempFile::new_in(parent(output)).map_err(|e| e.to_string())?;
    let dest = temporary.as_file_mut();
    let result: Result<(), String> = (|| {
        source.rewind().map_err(|e| e.to_string())?;
        let total = source.metadata().map_err(|e| e.to_string())?.len();
        let mut done = 0;
        let mut buffer = Zeroizing::new(vec![0; 1024 * 1024]);
        loop {
            check_interrupted()?;
            let n = source.read(&mut buffer).map_err(|e| e.to_string())?;
            if n == 0 {
                break;
            }
            dest.write_all(&buffer[..n]).map_err(|e| e.to_string())?;
            done += n as u64;
            progress(done, total * 2);
        }
        dest.seek(SeekFrom::Start(p.offset))
            .map_err(|e| e.to_string())?;
        dest.write_all(&bytes).map_err(|e| e.to_string())?;
        dest.sync_all().map_err(|e| e.to_string())?;
        if locate(dest)? != p || read_config(dest, &p)?.as_ref().map(|s| s.as_str()) != Some(text) {
            return Err("personalised ISO verification failed".into());
        }
        verify_copy(&mut source, dest, &p, |verified| {
            progress(total + verified, total * 2);
        })?;
        progress(total * 2, total * 2);
        Ok(())
    })();
    result?;
    check_interrupted()?;
    temporary
        .persist_noclobber(output)
        .map_err(|e| e.error.to_string())?;
    File::open(parent(output))
        .and_then(|f| f.sync_all())
        .map_err(|e| e.to_string())?;
    Ok(p)
}
fn verify_copy(
    source: &mut File,
    dest: &mut File,
    p: &Partition,
    mut progress: impl FnMut(u64),
) -> Result<(), String> {
    let len = source.metadata().map_err(|e| e.to_string())?.len();
    if dest.metadata().map_err(|e| e.to_string())?.len() != len {
        return Err("ISO size changed".into());
    }
    let mut a = Zeroizing::new(vec![0; 1024 * 1024]);
    let mut b = Zeroizing::new(vec![0; a.len()]);
    let mut verified = 0;
    for (mut at, end) in [(0, p.offset), (p.offset + p.size, len)] {
        source
            .seek(SeekFrom::Start(at))
            .map_err(|e| e.to_string())?;
        dest.seek(SeekFrom::Start(at)).map_err(|e| e.to_string())?;
        while at < end {
            check_interrupted()?;
            let n = usize::try_from((end - at).min(a.len() as u64))
                .map_err(|_| "ISO range overflow")?;
            source.read_exact(&mut a[..n]).map_err(|e| e.to_string())?;
            dest.read_exact(&mut b[..n]).map_err(|e| e.to_string())?;
            if a[..n] != b[..n] {
                return Err("ISO changed outside VEGCONFIG".into());
            }
            at += n as u64;
            verified += n as u64;
            progress(verified);
        }
    }
    Ok(())
}
fn inspect(path: &Path) -> Result<(), String> {
    let mut file = File::open(path).map_err(|e| e.to_string())?;
    let p = locate(&mut file)?;
    println!("VEGCONFIG: offset={} size={}", p.offset, p.size);
    match read_config(&mut file, &p)? {
        None => println!("Generic installer; no vegos.toml."),
        Some(text) => {
            let c = InstallConfig::parse(&text)?;
            println!("{}", summary(&c));
        }
    }
    Ok(())
}
fn summary(c: &InstallConfig) -> String {
    // Only validated identifiers and categorical values can reach the terminal.
    format!(
        "vegos.toml v{}: hostname={} role={:?}; owner keys={}; target={}; Wi-Fi={}; Cloudflare={}; adoption={}. Secrets redacted.",
        c.version,
        c.machine.hostname,
        c.machine.role,
        c.owner.ssh_keys.len(),
        match c.install.target {
            veg_common::install_config::Target::Blank(_) => "blank",
            veg_common::install_config::Target::Serial(_) => "serial",
            veg_common::install_config::Target::Rule(_) => "rule (wipe)",
        },
        c.network.wifi.is_some(),
        c.cloudflare.is_some(),
        c.adoption.is_some()
    )
}
pub fn run(args: &[String]) -> Result<(), String> {
    if let [op, path] = args
        && op == "inspect"
    {
        return inspect(Path::new(path));
    }
    if args.first().map(String::as_str) != Some("personalize") {
        return Err(USAGE.into());
    }
    let plain = args[1..].iter().any(|arg| arg == "--plain");
    if args[1..]
        .iter()
        .filter(|arg| arg.as_str() == "--plain")
        .count()
        > 1
    {
        return Err(USAGE.into());
    }
    let options: Vec<_> = args[1..]
        .iter()
        .filter(|arg| arg.as_str() != "--plain")
        .collect();
    let (mut iso, mut config, mut out) = (None, None, None);
    for pair in options.chunks(2) {
        let [flag, value] = pair else {
            return Err(USAGE.into());
        };
        if value.is_empty() {
            return Err(USAGE.into());
        }
        let dest = match flag.as_str() {
            "--iso" => &mut iso,
            "--config" => &mut config,
            "--out" => &mut out,
            _ => return Err(USAGE.into()),
        };
        if dest.replace(Path::new(value)).is_some() {
            return Err(USAGE.into());
        }
    }
    install_interrupt_handler()?;
    if let Some(config) = config {
        personalize(iso.ok_or(USAGE)?, config, out.ok_or(USAGE)?)
    } else {
        wizard::run(iso, out, plain).map_err(|e| e.to_string())
    }
}
#[cfg(test)]
mod tests;
