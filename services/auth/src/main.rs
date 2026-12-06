//! Login page + forward-auth backend for caddy.
//!
//! Stateless: the session cookie is `<expiry>.<hmac_sha256_hex(expiry)>` signed with `AUTH_SECRET`.
//!
//! ```text
//! GET  /auth/verify   200 when the cookie is valid, else 302 to /auth/login?rd=<original uri>
//! GET  /auth/login    login form        POST /auth/login   check user/password, set cookie, redirect to rd
//! GET  /auth/logout   clear cookie
//! ```
use axum::{
    body::Body,
    extract::{RawQuery, State},
    http::{header, HeaderMap, StatusCode},
    response::{IntoResponse, Response},
    routing::get,
    Router,
};
use hmac::{Hmac, Mac};
use sha2::Sha256;
use std::env;
use std::time::{Duration, SystemTime, UNIX_EPOCH};
use subtle::ConstantTimeEq;

type HmacSha256 = Hmac<Sha256>;

const COOKIE: &str = "homelab_session";
const DEFAULT_TTL: i64 = 30 * 24 * 3600; // 30 days

#[derive(Clone)]
struct Config {
    user: String,
    password: String,
    secret: String,
    ttl: i64,
}

fn now() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .expect("system clock before unix epoch")
        .as_secs() as i64
}

/// HMAC-SHA256 hex digest of the decimal expiry, keyed with the secret.
fn sign(secret: &str, exp: i64) -> String {
    let mut mac = HmacSha256::new_from_slice(secret.as_bytes()).expect("HMAC accepts any key length");
    mac.update(exp.to_string().as_bytes());
    mac.finalize()
        .into_bytes()
        .iter()
        .map(|b| format!("{b:02x}"))
        .collect()
}

fn make_token(cfg: &Config) -> String {
    let exp = now() + cfg.ttl;
    format!("{exp}.{}", sign(&cfg.secret, exp))
}

/// Constant-time check of `<expiry>.<sig>`: well-formed, unexpired, signature matches.
fn valid(cfg: &Config, token: &str) -> bool {
    let (exp_str, sig) = match token.split_once('.') {
        Some(parts) => parts,
        None => return false,
    };
    let exp: i64 = match exp_str.parse() {
        Ok(e) => e,
        Err(_) => return false,
    };
    if exp <= now() {
        return false;
    }
    let expected = sign(&cfg.secret, exp);
    bool::from(expected.as_bytes().ct_eq(sig.as_bytes()))
}

/// Same-origin paths only, no open redirect (`//evil` or absolute URLs fall back to `/`).
fn safe_rd(rd: &str) -> String {
    if rd.starts_with('/') && !rd.starts_with("//") {
        rd.to_string()
    } else {
        "/".to_string()
    }
}

/// Percent-encode everything outside the unreserved set (matches `urllib.parse.quote(safe='')`).
fn pct_encode(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for b in s.bytes() {
        if b.is_ascii_alphanumeric() || matches!(b, b'-' | b'.' | b'_' | b'~') {
            out.push(b as char);
        } else {
            out.push_str(&format!("%{b:02X}"));
        }
    }
    out
}

fn html_escape(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for c in s.chars() {
        match c {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            '"' => out.push_str("&quot;"),
            '\'' => out.push_str("&#39;"),
            _ => out.push(c),
        }
    }
    out
}

fn get_cookie(headers: &HeaderMap, name: &str) -> Option<String> {
    let raw = headers.get(header::COOKIE)?.to_str().ok()?;
    for part in raw.split(';') {
        if let Some((k, v)) = part.trim().split_once('=') {
            if k == name {
                return Some(v.to_string());
            }
        }
    }
    None
}

fn parse_params(input: &str) -> Vec<(String, String)> {
    form_urlencoded::parse(input.as_bytes())
        .map(|(k, v)| (k.into_owned(), v.into_owned()))
        .collect()
}

/// Look up a form/query param, falling back to `default` when absent or empty.
fn param_or<'a>(params: &'a [(String, String)], name: &str, default: &'a str) -> &'a str {
    params
        .iter()
        .find(|(k, _)| k.as_str() == name)
        .map(|(_, v)| v.as_str())
        .filter(|v| !v.is_empty())
        .unwrap_or(default)
}

fn redirect(status: StatusCode, location: &str) -> Response {
    Response::builder()
        .status(status)
        .header(header::LOCATION, location)
        .body(Body::empty())
        .expect("valid redirect response")
}

fn set_cookie(res: Response, value: &str) -> Response {
    let (mut parts, body) = res.into_parts();
    if let Ok(v) = header::HeaderValue::from_str(value) {
        parts.headers.insert(header::SET_COOKIE, v);
    }
    Response::from_parts(parts, body)
}

const PAGE: &str = r##"<!doctype html><html lang=en><meta charset=utf-8><title>Homelab · sign in</title>
<meta name=viewport content="width=device-width,initial-scale=1">
<style>
:root{color-scheme:dark}
body{margin:0;min-height:100vh;display:grid;place-items:center;font:16px/1.4 system-ui,sans-serif;
background:radial-gradient(80rem 40rem at 50% -10%,#1e293b,#0b1120 60%);color:#e2e8f0}
form{width:min(22rem,calc(100vw - 2rem));padding:2rem;border-radius:1rem;background:#0f172acc;
border:1px solid #1e293b;box-shadow:0 20px 60px #0008;backdrop-filter:blur(8px)}
h1{margin:0 0 .25rem;font-size:1.5rem;letter-spacing:.02em}p{margin:0 0 1.5rem;color:#94a3b8;font-size:.9rem}
label{display:block;margin:.9rem 0 .3rem;font-size:.8rem;color:#94a3b8;text-transform:uppercase;letter-spacing:.08em}
input{width:100%;box-sizing:border-box;padding:.7rem .8rem;border-radius:.5rem;border:1px solid #334155;
background:#020617;color:inherit;font:inherit}input:focus{outline:2px solid #38bdf8;border-color:transparent}
button{margin-top:1.4rem;width:100%;padding:.75rem;border:0;border-radius:.5rem;background:#38bdf8;color:#082f49;
font:inherit;font-weight:600;cursor:pointer}button:hover{background:#7dd3fc}
.err{margin:0 0 1rem;padding:.6rem .8rem;border-radius:.5rem;background:#7f1d1d55;border:1px solid #991b1b;color:#fecaca;font-size:.9rem}
</style>
<form method=post action=/auth/login autocomplete=on>
<h1>Homelab</h1><p>Sign in to continue</p>{{error}}
<input type=hidden name=rd value="{{rd}}">
<label for=u>Username</label><input id=u name=username required autofocus autocomplete=username>
<label for=p>Password</label><input id=p name=password type=password required autocomplete=current-password>
<button>Sign in</button></form></html>"##;

fn render_login_html(rd: &str, error: bool) -> String {
    let error_html = if error {
        "<p class=err>Wrong username or password.</p>"
    } else {
        ""
    };
    PAGE.replace("{{rd}}", &html_escape(rd)).replace("{{error}}", error_html)
}

fn render_login(rd: &str, error: bool) -> Response {
    Response::builder()
        .header(header::CONTENT_TYPE, "text/html; charset=utf-8")
        .header(header::CACHE_CONTROL, "no-store")
        .body(Body::from(render_login_html(rd, error)))
        .expect("valid login page response")
}

async fn verify(State(cfg): State<Config>, headers: HeaderMap) -> Response {
    let cookie = get_cookie(&headers, COOKIE).unwrap_or_default();
    if valid(&cfg, &cookie) {
        StatusCode::OK.into_response()
    } else {
        let rd = headers
            .get("x-forwarded-uri")
            .and_then(|v| v.to_str().ok())
            .unwrap_or("/");
        let rd = safe_rd(rd);
        redirect(StatusCode::FOUND, &format!("/auth/login?rd={}", pct_encode(&rd)))
    }
}

async fn login_get(RawQuery(query): RawQuery) -> Response {
    let params = parse_params(query.as_deref().unwrap_or(""));
    let rd = safe_rd(param_or(&params, "rd", "/"));
    let error = params.iter().any(|(k, _)| k == "e");
    render_login(&rd, error)
}

async fn login_post(State(cfg): State<Config>, headers: HeaderMap, body: String) -> Response {
    let params = parse_params(&body);
    let user = param_or(&params, "username", "");
    let pw = param_or(&params, "password", "");
    let rd = safe_rd(param_or(&params, "rd", "/"));

    let user_ok = bool::from(user.as_bytes().ct_eq(cfg.user.as_bytes()));
    let pw_ok = bool::from(pw.as_bytes().ct_eq(cfg.password.as_bytes()));

    if user_ok && pw_ok {
        let secure = headers
            .get("x-forwarded-proto")
            .and_then(|v| v.to_str().ok())
            == Some("https");
        let cookie = format!(
            "{COOKIE}={}; Path=/; Max-Age={}; HttpOnly; SameSite=Lax{}",
            make_token(&cfg),
            cfg.ttl,
            if secure { "; Secure" } else { "" }
        );
        set_cookie(redirect(StatusCode::SEE_OTHER, &rd), &cookie)
    } else {
        // Slow down guessing a little; add real rate limiting if this ever faces the open internet.
        tokio::time::sleep(Duration::from_secs(1)).await;
        redirect(
            StatusCode::SEE_OTHER,
            &format!("/auth/login?e=1&rd={}", pct_encode(&rd)),
        )
    }
}

async fn logout() -> Response {
    set_cookie(
        redirect(StatusCode::FOUND, "/auth/login"),
        &format!("{COOKIE}=; Path=/; Max-Age=0; HttpOnly; SameSite=Lax"),
    )
}

fn build_router(cfg: Config) -> Router {
    Router::new()
        .route("/auth/verify", get(verify))
        .route("/auth/login", get(login_get).post(login_post))
        .route("/auth/logout", get(logout))
        .with_state(cfg)
}

/// Required config values that are missing or empty. An empty `WEB_PASSWORD`
/// would let empty form values authenticate; an empty `AUTH_SECRET` would make
/// session tokens forgeable — refuse to start on either.
fn missing_config(user: &str, password: &str, secret: &str) -> Vec<&'static str> {
    let mut out = Vec::new();
    if user.is_empty() {
        out.push("WEB_USER");
    }
    if password.is_empty() {
        out.push("WEB_PASSWORD");
    }
    if secret.is_empty() {
        out.push("AUTH_SECRET");
    }
    out
}

#[tokio::main]
async fn main() {
    let user = env::var("WEB_USER").unwrap_or_default();
    let password = env::var("WEB_PASSWORD").unwrap_or_default();
    let secret = env::var("AUTH_SECRET").unwrap_or_default();
    let missing = missing_config(&user, &password, &secret);
    if !missing.is_empty() {
        panic!(
            "refusing to start: required env missing or empty: {}",
            missing.join(", ")
        );
    }
    let cfg = Config {
        user,
        password,
        secret,
        ttl: env::var("AUTH_TTL_SECONDS")
            .ok()
            .and_then(|v| v.parse().ok())
            .unwrap_or(DEFAULT_TTL),
    };
    let host = env::var("AUTH_HOST").unwrap_or_else(|_| "0.0.0.0".to_string());
    let port: u16 = env::var("AUTH_PORT")
        .ok()
        .and_then(|v| v.parse().ok())
        .unwrap_or(2024);

    let app = build_router(cfg);
    let listener = tokio::net::TcpListener::bind((host.as_str(), port))
        .await
        .expect("bind auth listener");
    println!("homelab auth on http://{host}:{port}");
    axum::serve(listener, app).await.expect("auth server error");
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn missing_config_lists_empty_required_values() {
        assert!(missing_config("u", "p", "s").is_empty());
        assert_eq!(missing_config("", "p", "s"), ["WEB_USER"]);
        assert_eq!(missing_config("u", "", "s"), ["WEB_PASSWORD"]);
        assert_eq!(missing_config("u", "p", ""), ["AUTH_SECRET"]);
        assert_eq!(
            missing_config("", "", ""),
            ["WEB_USER", "WEB_PASSWORD", "AUTH_SECRET"]
        );
    }

    fn cfg() -> Config {
        Config {
            user: "u".into(),
            password: "p".into(),
            secret: "s".into(),
            ttl: 3600,
        }
    }

    #[test]
    fn token_roundtrips() {
        let c = cfg();
        assert!(valid(&c, &make_token(&c)));
    }

    #[test]
    fn rejects_garbage_and_tampered() {
        let c = cfg();
        assert!(!valid(&c, "garbage"));
        assert!(!valid(&c, ""));
        assert!(!valid(&c, "notanumber.deadbeef"));

        let token = make_token(&c);
        let (exp, sig) = token.split_once('.').unwrap();
        let mut bad_sig = sig.as_bytes().to_vec();
        let last = bad_sig.len() - 1;
        bad_sig[last] = if bad_sig[last] == b'0' { b'1' } else { b'0' };
        let tampered = format!("{exp}.{}", String::from_utf8_lossy(&bad_sig));
        assert!(!valid(&c, &tampered));
    }

    #[test]
    fn rejects_expired() {
        let c = cfg();
        let past = now() - 10;
        let token = format!("{past}.{}", sign(&c.secret, past));
        assert!(!valid(&c, &token));
    }

    #[test]
    fn safe_rd_blocks_open_redirect() {
        assert_eq!(safe_rd("/admin/"), "/admin/");
        assert_eq!(safe_rd("//evil.example"), "/");
        assert_eq!(safe_rd("https://evil.example"), "/");
        assert_eq!(safe_rd(""), "/");
    }

    #[test]
    fn pct_encode_matches_python_quote() {
        assert_eq!(pct_encode("/admin/"), "%2Fadmin%2F");
        assert_eq!(pct_encode("a b"), "a%20b");
        assert_eq!(pct_encode("a-b_c.d~e"), "a-b_c.d~e");
    }

    #[test]
    fn html_escape_works() {
        assert_eq!(
            html_escape("<a href=\"x\">&'</a>"),
            "&lt;a href=&quot;x&quot;&gt;&amp;&#39;&lt;/a&gt;"
        );
    }

    #[test]
    fn cookie_extraction() {
        let mut headers = HeaderMap::new();
        headers.insert(
            header::COOKIE,
            "other=1; homelab_session=abc; x=2".parse().unwrap(),
        );
        assert_eq!(get_cookie(&headers, COOKIE).as_deref(), Some("abc"));
        assert_eq!(get_cookie(&headers, "missing"), None);
    }

    #[test]
    fn login_page_renders_rd_and_error() {
        let html = render_login_html("/admin/", true);
        assert!(html.contains("name=rd value=\"/admin/\""));
        assert!(html.contains("Wrong username"));

        let clean = render_login_html("/", false);
        assert!(clean.contains("name=rd value=\"/\""));
        assert!(!clean.contains("Wrong username"));

        // rd is escaped, so a quoted value cannot break out of the attribute
        let evil = render_login_html("\"><script>", false);
        assert!(evil.contains("&quot;&gt;&lt;script&gt;"));
        assert!(!evil.contains("\"><script>"));
    }

    #[test]
    fn param_or_falls_back() {
        let params = parse_params("rd=%2Fadmin%2F&e=1&empty=");
        assert_eq!(param_or(&params, "rd", "/"), "/admin/");
        assert_eq!(param_or(&params, "empty", "/"), "/");
        assert_eq!(param_or(&params, "missing", "/"), "/");
    }
}