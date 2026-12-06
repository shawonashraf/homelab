//! Homelab admin: start / stop / restart the strata systemd user unit over HTTP.
//!
//! Runs on the host (not in docker) because it drives a host process via `systemctl --user`.
//! It is optional: strata is one of many possible LiteLLM backends and is not started by default.
//!
//! Auth: HTTP Basic (any user, password = `ADMIN_TOKEN`) or `Authorization: Bearer ADMIN_TOKEN`.
//!
//! ```text
//! GET  /          control page
//! GET  /status    {"unit": "active|inactive|...", "api": "ready|down", "models": [...]}
//! GET  /logs      last 60 journal lines of the unit
//! POST /start | /stop | /restart
//! ```
use axum::{
    body::Body,
    extract::{Request, State},
    http::{header, HeaderMap, StatusCode, Uri},
    middleware::{self, Next},
    response::Response,
    routing::get,
    Router,
};
use base64::{engine::general_purpose::STANDARD, Engine as _};
use serde_json::{json, Value};
use std::env;
use std::time::Duration;
use subtle::ConstantTimeEq;

#[derive(Clone)]
struct Config {
    token: String,
    unit: String,
    strata_url: String,
    strata_key: String,
}

const ACTIONS: [&str; 3] = ["start", "stop", "restart"];

const PAGE: &str = r##"<!doctype html><meta charset=utf-8><title>Strata control</title>
<meta name=viewport content="width=device-width,initial-scale=1">
<style>body{font:16px system-ui;max-width:48rem;margin:2rem auto;padding:0 1rem;background:#0f172a;color:#e2e8f0}
button{font:inherit;padding:.5rem 1rem;margin-right:.5rem;border:0;border-radius:.4rem;background:#334155;color:#fff;cursor:pointer}
button:disabled{opacity:.5}pre{background:#1e293b;padding:1rem;border-radius:.4rem;overflow:auto;max-height:24rem;font-size:13px}</style>
<h1>Strata control</h1><p id=s>loading…</p>
<p><button onclick="act('start')">Start</button><button onclick="act('restart')">Restart</button><button onclick="act('stop')">Stop</button></p>
<pre id=log></pre>
<script>
const $=id=>document.getElementById(id);
async function refresh(){const r=await(await fetch('status')).json();
$('s').textContent=`service: ${r.unit} · api: ${r.api} · models: ${r.models.join(', ')||'-'}`;
$('log').textContent=await(await fetch('logs')).text();}
async function act(a){for(const b of document.querySelectorAll('button'))b.disabled=true;
const r=await(await fetch(a,{method:'POST'})).json();if(!r.ok)alert(r.stderr||'failed');
for(const b of document.querySelectorAll('button'))b.disabled=false;refresh();}
refresh();setInterval(refresh,5000);
</script>"##;

/// Constant-time check of an `Authorization: Basic` or `Authorization: Bearer` header against the token.
fn authorized(headers: &HeaderMap, token: &str) -> bool {
    let hdr = match headers.get(header::AUTHORIZATION).and_then(|v| v.to_str().ok()) {
        Some(h) => h,
        None => return false,
    };
    let given = if let Some(b64) = hdr.strip_prefix("Basic ") {
        let decoded = match STANDARD.decode(b64.trim()) {
            Ok(d) => d,
            Err(_) => return false,
        };
        let text = String::from_utf8_lossy(&decoded);
        // password is everything after the first colon (username is ignored)
        match text.split_once(':') {
            Some((_, pw)) => pw.to_string(),
            None => return false,
        }
    } else if let Some(t) = hdr.strip_prefix("Bearer ") {
        t.trim().to_string()
    } else {
        return false
    };
    bool::from(given.as_bytes().ct_eq(token.as_bytes()))
}

async fn systemctl(cfg: &Config, action: &str) -> Result<std::process::Output, std::io::Error> {
    tokio::process::Command::new("systemctl")
        .arg("--user")
        .arg(action)
        .arg(&cfg.unit)
        .output()
        .await
}

/// Best-effort probe of the strata OpenAI-compatible `/v1/models` endpoint.
async fn check_api(cfg: &Config) -> (&'static str, Vec<String>) {
    let url = format!("{}/models", cfg.strata_url.trim_end_matches('/'));
    let key = cfg.strata_key.clone();
    let probe = tokio::task::spawn_blocking(move || {
        let resp = ureq::get(&url)
            .set("Authorization", &format!("Bearer {key}"))
            .timeout(Duration::from_secs(3))
            .call();
        resp.ok().and_then(|r| r.into_string().ok())
    });
    let body = match tokio::time::timeout(Duration::from_secs(4), probe).await {
        Ok(Ok(Some(b))) => b,
        _ => return ("down", Vec::new()),
    };
    match serde_json::from_str::<Value>(&body) {
        Ok(v) => {
            let models = v
                .get("data")
                .and_then(|d| d.as_array())
                .map(|arr| {
                    arr.iter()
                        .filter_map(|m| m.get("id").and_then(|i| i.as_str()).map(str::to_string))
                        .collect()
                })
                .unwrap_or_default();
            ("ready", models)
        }
        Err(_) => ("down", Vec::new()),
    }
}

async fn status(State(cfg): State<Config>) -> Response {
    let unit = match systemctl(&cfg, "is-active").await {
        Ok(o) => String::from_utf8_lossy(&o.stdout).trim().to_string(),
        Err(_) => "unknown".to_string(),
    };
    let (api, models) = check_api(&cfg).await;
    json_response(
        StatusCode::OK,
        &json!({"unit": unit, "api": api, "models": models}),
    )
}

async fn logs(State(cfg): State<Config>) -> Response {
    let out = tokio::process::Command::new("journalctl")
        .arg("--user")
        .arg("-u")
        .arg(&cfg.unit)
        .arg("-n")
        .arg("60")
        .arg("--no-pager")
        .arg("-o")
        .arg("short-iso")
        .output()
        .await;
    let body = match out {
        Ok(o) => String::from_utf8_lossy(&o.stdout).into_owned(),
        Err(_) => String::new(),
    };
    Response::builder()
        .header(header::CONTENT_TYPE, "text/plain; charset=utf-8")
        .body(Body::from(body))
        .expect("valid logs response")
}

async fn page() -> Response {
    Response::builder()
        .header(header::CONTENT_TYPE, "text/html; charset=utf-8")
        .body(Body::from(PAGE))
        .expect("valid page response")
}

async fn run_action(uri: Uri, State(cfg): State<Config>) -> Response {
    let action = uri.path().trim_matches('/');
    if !ACTIONS.contains(&action) {
        return json_response(StatusCode::NOT_FOUND, &json!({"error": "not found"}));
    }
    let (ok, stderr) = match systemctl(&cfg, action).await {
        Ok(o) => (o.status.success(), String::from_utf8_lossy(&o.stderr).trim().to_string()),
        Err(e) => (false, e.to_string()),
    };
    let code = if ok {
        StatusCode::OK
    } else {
        StatusCode::INTERNAL_SERVER_ERROR
    };
    json_response(code, &json!({"action": action, "ok": ok, "stderr": stderr}))
}

fn json_response(status: StatusCode, value: &Value) -> Response {
    Response::builder()
        .status(status)
        .header(header::CONTENT_TYPE, "application/json; charset=utf-8")
        .body(Body::from(value.to_string()))
        .expect("valid json response")
}

async fn require_auth(State(cfg): State<Config>, req: Request, next: Next) -> Response {
    if authorized(req.headers(), &cfg.token) {
        next.run(req).await
    } else {
        Response::builder()
            .status(StatusCode::UNAUTHORIZED)
            .header(header::WWW_AUTHENTICATE, "Basic realm=\"homelab\"")
            .body(Body::empty())
            .expect("valid 401 response")
    }
}

fn build_router(cfg: Config) -> Router {
    Router::new()
        .route("/", get(page))
        .route("/status", get(status))
        .route("/logs", get(logs))
        .route("/start", axum::routing::post(run_action))
        .route("/stop", axum::routing::post(run_action))
        .route("/restart", axum::routing::post(run_action))
        .layer(middleware::from_fn_with_state(cfg.clone(), require_auth))
        .with_state(cfg)
}

#[tokio::main]
async fn main() {
    let cfg = Config {
        token: env::var("ADMIN_TOKEN").expect("ADMIN_TOKEN must be set"),
        unit: env::var("STRATA_UNIT").unwrap_or_else(|_| "strata.service".to_string()),
        strata_url: env::var("STRATA_URL")
            .unwrap_or_else(|_| "http://127.0.0.1:2026/v1".to_string()),
        strata_key: env::var("STRATA_API_KEY").unwrap_or_default(),
    };
    let host = env::var("ADMIN_HOST").unwrap_or_else(|_| "127.0.0.1".to_string());
    let port: u16 = env::var("ADMIN_PORT")
        .ok()
        .and_then(|v| v.parse().ok())
        .unwrap_or(2027);

    let app = build_router(cfg.clone());
    let listener = tokio::net::TcpListener::bind((host.as_str(), port))
        .await
        .expect("bind admin listener");
    println!("homelab admin on http://{host}:{port} controlling {}", cfg.unit);
    axum::serve(listener, app).await.expect("admin server error");
}

#[cfg(test)]
mod tests {
    use super::*;

    fn headers_with(auth: Option<&str>) -> HeaderMap {
        let mut h = HeaderMap::new();
        if let Some(a) = auth {
            h.insert(header::AUTHORIZATION, a.parse().unwrap());
        }
        h
    }

    #[test]
    fn bearer_token_accepted() {
        assert!(authorized(&headers_with(Some("Bearer test-token")), "test-token"));
    }

    #[test]
    fn basic_token_accepted() {
        let cred = STANDARD.encode("admin:test-token");
        assert!(authorized(&headers_with(Some(&format!("Basic {cred}"))), "test-token"));
    }

    #[test]
    fn wrong_and_missing_rejected() {
        assert!(!authorized(&headers_with(None), "test-token"));
        assert!(!authorized(&headers_with(Some("Bearer nope")), "test-token"));
        let cred = STANDARD.encode("admin:nope");
        assert!(!authorized(&headers_with(Some(&format!("Basic {cred}"))), "test-token"));
        assert!(!authorized(&headers_with(Some("Digest abc")), "test-token"));
    }

    #[test]
    fn basic_password_with_colon() {
        // password may itself contain ':'; only the first colon separates user from password
        let cred = STANDARD.encode("admin:pass:word");
        assert!(authorized(&headers_with(Some(&format!("Basic {cred}"))), "pass:word"));
    }

    #[test]
    fn action_validation() {
        assert!(ACTIONS.contains(&"start"));
        assert!(ACTIONS.contains(&"stop"));
        assert!(ACTIONS.contains(&"restart"));
        assert!(!ACTIONS.contains(&"rm-rf"));
    }
}