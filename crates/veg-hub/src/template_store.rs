//! Serves the hub's workspace template to the enrolled node that asks for it.
//! The store is under the hub state directory so `veg-hub` can read it.
use axum::{
    body::{Body, Bytes, HttpBody},
    http::{StatusCode, header},
    response::{IntoResponse, Response},
};
use http_body::Frame;
use std::{
    fs,
    io::Read,
    os::unix::fs::OpenOptionsExt,
    path::{Path, PathBuf},
    pin::Pin,
    task::{Context, Poll},
};
use veg_common::template_store::{self, HUB_STORE, IMAGE_STORE};

tokio::task_local! {
    static STORE_OVERRIDE: PathBuf;
}

fn store_override() -> Option<PathBuf> {
    STORE_OVERRIDE.try_with(Clone::clone).ok()
}

/// The copy shipped in the OS image when it is complete, otherwise the hub's own store.
fn store_dir(store: Option<PathBuf>) -> PathBuf {
    store.unwrap_or_else(|| {
        let image = Path::new(IMAGE_STORE);
        if load_index(image).is_ok() {
            image.to_path_buf()
        } else {
            PathBuf::from(HUB_STORE)
        }
    })
}

/// Run `fut` while template reads use `dir` instead of the hub store.
#[cfg(test)]
pub async fn scope<T>(dir: PathBuf, fut: impl Future<Output = T>) -> T {
    STORE_OVERRIDE.scope(dir, fut).await
}

/// Validated `artifacts.json`, or 404 when this hub has no publishable store.
pub async fn index() -> Response {
    let store = store_override();
    match tokio::task::spawn_blocking(move || load_index(&store_dir(store))).await {
        Ok(Ok(bytes)) => bytes_response(bytes),
        _ => not_found(),
    }
}

/// One closed part, `metadata` or `disk`. The request path never becomes a filename.
pub async fn part(part: String) -> Response {
    if template_store::part_file(&part).is_none() {
        return not_found();
    }
    let store = store_override();
    match tokio::task::spawn_blocking(move || open_part(&store_dir(store), &part)).await {
        Ok(Ok((file, len))) => file_response(file, len),
        _ => not_found(),
    }
}

fn not_found() -> Response {
    StatusCode::NOT_FOUND.into_response()
}

fn bytes_response(bytes: Vec<u8>) -> Response {
    let len = bytes.len().to_string();
    Response::builder()
        .header(header::CONTENT_TYPE, "application/json")
        .header(header::CONTENT_LENGTH, len)
        .body(Body::from(bytes))
        .unwrap_or_else(|_| not_found())
}

fn file_response(file: fs::File, len: u64) -> Response {
    Response::builder()
        .header(header::CONTENT_TYPE, "application/octet-stream")
        .header(header::CONTENT_LENGTH, len.to_string())
        .body(Body::new(FileBody {
            file,
            remaining: len,
        }))
        .unwrap_or_else(|_| not_found())
}

fn load_index(dir: &Path) -> Result<Vec<u8>, ()> {
    let bytes = read_capped(&dir.join("artifacts.json"), 16 * 1024)?;
    let index = template_store::parse(&bytes).map_err(|_| ())?;
    for artifact in &index.artifacts {
        if file_len(&dir.join(&artifact.file)) != Some(artifact.size_bytes) {
            return Err(());
        }
    }
    Ok(bytes)
}

fn open_part(dir: &Path, part: &str) -> Result<(fs::File, u64), ()> {
    let name = template_store::part_file(part).ok_or(())?;
    let index = template_store::parse(&load_index(dir)?).map_err(|_| ())?;
    let size = index
        .artifacts
        .iter()
        .find(|item| item.file == name)
        .ok_or(())?
        .size_bytes;
    Ok((open_regular(&dir.join(name), size)?, size))
}

fn file_len(path: &Path) -> Option<u64> {
    let file = open_nofollow(path).ok()?;
    let meta = file.metadata().ok()?;
    meta.is_file().then_some(meta.len())
}

fn read_capped(path: &Path, max: u64) -> Result<Vec<u8>, ()> {
    let mut file = open_nofollow(path)?;
    let meta = file.metadata().map_err(|_| ())?;
    if !meta.is_file() || meta.len() > max {
        return Err(());
    }
    let mut bytes = Vec::new();
    file.read_to_end(&mut bytes).map_err(|_| ())?;
    if u64::try_from(bytes.len()).ok() != Some(meta.len()) {
        return Err(());
    }
    Ok(bytes)
}

fn open_regular(path: &Path, len: u64) -> Result<fs::File, ()> {
    let file = open_nofollow(path)?;
    let meta = file.metadata().map_err(|_| ())?;
    if meta.is_file() && meta.len() == len {
        Ok(file)
    } else {
        Err(())
    }
}

fn open_nofollow(path: &Path) -> Result<fs::File, ()> {
    fs::OpenOptions::new()
        .read(true)
        .custom_flags(rustix::fs::OFlags::NOFOLLOW.bits().cast_signed())
        .open(path)
        .map_err(|_| ())
}

struct FileBody {
    file: fs::File,
    remaining: u64,
}

impl HttpBody for FileBody {
    type Data = Bytes;
    type Error = std::io::Error;

    fn poll_frame(
        self: Pin<&mut Self>,
        _cx: &mut Context<'_>,
    ) -> Poll<Option<Result<Frame<Self::Data>, Self::Error>>> {
        let this = self.get_mut();
        if this.remaining == 0 {
            return Poll::Ready(None);
        }
        let want = usize::try_from(this.remaining.min(256 * 1024)).unwrap_or(256 * 1024);
        let mut buf = vec![0; want];
        loop {
            match this.file.read(&mut buf) {
                Ok(0) => {
                    return Poll::Ready(Some(Err(std::io::Error::new(
                        std::io::ErrorKind::UnexpectedEof,
                        "short template",
                    ))));
                }
                Ok(n) => {
                    let Ok(read) = u64::try_from(n) else {
                        return Poll::Ready(Some(Err(std::io::Error::other("short template"))));
                    };
                    this.remaining = this.remaining.saturating_sub(read);
                    buf.truncate(n);
                    return Poll::Ready(Some(Ok(Frame::data(Bytes::from(buf)))));
                }
                Err(error) if error.kind() == std::io::ErrorKind::Interrupted => {}
                Err(error) => return Poll::Ready(Some(Err(error))),
            }
        }
    }

    fn size_hint(&self) -> http_body::SizeHint {
        http_body::SizeHint::with_exact(self.remaining)
    }

    fn is_end_stream(&self) -> bool {
        self.remaining == 0
    }
}
