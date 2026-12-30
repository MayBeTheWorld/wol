use crate::settings::SETTINGS;
use actix_web::HttpRequest;
use argon2::{Argon2, PasswordHash, PasswordHasher, PasswordVerifier, password_hash::SaltString};
use lazy_static::lazy_static;
use rand::{RngCore, rngs::OsRng};
use serde::Serialize;
use std::{
  collections::HashMap,
  sync::Mutex,
  time::{SystemTime, UNIX_EPOCH},
};
#[cfg(test)]
pub static TEST_LOCK: Mutex<()> = Mutex::new(());
pub const COOKIE: &str = "wol_admin";
pub const LIFETIME: u64 = 24 * 60 * 60;
#[derive(Clone)]
pub struct Session {
  pub username: String,
  pub csrf: String,
  pub expires: u64,
}
#[derive(Serialize)]
pub struct Info {
  pub configured: bool,
  pub authenticated: bool,
  pub username: Option<String>,
  pub csrf_token: Option<String>,
  pub expires_at: Option<u64>,
}
lazy_static! {
  static ref SESSIONS: Mutex<HashMap<String, Session>> = Mutex::new(HashMap::new());
  static ref ATTEMPTS: Mutex<HashMap<String, (u64, u32)>> = Mutex::new(HashMap::new());
}
pub fn now() -> u64 {
  SystemTime::now()
    .duration_since(UNIX_EPOCH)
    .unwrap_or_default()
    .as_secs()
}
fn token() -> String {
  let mut bytes = [0u8; 32];
  OsRng.fill_bytes(&mut bytes);
  bytes.iter().map(|b| format!("{b:02x}")).collect()
}
pub fn valid_password_length(password: &str) -> bool {
  password.chars().count() >= 8 && password.len() <= 1024
}
pub fn hash_password(password: &str) -> anyhow::Result<String> {
  let salt = SaltString::generate(&mut OsRng);
  Ok(
    Argon2::default()
      .hash_password(password.as_bytes(), &salt)?
      .to_string(),
  )
}
pub fn verify(password: &str, hash: &str) -> bool {
  PasswordHash::new(hash).ok().is_some_and(|h| {
    Argon2::default()
      .verify_password(password.as_bytes(), &h)
      .is_ok()
  })
}
pub fn session(req: &HttpRequest) -> Option<Session> {
  let cookie = req.cookie(COOKIE)?;
  let mut sessions = SESSIONS.lock().ok()?;
  sessions.retain(|_, s| s.expires > now());
  sessions.get(cookie.value()).cloned()
}
pub fn authenticated(req: &HttpRequest) -> bool {
  session(req).is_some()
}
pub fn info(req: &HttpRequest) -> Info {
  let configured = SETTINGS.read().map(|s| s.admin.is_some()).unwrap_or(false);
  let session = session(req);
  Info {
    configured,
    authenticated: session.is_some(),
    username: session.as_ref().map(|s| s.username.clone()),
    csrf_token: session.as_ref().map(|s| s.csrf.clone()),
    expires_at: session.map(|s| s.expires),
  }
}
pub fn create(username: String) -> (String, Session) {
  let id = token();
  let session = Session {
    username,
    csrf: token(),
    expires: now() + LIFETIME,
  };
  let mut sessions = SESSIONS.lock().expect("session lock");
  sessions.retain(|_, s| s.expires > now());
  // Bound memory even when valid credentials are used repeatedly.
  if sessions.len() >= 64 {
    sessions.clear();
  }
  sessions.insert(id.clone(), session.clone());
  (id, session)
}
pub fn revoke() {
  if let Ok(mut sessions) = SESSIONS.lock() {
    sessions.clear()
  }
}
pub fn csrf_valid(req: &HttpRequest) -> bool {
  session(req).is_some_and(|s| {
    req
      .headers()
      .get("X-CSRF-Token")
      .and_then(|v| v.to_str().ok())
      == Some(s.csrf.as_str())
  })
}
pub fn allow_attempt(req: &HttpRequest) -> bool {
  let key = req
    .peer_addr()
    .map(|a| a.ip().to_string())
    .unwrap_or_else(|| "unknown".into());
  let Ok(mut attempts) = ATTEMPTS.lock() else {
    return false;
  };
  let time = now();
  attempts.retain(|_, (start, _)| time.saturating_sub(*start) < 300);
  if !attempts.contains_key(&key) && attempts.len() >= 1024 {
    return false;
  }
  let entry = attempts.entry(key).or_insert((time, 0));
  entry.1 += 1;
  entry.1 <= 5
}
pub fn public_route(method: &str, path: &str) -> bool {
  (method == "GET"
    && (path == "/api/auth/info"
      || path == "/api/device/all"
      || path.starts_with("/api/device/status/")
      || !path.starts_with("/api/")))
    || (method == "POST" && (path == "/api/auth/login" || path == "/api/device/wake"))
}
pub fn same_origin(req: &HttpRequest) -> bool {
  let Some(origin) = req.headers().get("Origin") else {
    return true;
  };
  let Ok(origin) = origin.to_str() else {
    return false;
  };
  let Some(host) = req.headers().get("Host").and_then(|h| h.to_str().ok()) else {
    return false;
  };
  // Do not trust forwarded headers.
  let scheme = if req.app_config().secure() {
    "https"
  } else {
    "http"
  };
  origin == format!("{scheme}://{host}")
}
#[cfg(test)]
mod tests {
  use super::*;
  #[test]
  fn password_length_uses_eight_characters_and_a_byte_limit() {
    assert!(!valid_password_length("1234567"));
    assert!(valid_password_length("12345678"));
    assert!(!valid_password_length("密码七个字而已"));
    assert!(valid_password_length("密码八个字才够长"));
    assert!(!valid_password_length(&"x".repeat(1025)));
  }
  #[test]
  fn hashed_password() {
    let hash = hash_password("a sufficiently long test password").unwrap();
    assert!(hash.starts_with("$argon2id$"));
    assert!(verify("a sufficiently long test password", &hash));
    assert!(!verify("wrong", &hash));
  }
  #[test]
  fn routes_fail_closed() {
    assert!(public_route("POST", "/api/device/wake"));
    assert!(!public_route("POST", "/api/device/save"));
    assert!(!public_route("POST", "/api/device/power"));
    assert!(!public_route("POST", "/api/device/power/cancel"));
    assert!(!public_route("GET", "/api/device/power/status"));
    assert!(!public_route("POST", "/api/device/power/test"));
    assert!(!public_route("POST", "/api/auth/save"));
  }
  #[test]
  fn session_expiry_and_revoke() {
    let _guard = TEST_LOCK.lock().unwrap();
    let (id, _) = create("test".into());
    let req = actix_web::test::TestRequest::default()
      .cookie(actix_web::cookie::Cookie::new(COOKIE, id.clone()))
      .to_http_request();
    assert!(authenticated(&req));
    assert!(!csrf_valid(&req));
    SESSIONS.lock().unwrap().get_mut(&id).unwrap().expires = 0;
    assert!(!authenticated(&req));
    create("test".into());
    revoke();
    assert!(SESSIONS.lock().unwrap().is_empty());
  }
}
