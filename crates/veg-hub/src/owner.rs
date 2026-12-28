//! Access identity and passkey sign-in. Neither is an operation approval.
use axum::{
    Json, Router,
    extract::{Request, State},
    http::{HeaderMap, StatusCode},
    middleware::Next,
    response::{IntoResponse, Response},
    routing::{get, post},
};
use base64::{Engine, engine::general_purpose::URL_SAFE_NO_PAD as B64};
use serde::Deserialize;
use serde_json::{Value, json};
use std::{
    collections::BTreeMap,
    sync::Arc,
    time::{SystemTime, UNIX_EPOCH},
};
use tokio::sync::Mutex;
use veg_common::install_config::OwnerAccess;

type Shared = Arc<Auth>;
type Failure = StatusCode;
/// Whose passkey the hub trusts, published by root.
pub(crate) const PIN: &str = "/var/lib/vegetableos-hub-public/owner.json";
const COOKIE: &str = "__Host-veg-owner";
/// Owner sign-in renews on use for `IDLE` and ends `MAX` after the passkey (decision 81).
/// Approvals still need their own passkey ceremony.
const IDLE: u64 = 12 * 3600;
const MAX: u64 = 7 * 24 * 3600;
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Identity {
    sub: String,
    email: String,
}
/// RFC 7519 allows `aud` as one string or an array. Cloudflare Access sends an array for
/// browser sign-ins and a single string for service tokens (observed on the live hub).
#[derive(Deserialize, PartialEq)]
#[serde(untagged)]
enum Audience {
    One(String),
    Many(Vec<String>),
}
#[derive(Deserialize)]
struct Claims {
    aud: Audience,
    iss: String,
    exp: u64,
    #[serde(default)]
    nbf: u64,
    #[serde(default)]
    email: String,
    #[serde(default)]
    common_name: String,
    #[serde(default)]
    sub: String,
}
#[derive(Default)]
struct Cache {
    keys: Vec<Value>,
    expires: u64,
    last_fetch: Option<u64>,
}
#[derive(Default)]
#[allow(clippy::struct_field_names)] // The sessions among what sign-in keeps.
struct Sessions {
    challenges: BTreeMap<String, (Identity, u64, Vec<u8>)>,
    /// Token -> (identity, idle expiry, absolute expiry).
    sessions: BTreeMap<String, (Identity, u64, u64)>,
    /// The passkey that opened all of these.
    passkey: String,
}
pub struct Auth {
    config: OwnerAccess,
    keys: Mutex<Cache>,
    sessions: Mutex<Sessions>,
    service: Option<String>,
}
fn now() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |d| d.as_secs())
}
fn random(size: usize) -> Result<Vec<u8>, Failure> {
    use ring::rand::SecureRandom;
    let mut bytes = vec![0; size];
    ring::rand::SystemRandom::new()
        .fill(&mut bytes)
        .map_err(|_| StatusCode::SERVICE_UNAVAILABLE)?;
    Ok(bytes)
}
fn issuer(c: &OwnerAccess) -> String {
    format!("https://{}.cloudflareaccess.com", c.team)
}
fn token_kid(token: &str) -> Result<String, Failure> {
    let denied = StatusCode::FORBIDDEN;
    if token.len() > 16384 {
        return Err(denied);
    }
    let parts: Vec<_> = token.split('.').collect();
    if parts.len() != 3 {
        return Err(denied);
    }
    let header: Value =
        serde_json::from_slice(&B64.decode(parts[0]).map_err(|_| denied)?).map_err(|_| denied)?;
    if header["alg"] != "RS256" {
        return Err(denied);
    }
    let kid = header["kid"].as_str().ok_or(denied)?;
    Ok(kid.to_owned())
}

#[cfg(test)]
fn verify(token: &str, keys: &[Value], c: &OwnerAccess, time: u64) -> Result<Identity, Failure> {
    verify_kind(token, keys, c, time, None)
}
fn verify_kind(
    token: &str,
    keys: &[Value],
    c: &OwnerAccess,
    time: u64,
    service: Option<&str>,
) -> Result<Identity, Failure> {
    let denied = StatusCode::FORBIDDEN;
    let kid = token_kid(token)?;
    let parts: Vec<_> = token.split('.').collect();
    let key = keys
        .iter()
        .find(|k| k["kid"] == kid && k["kty"] == "RSA")
        .ok_or(denied)?;
    let n = B64
        .decode(key["n"].as_str().ok_or(denied)?)
        .map_err(|_| denied)?;
    let e = B64
        .decode(key["e"].as_str().ok_or(denied)?)
        .map_err(|_| denied)?;
    let signature = B64.decode(parts[2]).map_err(|_| denied)?;
    ring::signature::RsaPublicKeyComponents { n: &n, e: &e }
        .verify(
            &ring::signature::RSA_PKCS1_2048_8192_SHA256,
            format!("{}.{}", parts[0], parts[1]).as_bytes(),
            &signature,
        )
        .map_err(|_| denied)?;
    let claims: Claims =
        serde_json::from_slice(&B64.decode(parts[1]).map_err(|_| denied)?).map_err(|_| denied)?;
    // Exactly one matching audience. Owner tokens keep the array-only form; service tokens
    // may also use Cloudflare's single-string form.
    let audience = match &claims.aud {
        Audience::Many(values) => values == std::slice::from_ref(&c.audience),
        Audience::One(value) => service.is_some() && *value == c.audience,
    };
    if !audience
        || claims.iss != issuer(c)
        || claims.exp.saturating_add(30) <= time
        || claims.nbf > time.saturating_add(60)
        || match service {
            Some(name) => claims.common_name != name || !claims.email.is_empty(),
            None => {
                !claims.email.eq_ignore_ascii_case(&c.email)
                    || claims.sub.is_empty()
                    || !claims.common_name.is_empty()
            }
        }
    {
        return Err(denied);
    }
    Ok(Identity {
        sub: claims.sub,
        email: claims.email.to_ascii_lowercase(),
    })
}
impl Auth {
    pub fn new(config: OwnerAccess) -> Result<Shared, &'static str> {
        if !config.valid() {
            return Err("invalid owner Access configuration");
        }
        Ok(Arc::new(Self {
            config,
            keys: Mutex::default(),
            sessions: Mutex::default(),
            service: None,
        }))
    }
    pub fn service(config: OwnerAccess, name: String) -> Result<Shared, &'static str> {
        let mut auth = Self::new(config)?;
        Arc::get_mut(&mut auth).ok_or("shared auth")?.service = Some(name);
        Ok(auth)
    }
    pub(crate) async fn identity(&self, headers: &HeaderMap) -> Result<Identity, Failure> {
        let token = headers
            .get("cf-access-jwt-assertion")
            .and_then(|h| h.to_str().ok())
            .ok_or(StatusCode::FORBIDDEN)?;
        self.identity_with_fetch(token, now(), fetch_keys(&self.config))
            .await
    }
    async fn identity_with_fetch(
        &self,
        token: &str,
        time: u64,
        fetch: impl Future<Output = Result<(Vec<Value>, u64), Failure>>,
    ) -> Result<Identity, Failure> {
        let kid = token_kid(token)?;
        let mut cache = self.keys.lock().await;
        let unknown = !cache
            .keys
            .iter()
            .any(|k| k["kid"] == kid && k["kty"] == "RSA");
        if cache.expires <= time
            || (unknown
                && cache
                    .last_fetch
                    .is_none_or(|t| time >= t.saturating_add(60)))
        {
            // Record attempts before fetching, including failures; unknown kids cannot trigger a fetch flood.
            if unknown
                && cache
                    .last_fetch
                    .is_some_and(|t| time < t.saturating_add(60))
            {
                return Err(StatusCode::FORBIDDEN);
            }
            cache.last_fetch = Some(time);
            let (keys, ttl) = fetch.await?;
            cache.keys = keys;
            cache.expires = time.saturating_add(ttl);
        }
        verify_kind(
            token,
            &cache.keys,
            &self.config,
            time,
            self.service.as_deref(),
        )
    }
}
async fn fetch_keys(config: &OwnerAccess) -> Result<(Vec<Value>, u64), Failure> {
    let url = format!("{}/cdn-cgi/access/certs", issuer(config));
    // NIC-less bench only, like the node's debug snapshot clock. Installed
    // release binaries contain neither this switch nor the loopback source.
    #[cfg(debug_assertions)]
    let url = {
        use std::os::unix::fs::MetadataExt;
        let marker = std::path::Path::new("/run/vegetableos/owner-test-jwks");
        if marker.exists() {
            let meta =
                std::fs::symlink_metadata(marker).map_err(|_| StatusCode::SERVICE_UNAVAILABLE)?;
            if !meta.is_file()
                || meta.uid() != 0
                || meta.mode() & 0o077 != 0
                || std::fs::read_to_string("/sys/class/dmi/id/sys_vendor")
                    .unwrap_or_default()
                    .trim()
                    != "QEMU"
            {
                return Err(StatusCode::SERVICE_UNAVAILABLE);
            }
            "http://127.0.0.1:19090/cdn-cgi/access/certs".to_owned()
        } else {
            url
        }
    };
    let result = tokio::task::spawn_blocking(move || -> Result<_, ()> {
        use std::io::Read;
        let agent = ureq::Agent::config_builder()
            .timeout_global(Some(std::time::Duration::from_secs(10)))
            .max_redirects(0)
            .build()
            .new_agent();
        let mut response = agent.get(&url).call().map_err(|_| ())?;
        let ttl = response
            .headers()
            .get("cache-control")
            .and_then(|h| h.to_str().ok())
            .and_then(|s| {
                s.split(',')
                    .find_map(|s| s.trim().strip_prefix("max-age=")?.parse::<u64>().ok())
            })
            .unwrap_or(300)
            .min(3600);
        let mut bytes = Vec::new();
        response
            .body_mut()
            .as_reader()
            .take(1024 * 1024 + 1)
            .read_to_end(&mut bytes)
            .map_err(|_| ())?;
        if bytes.len() > 1024 * 1024 {
            return Err(());
        }
        let doc: Value = serde_json::from_slice(&bytes).map_err(|_| ())?;
        Ok((doc["keys"].as_array().ok_or(())?.clone(), ttl))
    })
    .await
    .map_err(|_| StatusCode::SERVICE_UNAVAILABLE)?
    .map_err(|()| StatusCode::SERVICE_UNAVAILABLE)?;
    Ok(result)
}

fn cookie(token: &str) -> String {
    format!("{COOKIE}={token}; Path=/; Max-Age={MAX}; Secure; HttpOnly; SameSite=Strict")
}
pub(crate) fn session_token(headers: &HeaderMap) -> Option<&str> {
    let mut matches = headers
        .get("cookie")?
        .to_str()
        .ok()?
        .split(';')
        .filter_map(|s| s.trim().split_once('='))
        .filter(|(k, _)| *k == COOKIE);
    let (_, token) = matches.next()?;
    if matches.next().is_some() {
        return None;
    }
    Some(token)
}
pub async fn access(State(auth): State<Shared>, mut request: Request, next: Next) -> Response {
    if request.headers().contains_key("authorization") {
        return StatusCode::FORBIDDEN.into_response();
    }
    match auth.identity(request.headers()).await {
        Ok(identity) => {
            request.extensions_mut().insert(identity);
            next.run(request).await
        }
        Err(status) => status.into_response(),
    }
}
/// Asks whether the session a request came with still stands, for what outlives the request.
#[derive(Clone)]
pub(crate) struct SignedIn(
    pub(crate) Arc<dyn Fn() -> futures_util::future::BoxFuture<'static, bool> + Send + Sync>,
);
impl SignedIn {
    fn new(auth: Shared, token: String) -> Self {
        Self(Arc::new(move || {
            let (auth, token) = (auth.clone(), token.clone());
            Box::pin(async move {
                let sessions = auth.sessions.lock().await;
                let session = sessions.sessions.get(&token);
                session.is_some_and(|(_, expiry, _)| *expiry > now())
            })
        }))
    }
}
pub async fn session(State(auth): State<Shared>, mut request: Request, next: Next) -> Response {
    let valid = {
        let mut sessions = auth.sessions.lock().await;
        let time = now();
        sessions.sessions.retain(|_, (_, exp, _)| *exp > time);
        match session_token(request.headers()).and_then(|t| sessions.sessions.get_mut(t)) {
            Some((identity, exp, cap))
                if request.extensions().get::<Identity>() == Some(identity) =>
            {
                *exp = (time + IDLE).min(*cap);
                true
            }
            _ => false,
        }
    };
    if !valid {
        return StatusCode::FORBIDDEN.into_response();
    }
    if let Some(token) = session_token(request.headers()).map(str::to_owned) {
        request.extensions_mut().insert(SignedIn::new(auth, token));
    }
    next.run(request).await
}
pub fn router(auth: Shared) -> Router {
    Router::new()
        .route("/auth/bootstrap", post(bootstrap))
        .route("/auth/status", get(auth_status))
        .route("/auth/start", post(start))
        .route("/auth/finish", post(finish))
        .layer(axum::extract::DefaultBodyLimit::max(16 * 1024))
        .with_state(auth)
}
// Access-protected discovery only; never grants a session or an approval.
async fn auth_status(
    State(auth): State<Shared>,
    axum::Extension(identity): axum::Extension<Identity>,
    headers: HeaderMap,
) -> Result<Json<Value>, Failure> {
    let owner = tokio::task::spawn_blocking(|| {
        if !std::path::Path::new(PIN).try_exists()? {
            return Ok(false);
        }
        store()?.has_owner()
    })
    .await
    .map_err(|_| StatusCode::SERVICE_UNAVAILABLE)?
    .map_err(|_| StatusCode::SERVICE_UNAVAILABLE)?;
    let sessions = auth.sessions.lock().await;
    let signed_in = session_token(&headers)
        .and_then(|token| sessions.sessions.get(token))
        .is_some_and(|(saved, expiry, _)| saved == &identity && *expiry > now());
    Ok(Json(json!({"owner":owner, "signed_in":signed_in})))
}
fn store() -> veg_common::authz::Result<veg_common::authz::Store> {
    veg_common::authz::Store::open_sign_in(
        std::path::Path::new("/var/lib/vegetableos-hub/sign-in"),
        std::path::Path::new(PIN),
    )
}
async fn start(
    State(auth): State<Shared>,
    axum::Extension(identity): axum::Extension<Identity>,
) -> Result<Json<Value>, Failure> {
    let challenge = random(48)?;
    let id = B64.encode(random(32)?);
    let config = auth.config.clone();
    let options_challenge = challenge.clone();
    let mut options = tokio::task::spawn_blocking(move || {
        store()?.sign_in_options(
            &config.hostname,
            &format!("https://{}", config.hostname),
            &options_challenge,
        )
    })
    .await
    .map_err(|_| StatusCode::SERVICE_UNAVAILABLE)?
    .map_err(|_| StatusCode::FORBIDDEN)?;
    let mut sessions = auth.sessions.lock().await;
    sessions.challenges.retain(|_, (_, exp, _)| *exp > now());
    if sessions.challenges.len() >= 128 {
        return Err(StatusCode::TOO_MANY_REQUESTS);
    }
    sessions
        .challenges
        .insert(id.clone(), (identity, now() + 120, challenge));
    options["id"] = id.into();
    Ok(Json(options))
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Finish {
    id: String,
    assertion: Value,
}
async fn finish(
    State(auth): State<Shared>,
    axum::Extension(identity): axum::Extension<Identity>,
    Json(input): Json<Finish>,
) -> Result<Response, Failure> {
    // Burn before verification: retries, errors and identity mismatches require a new ceremony.
    let (bound, expiry, challenge) = auth
        .sessions
        .lock()
        .await
        .challenges
        .remove(&input.id)
        .ok_or(StatusCode::FORBIDDEN)?;
    if bound != identity || expiry <= now() {
        return Err(StatusCode::FORBIDDEN);
    }
    let config = auth.config.clone();
    let passkey = tokio::task::spawn_blocking(move || {
        let signed = store()?.verify_sign_in(
            &config.hostname,
            &format!("https://{}", config.hostname),
            &challenge,
            input.assertion,
        )?;
        veg_common::authz::Result::Ok(signed.media_pin()?.cose_key)
    })
    .await
    .map_err(|_| StatusCode::SERVICE_UNAVAILABLE)?
    .map_err(|_| StatusCode::FORBIDDEN)?;
    let token = open_session(&auth, identity, &passkey, pinned).await?;
    Ok((
        [("set-cookie", cookie(&token))],
        Json(json!({"signed_in":true})),
    )
        .into_response())
}

/// The passkey that root published. There is none while it is being replaced.
fn pinned() -> Option<String> {
    let pin = std::fs::read(PIN).ok()?;
    let pin: veg_common::authz::Owner = serde_json::from_slice(&pin).ok()?;
    Some(pin.media_pin().ok()?.cose_key)
}
/// The passkey can be replaced while a sign-in with the lost one is being checked. Look again at the
/// one that is pinned, under the same lock that `then_sign_out` ends the sessions with.
async fn open_session(
    auth: &Auth,
    identity: Identity,
    passkey: &str,
    pinned: impl FnOnce() -> Option<String>,
) -> Result<String, Failure> {
    let token = B64.encode(random(32)?);
    let mut sessions = auth.sessions.lock().await;
    if pinned().as_deref() != Some(passkey) {
        return Err(StatusCode::FORBIDDEN);
    }
    if sessions.passkey != passkey {
        sessions.sessions.clear();
        sessions.passkey = passkey.into();
    }
    let time = now();
    sessions.sessions.retain(|_, (_, exp, _)| *exp > time);
    if sessions.sessions.len() >= 128 {
        return Err(StatusCode::TOO_MANY_REQUESTS);
    }
    sessions
        .sessions
        .insert(token.clone(), (identity, time + IDLE, time + MAX));
    Ok(token)
}

#[cfg(test)]
mod tests;

#[cfg(test)]
pub fn test_identity() -> Identity {
    Identity {
        sub: "person".into(),
        email: "owner@example.test".into(),
    }
}
#[cfg(test)]
pub fn test_session() -> Shared {
    let auth = Auth::new(OwnerAccess {
        hostname: "owner.example.test".into(),
        team: "test".into(),
        audience: "a".repeat(64),
        email: "owner@example.test".into(),
    })
    .unwrap_or_else(|_| unreachable!());
    auth.sessions
        .try_lock()
        .unwrap_or_else(|_| unreachable!())
        .sessions
        .insert(
            "ab".repeat(32),
            (test_identity(), now() + IDLE, now() + MAX),
        );
    auth
}

#[cfg(test)]
pub async fn test_service(keys: Vec<Value>, service: bool) -> Shared {
    let config = OwnerAccess {
        hostname: "owner.example.test".into(),
        team: "test".into(),
        audience: "b".repeat(64),
        email: "owner@example.test".into(),
    };
    let auth = if service {
        Auth::service(config, "client.access".into())
    } else {
        Auth::new(config)
    }
    .unwrap_or_else(|_| unreachable!());
    *auth.keys.lock().await = Cache {
        keys,
        expires: now() + 3600,
        last_fetch: Some(now()),
    };
    auth
}

// The Access identity middleware covers this route; no session or bearer bypass.
async fn bootstrap(
    State(auth): State<Shared>,
    axum::Extension(_identity): axum::Extension<Identity>,
    Json(request): Json<Value>,
) -> Result<Json<Value>, Failure> {
    let identity: Value = serde_json::from_slice(
        &std::fs::read("/var/lib/vegetableos-hub-public/identity.json")
            .map_err(|_| StatusCode::SERVICE_UNAVAILABLE)?,
    )
    .map_err(|_| StatusCode::SERVICE_UNAVAILABLE)?;
    let node = identity["node_id"]
        .as_str()
        .ok_or(StatusCode::SERVICE_UNAVAILABLE)?;
    let relay = crate::api::local_node(node.into(), vec!["bootstrap".into(), request.to_string()]);
    let response = if request["action"] == "finish" {
        then_sign_out(auth, relay, pinned).await?
    } else {
        relay.await
    };
    let response = response.map_err(|_| StatusCode::SERVICE_UNAVAILABLE)?;
    bootstrap_response(&response.0.to_string())
}
/// A new passkey ends every session that the one before it opened, whatever the answer was and also
/// when the browser is gone before it. A refused attempt ends none.
async fn then_sign_out<T: Send + 'static>(
    auth: Shared,
    relay: impl Future<Output = T> + Send + 'static,
    pinned: impl FnOnce() -> Option<String> + Send + 'static,
) -> Result<T, Failure> {
    tokio::spawn(async move {
        let answer = relay.await;
        let mut sessions = auth.sessions.lock().await;
        if pinned().as_ref() != Some(&sessions.passkey) {
            sessions.sessions.clear();
        }
        drop(sessions);
        answer
    })
    .await
    .map_err(|_| StatusCode::SERVICE_UNAVAILABLE)
}

fn bootstrap_response(response: &str) -> Result<Json<Value>, Failure> {
    let value: Value =
        serde_json::from_str(response).map_err(|_| StatusCode::SERVICE_UNAVAILABLE)?;
    if value.get("error").is_some() {
        return Err(StatusCode::FORBIDDEN);
    }
    Ok(Json(value))
}
