//! The whole download over a local web server, with the public TEST key from `fixtures/releases`.
use super::*;
use std::{
    io::{BufRead, BufReader, Read},
    net::{TcpListener, TcpStream},
    sync::{
        Arc,
        atomic::{AtomicUsize, Ordering},
    },
};
const PART: u64 = 10_000;
fn keys() -> Vec<ReleaseKey> {
    serde_json::from_str(include_str!("../../../../fixtures/releases/keys.json")).unwrap()
}
/// Write a release of `iso` the way the owner publishes one.
fn publish(dir: &Path, tag: &str, iso: &[u8]) {
    let mut manifest =
        release::parse(include_bytes!("../../../../fixtures/releases/good.json")).unwrap();
    manifest.tag = tag.into();
    manifest.iso.url = format!(
        "https://github.com/ItsVej/VegetableOS/releases/download/{tag}/vegetableos-live.iso"
    );
    manifest.image.r#ref = format!("ghcr.io/itsvej/vegetableos:{tag}");
    (manifest.iso.size, manifest.iso.sha256) = release::checksum(iso).unwrap();
    let bytes = manifest.canonical().unwrap();
    // The TEST key's seed is public on purpose, see fixtures/releases/README.md.
    let key = ring::signature::Ed25519KeyPair::from_seed_unchecked(&[1; 32]).unwrap();
    fs::write(dir.join("manifest.json"), &bytes).unwrap();
    fs::write(
        dir.join("manifest.json.sig"),
        release::hex(key.sign(&bytes).as_ref()),
    )
    .unwrap();
    for (index, part) in iso.chunks(usize::try_from(PART).unwrap()).enumerate() {
        fs::write(dir.join(release::iso_part_name(index as u64)), part).unwrap();
    }
}
#[derive(Default)]
struct Behaviour {
    /// Requests for ISO parts that end after 4,000 bytes.
    cut: AtomicUsize,
    ignores_ranges: bool,
    /// ISO bytes sent, to prove that a resumed download does not start over.
    sent: AtomicUsize,
}
fn answer(mut stream: TcpStream, dir: &Path, behaviour: &Behaviour) -> std::io::Result<()> {
    let mut lines = BufReader::new(stream.try_clone()?).lines();
    let request = lines.next().unwrap()?;
    let name = request.split(' ').nth(1).unwrap().trim_start_matches('/');
    let mut start = 0;
    for line in lines {
        let line = line?.to_lowercase();
        if line.is_empty() {
            break;
        }
        if let Some(range) = line.strip_prefix("range: bytes=")
            && !behaviour.ignores_ranges
        {
            start = range.trim_end_matches('-').parse().unwrap();
        }
    }
    let Ok(body) = fs::read(dir.join(name)) else {
        return stream.write_all(b"HTTP/1.1 404 Not Found\r\nContent-Length: 0\r\n\r\n");
    };
    let total = body.len();
    let body = &body[start.min(total)..];
    let status = if start == 0 {
        "200 OK".into()
    } else {
        format!(
            "206 Partial Content\r\nContent-Range: bytes {start}-{}/{total}",
            total - 1
        )
    };
    write!(
        stream,
        "HTTP/1.1 {status}\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
        body.len()
    )?;
    let mut send = body.len();
    if name.contains("part") {
        let cut = |n: usize| n.checked_sub(1);
        if behaviour
            .cut
            .fetch_update(Ordering::SeqCst, Ordering::SeqCst, cut)
            .is_ok()
        {
            send = send.min(4000);
        }
        behaviour.sent.fetch_add(send, Ordering::SeqCst);
    }
    stream.write_all(&body[..send])
}
fn serve(dir: &Path, behaviour: Behaviour) -> (Source, Arc<Behaviour>) {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let base = format!("http://{}", listener.local_addr().unwrap());
    let (dir, behaviour) = (dir.to_owned(), Arc::new(behaviour));
    let shared = Arc::clone(&behaviour);
    std::thread::spawn(move || {
        for stream in listener.incoming().flatten() {
            let _ = answer(stream, &dir, &shared);
        }
    });
    (
        Source {
            base,
            scheme: "=http",
        },
        behaviour,
    )
}
fn image() -> Vec<u8> {
    (0..34_567_u32).map(|i| (i % 251) as u8).collect()
}
fn names(dir: &Path) -> Vec<String> {
    let mut names: Vec<_> = fs::read_dir(dir)
        .unwrap()
        .map(|e| e.unwrap().file_name().into_string().unwrap())
        .collect();
    names.sort();
    names
}
#[test]
fn a_signed_release_downloads_once_and_replaces_the_previous_one() {
    let (web, cache) = (tempfile::tempdir().unwrap(), tempfile::tempdir().unwrap());
    publish(web.path(), "v0.0.1", &image());
    fs::write(cache.path().join("vegetableos-v0.0.0.iso"), "old").unwrap();
    fs::write(cache.path().join("notes.iso"), "not ours").unwrap();
    let (files, behaviour) = serve(web.path(), Behaviour::default());
    let found = Release::open(files, &keys(), PART).unwrap();
    let mut last = 0;
    let path = found
        .installer(cache.path(), |done| {
            assert!(done >= last);
            last = done;
        })
        .unwrap();
    assert_eq!(fs::read(&path).unwrap(), image());
    assert_eq!(names(cache.path()), ["notes.iso", "vegetableos-v0.0.1.iso"]);
    found.installer(cache.path(), |_| panic!("again")).unwrap();
    assert_eq!(behaviour.sent.load(Ordering::SeqCst), image().len());
    // A damaged copy is not trusted because it was checked once.
    fs::write(&path, "damaged").unwrap();
    found.installer(cache.path(), |_| ()).unwrap();
    assert_eq!(fs::read(&path).unwrap(), image());
}
#[test]
fn a_folder_works_like_the_web() {
    let (dir, cache) = (
        tempfile::Builder::new().prefix("a b%").tempdir().unwrap(),
        tempfile::tempdir().unwrap(),
    );
    publish(dir.path(), "v0.0.1", &image());
    let files = Source::parse(dir.path().to_str().unwrap()).unwrap();
    let found = Release::open(files, &keys(), PART).unwrap();
    let path = found.installer(cache.path(), |_| ()).unwrap();
    assert_eq!(fs::read(path).unwrap(), image());
}
#[test]
fn a_given_folder_holds_veg_with_its_release() {
    let dir = tempfile::tempdir().unwrap();
    let (iso, veg) = (image(), dir.path().join("veg"));
    assert_eq!(beside(&veg), None);
    publish(dir.path(), "v1.0.0", &iso);
    let source = beside(&veg).unwrap();
    let open = || Release::open(Source::parse(&source).unwrap(), &keys(), PART).unwrap();
    assert_eq!(open().checked_here().unwrap(), None, "only parts");
    assert_eq!(open().given().unwrap(), None, "the PC gets these itself");
    let whole = dir.path().join("vegetableos-live.iso");
    fs::write(&whole, &iso).unwrap();
    let found = open().checked_here().unwrap().unwrap();
    assert_eq!(found, fs::canonicalize(&whole).unwrap());
    fs::write(&whole, "something else").unwrap();
    assert!(open().checked_here().unwrap_err().contains("not used"));
    fs::remove_file(dir.path().join("manifest.json.sig")).unwrap();
    assert_eq!(beside(&veg), None);
}
#[test]
fn an_interrupted_download_continues_where_it_stopped() {
    let (web, cache) = (tempfile::tempdir().unwrap(), tempfile::tempdir().unwrap());
    publish(web.path(), "v0.0.1", &image());
    let partial = cache.path().join("vegetableos-v0.0.1.iso.partial");
    // An earlier run stopped inside the second part; then the connection drops twice more.
    fs::write(&partial, &image()[..12_000]).unwrap();
    let (files, behaviour) = serve(
        web.path(),
        Behaviour {
            cut: AtomicUsize::new(2),
            ..Behaviour::default()
        },
    );
    let found = Release::open(files, &keys(), PART).unwrap();
    let path = found.installer(cache.path(), |_| ()).unwrap();
    assert_eq!(fs::read(path).unwrap(), image());
    assert_eq!(
        behaviour.sent.load(Ordering::SeqCst),
        image().len() - 12_000
    );
}
#[test]
fn a_server_that_cannot_continue_restarts_only_that_part() {
    let (web, cache) = (tempfile::tempdir().unwrap(), tempfile::tempdir().unwrap());
    publish(web.path(), "v0.0.1", &image());
    let partial = cache.path().join("vegetableos-v0.0.1.iso.partial");
    fs::write(&partial, &image()[..12_000]).unwrap();
    let (files, _) = serve(
        web.path(),
        Behaviour {
            ignores_ranges: true,
            ..Behaviour::default()
        },
    );
    let found = Release::open(files, &keys(), PART).unwrap();
    let path = found.installer(cache.path(), |_| ()).unwrap();
    assert_eq!(fs::read(path).unwrap(), image());
}
#[test]
fn a_wrong_signature_or_schema_is_refused_before_any_download() {
    let web = tempfile::tempdir().unwrap();
    for (name, sig) in [
        ("bad-signature", "bad-signature"),
        ("wrong-key", "wrong-key"),
        ("good", "wrong-key"),
        ("unknown-key", "unknown-key"),
    ] {
        let fixtures = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../fixtures/releases");
        fs::copy(
            fixtures.join(format!("{name}.json")),
            web.path().join("manifest.json"),
        )
        .unwrap();
        fs::copy(
            fixtures.join(format!("{sig}.sig")),
            web.path().join("manifest.json.sig"),
        )
        .unwrap();
        let (files, behaviour) = serve(web.path(), Behaviour::default());
        let error = Release::open(files, &keys(), PART).err().unwrap();
        assert!(error.contains("not signed by VegetableOS"), "{error}");
        assert_eq!(behaviour.sent.load(Ordering::SeqCst), 0);
    }
    // The TEST key means nothing to the keys that ship in veg.
    publish(web.path(), "v0.0.1", &image());
    let pinned: Vec<ReleaseKey> = serde_json::from_str(release::KEYS).unwrap();
    let (files, _) = serve(web.path(), Behaviour::default());
    let error = Release::open(files, &pinned, PART).err().unwrap();
    assert!(error.contains("not signed by VegetableOS"), "{error}");
}
#[test]
fn a_changed_part_is_deleted_and_the_next_run_starts_clean() {
    let (web, cache) = (tempfile::tempdir().unwrap(), tempfile::tempdir().unwrap());
    publish(web.path(), "v0.0.1", &image());
    let part = web.path().join("vegetableos-live.iso.part1");
    let good = fs::read(&part).unwrap();
    let mut changed = good.clone();
    changed[7] ^= 1;
    fs::write(&part, changed).unwrap();
    let (files, _) = serve(web.path(), Behaviour::default());
    let found = Release::open(files, &keys(), PART).unwrap();
    let error = found.installer(cache.path(), |_| ()).unwrap_err();
    assert!(
        error.contains("does not match the signed release"),
        "{error}"
    );
    assert!(names(cache.path()).is_empty());
    fs::write(&part, good).unwrap();
    found.installer(cache.path(), |_| ()).unwrap();
}
#[test]
fn a_part_of_the_wrong_length_or_a_missing_part_never_passes() {
    let (web, cache) = (tempfile::tempdir().unwrap(), tempfile::tempdir().unwrap());
    publish(web.path(), "v0.0.1", &image());
    let part = web.path().join("vegetableos-live.iso.part1");
    let good = fs::read(&part).unwrap();
    let (files, _) = serve(web.path(), Behaviour::default());
    let found = Release::open(files, &keys(), PART).unwrap();
    fs::write(&part, [&good[..], b"more"].concat()).unwrap();
    let error = found.installer(cache.path(), |_| ()).unwrap_err();
    assert!(error.contains("part1 is longer"), "{error}");
    fs::write(&part, &good[..5000]).unwrap();
    let error = found.installer(cache.path(), |_| ()).unwrap_err();
    assert!(error.contains("run the same command"), "{error}");
    fs::remove_file(&part).unwrap();
    let error = found.installer(cache.path(), |_| ()).unwrap_err();
    assert!(error.contains("404"), "{error}");
    assert_eq!(names(cache.path()), ["vegetableos-v0.0.1.iso.partial"]);
    fs::write(&part, good).unwrap();
    found.installer(cache.path(), |_| ()).unwrap();
}
#[test]
fn only_https_or_a_folder_is_a_release_source() {
    for source in ["http://127.0.0.1", "ftp://example.test", "/does/not/exist"] {
        assert!(Source::parse(source).is_err(), "{source}");
    }
    let file = Source::parse("https://example.test/x/").unwrap();
    assert_eq!(
        (&*file.base, file.scheme),
        ("https://example.test/x", "=https")
    );
}
#[test]
fn two_downloads_do_not_mix() {
    let (web, cache) = (tempfile::tempdir().unwrap(), tempfile::tempdir().unwrap());
    publish(web.path(), "v0.0.1", &image());
    let held = File::create(cache.path().join("vegetableos-v0.0.1.iso.partial")).unwrap();
    held.lock().unwrap();
    let (files, _) = serve(web.path(), Behaviour::default());
    let found = Release::open(files, &keys(), PART).unwrap();
    let error = found.installer(cache.path(), |_| ()).unwrap_err();
    assert!(error.contains("already downloading"), "{error}");
    let mut left = String::new();
    File::open(cache.path().join("vegetableos-v0.0.1.iso.partial"))
        .unwrap()
        .read_to_string(&mut left)
        .unwrap();
    assert!(left.is_empty());
}
