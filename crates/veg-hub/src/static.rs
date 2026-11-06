//! Public static shell on the loopback owner listener only. No API fallback.
use axum::{
    body::Body,
    extract::{Request, State},
    http::{HeaderValue, Method, StatusCode, header},
    middleware::Next,
    response::{IntoResponse, Response},
};
use std::{
    path::{Path, PathBuf},
    sync::Arc,
};

pub const CSP: &str = "default-src 'none'; script-src 'self'; style-src 'self'; img-src 'self'; font-src 'self'; connect-src 'self'; manifest-src 'self'; worker-src 'self'; base-uri 'none'; form-action 'self' https://github.com; frame-ancestors 'none'; object-src 'none'; require-trusted-types-for 'script'; trusted-types veg-worker";

pub async fn headers(request: Request, next: Next) -> Response {
    let mut response = next.run(request).await;
    let headers = response.headers_mut();
    headers.insert(
        header::CONTENT_SECURITY_POLICY,
        HeaderValue::from_static(CSP),
    );
    headers.insert(
        header::X_CONTENT_TYPE_OPTIONS,
        HeaderValue::from_static("nosniff"),
    );
    headers.insert(
        header::REFERRER_POLICY,
        HeaderValue::from_static("no-referrer"),
    );
    headers.insert(
        "cross-origin-opener-policy",
        HeaderValue::from_static("same-origin"),
    );
    headers.insert("permissions-policy", HeaderValue::from_static("accelerometer=(), autoplay=(), camera=(), display-capture=(), encrypted-media=(), fullscreen=(), geolocation=(), gyroscope=(), hid=(), magnetometer=(), microphone=(), midi=(), payment=(), picture-in-picture=(), publickey-credentials-get=(self), publickey-credentials-create=(self), screen-wake-lock=(), serial=(), usb=(), xr-spatial-tracking=()"));
    headers.insert(
        header::STRICT_TRANSPORT_SECURITY,
        HeaderValue::from_static("max-age=31536000"),
    );
    headers.insert(header::CACHE_CONTROL, HeaderValue::from_static("no-store"));
    response
}

pub fn router(root: PathBuf) -> axum::Router {
    axum::Router::new()
        .fallback(serve)
        .with_state(Arc::new(root))
}
async fn serve(State(root): State<Arc<PathBuf>>, request: Request) -> Response {
    if request.method() != Method::GET && request.method() != Method::HEAD {
        return StatusCode::METHOD_NOT_ALLOWED.into_response();
    }
    let path = request.uri().path();
    // Reject encoded separators/dots as well as platform path syntax. No decoding ambiguity.
    if path.contains(['%', '\\', '\0']) || path.split('/').any(|s| s == "." || s == "..") {
        return StatusCode::BAD_REQUEST.into_response();
    }
    if path == "/owner" || path.starts_with("/owner/") {
        return StatusCode::FORBIDDEN.into_response();
    }
    let relative = path.trim_start_matches('/');
    let candidate = root.join(if relative.is_empty() {
        "index.html"
    } else {
        relative
    });
    let path = if candidate.is_file() {
        candidate
    } else if !relative.contains('.') && !relative.starts_with("assets/") {
        root.join("index.html")
    } else {
        return StatusCode::NOT_FOUND.into_response();
    };
    // Canonical containment also rejects symlinks escaping the deployment directory.
    let (Ok(base), Ok(file)) = (root.canonicalize(), path.canonicalize()) else {
        return StatusCode::NOT_FOUND.into_response();
    };
    if !file.starts_with(base) {
        return StatusCode::NOT_FOUND.into_response();
    }
    let Some(mime) = content_type(&file) else {
        return StatusCode::NOT_FOUND.into_response();
    };
    match std::fs::read(file) {
        Ok(bytes) => {
            let length = bytes.len();
            let mut response = Response::new(if request.method() == Method::HEAD {
                Body::empty()
            } else {
                Body::from(bytes)
            });
            response
                .headers_mut()
                .insert(header::CONTENT_TYPE, HeaderValue::from_static(mime));
            response
                .headers_mut()
                .insert(header::CONTENT_LENGTH, length.into());
            response
        }
        Err(_) => StatusCode::NOT_FOUND.into_response(),
    }
}
fn content_type(path: &Path) -> Option<&'static str> {
    Some(match path.extension()?.to_str()? {
        "html" => "text/html; charset=utf-8",
        "js" => "text/javascript; charset=utf-8",
        "css" => "text/css; charset=utf-8",
        "json" => "application/json",
        "webmanifest" => "application/manifest+json",
        "svg" => "image/svg+xml",
        "png" => "image/png",
        "ico" => "image/x-icon",
        "woff2" => "font/woff2",
        _ => return None,
    })
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::*;
    use tower::ServiceExt;
    #[tokio::test]
    async fn static_shell_is_contained_and_hardened() {
        assert_eq!(
            CSP.split("; ").find(|s| s.starts_with("form-action")),
            Some("form-action 'self' https://github.com")
        );
        let dir = tempfile::tempdir().unwrap();
        std::fs::write(dir.path().join("index.html"), "<main>UI</main>").unwrap();
        std::fs::write(dir.path().join("app.js"), "export {};").unwrap();
        std::os::unix::fs::symlink("/etc/passwd", dir.path().join("escape.html")).unwrap();
        let app = router(dir.path().to_path_buf()).layer(axum::middleware::from_fn(headers));
        for (url, status, mime) in [
            ("/", 200, Some("text/html; charset=utf-8")),
            ("/approvals/abc", 200, Some("text/html; charset=utf-8")),
            ("/app.js", 200, Some("text/javascript; charset=utf-8")),
            ("/missing.js", 404, None),
            ("/owner/unknown", 403, None),
            ("/../Cargo.toml", 400, None),
            ("/%2e%2e/etc/passwd", 400, None),
            ("/escape.html", 404, None),
        ] {
            let response = app
                .clone()
                .oneshot(Request::builder().uri(url).body(Body::empty()).unwrap())
                .await
                .unwrap();
            assert_eq!(response.status().as_u16(), status, "{url}");
            assert_eq!(response.headers()[header::CONTENT_SECURITY_POLICY], CSP);
            assert_eq!(
                response.headers()[header::X_CONTENT_TYPE_OPTIONS],
                "nosniff"
            );
            assert_eq!(response.headers()[header::REFERRER_POLICY], "no-referrer");
            if let Some(mime) = mime {
                assert_eq!(response.headers()[header::CONTENT_TYPE], mime);
            }
        }
        for method in [Method::HEAD, Method::POST] {
            let response = app
                .clone()
                .oneshot(
                    Request::builder()
                        .method(method.clone())
                        .uri("/")
                        .body(Body::empty())
                        .unwrap(),
                )
                .await
                .unwrap();
            assert_eq!(
                response.status(),
                if method == Method::HEAD {
                    StatusCode::OK
                } else {
                    StatusCode::METHOD_NOT_ALLOWED
                }
            );
        }
    }
}
