use std::net::IpAddr;
use std::str::FromStr;

#[cfg(not(feature = "mas"))]
use reqwest::multipart;
use reqwest::Client;
use serde::{de::DeserializeOwned, Deserialize, Serialize};
use serde_json::{json, Value};

const PLATFORM_SERVERS_URL: &str = "https://nrlptt.com/api/platform-servers";

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PlatformServer {
    pub id: Option<i32>,
    pub name: String,
    pub host: String,
    pub port: String,
    pub online: i32,
    pub total: i32,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PlatformUser {
    pub id: i32,
    pub name: String,
    pub callsign: String,
    pub nickname: Option<String>,
    pub avatar: Option<String>,
    #[serde(default)]
    pub roles: Vec<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PlatformGroup {
    pub id: i32,
    pub name: String,
    #[serde(rename(deserialize = "type", serialize = "groupType"))]
    pub group_type: i32,
    #[serde(
        rename(deserialize = "online_dev_number", serialize = "onlineDevNumber"),
        alias = "onlineDevNumber"
    )]
    pub online_dev_number: i32,
    #[serde(
        rename(deserialize = "total_dev_number", serialize = "totalDevNumber"),
        alias = "totalDevNumber"
    )]
    pub total_dev_number: i32,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PlatformDevice {
    #[serde(default)]
    pub id: i32,
    #[serde(default)]
    pub name: String,
    pub callsign: String,
    #[serde(default)]
    pub ssid: u8,
    #[serde(
        rename(deserialize = "group_id", serialize = "groupId"),
        alias = "groupId",
        default
    )]
    pub group_id: i32,
    #[serde(
        rename(deserialize = "dev_model", serialize = "devModel"),
        alias = "devModel",
        default
    )]
    pub dev_model: Option<u8>,
    #[serde(
        rename(deserialize = "dev_model_name", serialize = "devModelName"),
        alias = "devModelName",
        alias = "model",
        default
    )]
    pub dev_model_name: Option<String>,
    #[serde(default, alias = "dmrId")]
    pub dmrid: Option<String>,
    #[serde(default)]
    pub qth: Option<String>,
    #[serde(default)]
    pub note: Option<String>,
    #[serde(
        rename(deserialize = "is_online", serialize = "isOnline"),
        alias = "isOnline",
        default
    )]
    pub is_online: bool,
}

impl PlatformDevice {
    pub fn cache_key(&self) -> String {
        format!("{}-{}", self.callsign.trim().to_ascii_uppercase(), self.ssid)
    }

    pub fn clean_qth(&self) -> Option<&str> {
        self.qth.as_deref().map(str::trim).filter(|s| !s.is_empty())
    }

    pub fn clean_model(&self) -> Option<&str> {
        self.dev_model_name
            .as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty())
    }

    pub fn clean_name(&self) -> Option<&str> {
        let name = self.name.trim();
        if name.is_empty() {
            return None;
        }
        let cs = self.callsign.trim();
        if name.eq_ignore_ascii_case(cs)
            || name.eq_ignore_ascii_case(&format!("{cs}-{}", self.ssid))
        {
            return None;
        }
        Some(name)
    }

    pub fn clean_dmrid(&self) -> Option<&str> {
        self.dmrid
            .as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty() && *s != "0")
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct LoginBootstrap {
    pub api_base: String,
    pub token: String,
    pub user: PlatformUser,
    pub groups: Vec<PlatformGroup>,
    pub current_group_id: i32,
    pub devices: Vec<PlatformDevice>,
    pub server: PlatformServer,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct GroupSnapshot {
    pub groups: Vec<PlatformGroup>,
    pub current_group_id: i32,
    pub devices: Vec<PlatformDevice>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PlatformRegisterPayload {
    pub callsign: String,
    pub name: String,
    pub phone: String,
    pub password: String,
    pub address: String,
    pub mail: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PlatformRegisterResult {
    pub code: i32,
    pub message: Option<String>,
}

#[derive(Debug, Deserialize)]
struct LoginEnvelope {
    code: i32,
    data: Option<LoginData>,
    message: Option<String>,
}

#[derive(Debug, Deserialize)]
struct LoginData {
    token: String,
}

#[derive(Debug, Deserialize)]
struct DataEnvelope<T> {
    code: i32,
    data: T,
}

#[derive(Debug, Deserialize)]
struct ItemsEnvelope<T> {
    code: i32,
    data: ItemsData<T>,
}

#[derive(Debug, Deserialize)]
struct ItemsData<T> {
    items: T,
}

pub async fn fetch_platform_servers() -> Result<Vec<PlatformServer>, String> {
    let client = http_client()?;
    let response = client
        .get(PLATFORM_SERVERS_URL)
        .send()
        .await
        .map_err(|err| format!("fetch platform servers failed: {err}"))?;
    let body = response
        .text()
        .await
        .map_err(|err| format!("read platform server list failed: {err}"))?;
    decode_platform_servers(&body)
}

pub async fn login(
    server: PlatformServer,
    username: String,
    password: String,
) -> Result<LoginBootstrap, String> {
    let client = http_client()?;
    let candidates = base_candidates(&server.host);
    let login_body = json!({
        "username": username,
        "password": password,
    });

    let (api_base, login_envelope): (String, LoginEnvelope) =
        post_json_candidates(&client, &candidates, "/user/login", None, &login_body).await?;
    if login_envelope.code != 20000 {
        return Err(login_envelope
            .message
            .unwrap_or_else(|| "login failed".into()));
    }
    let token = login_envelope
        .data
        .ok_or_else(|| "login response missing token".to_string())?
        .token;

    restore_session_with_client(&client, api_base, token, server, 0).await
}

pub async fn restore_session(
    api_base: String,
    token: String,
    server: PlatformServer,
    current_group_id: i32,
) -> Result<LoginBootstrap, String> {
    let client = http_client()?;
    restore_session_with_client(&client, api_base, token, server, current_group_id).await
}

pub async fn login_with_token(
    server: PlatformServer,
    token: String,
) -> Result<LoginBootstrap, String> {
    const HAMID_TOKEN_PREFIX: &str = "hamid_pat_";
    let token = token.trim();
    if !token.starts_with(HAMID_TOKEN_PREFIX) {
        return Err("invalid HAM ID token format".into());
    }

    let client = http_client()?;
    let candidates = base_candidates(&server.host);
    let mut last_error = String::new();
    let mut api_base: Option<String> = None;

    // 依次探测 http/https 候选地址；只有 /user/info 能被当前 token 验证通过时才继续。
    for candidate in candidates {
        match get_data::<PlatformUser>(&client, &candidate, "/user/info", Some(token)).await {
            Ok(_) => {
                api_base = Some(candidate);
                break;
            }
            Err(err) => last_error = err,
        }
    }

    let api_base = api_base.ok_or(last_error)?;
    restore_session_with_client(&client, api_base, token.to_string(), server, 0).await
}

struct OidcAuthorizeParams {
    provider_base_url: String,
    client_id: String,
    redirect_uri: String,
    scope: String,
    state: String,
    code_challenge: String,
    code_challenge_method: String,
    nonce: String,
    cookie_header: String,
}

enum OidcErr {
    Transport(String),
    Fatal(String),
}

fn oidc_http_client() -> Result<Client, String> {
    Client::builder()
        .user_agent("NRL Pulse/0.3.0")
        .redirect(reqwest::redirect::Policy::none())
        .timeout(std::time::Duration::from_secs(20))
        .connect_timeout(std::time::Duration::from_secs(10))
        .build()
        .map_err(|err| format!("build oidc http client failed: {err}"))
}

fn collect_set_cookies(
    headers: &reqwest::header::HeaderMap,
    target: &mut std::collections::BTreeMap<String, String>,
) {
    for val in headers.get_all(reqwest::header::SET_COOKIE) {
        let Ok(raw) = val.to_str() else { continue };
        let pair = raw.split(';').next().unwrap_or("").trim();
        let Some((k, v)) = pair.split_once('=') else {
            continue;
        };
        let name = k.trim();
        let value = v.trim();
        if !name.is_empty() {
            if value.is_empty() {
                target.remove(name);
            } else {
                target.insert(name.to_string(), value.to_string());
            }
        }
    }
}

fn format_cookie_header(cookies: &std::collections::BTreeMap<String, String>) -> String {
    cookies
        .iter()
        .map(|(k, v)| format!("{k}={v}"))
        .collect::<Vec<_>>()
        .join("; ")
}

fn same_host(a: &str, b: &str) -> bool {
    let (Ok(ua), Ok(ub)) = (reqwest::Url::parse(a.trim()), reqwest::Url::parse(b.trim())) else {
        return false;
    };
    match (ua.host_str(), ub.host_str()) {
        (Some(ha), Some(hb)) => ha.eq_ignore_ascii_case(hb),
        _ => false,
    }
}

fn resolve_redirect_url(base_url: &str, location: &str) -> Result<String, String> {
    let trimmed = location.trim();
    if trimmed.starts_with("http://") || trimmed.starts_with("https://") {
        return Ok(trimmed.to_string());
    }
    let base = reqwest::Url::parse(base_url).map_err(|e| e.to_string())?;
    base.join(trimmed)
        .map(|u| u.to_string())
        .map_err(|e| e.to_string())
}

fn parse_kv_query(raw: &str) -> std::collections::HashMap<String, String> {
    let mut map = std::collections::HashMap::new();
    for pair in raw.split('&') {
        if let Some((k, v)) = pair.split_once('=') {
            if !k.is_empty() {
                let decoded_k = reqwest::Url::parse(&format!("http://x/?{k}=1"))
                    .ok()
                    .and_then(|u| u.query_pairs().next().map(|(a, _)| a.into_owned()))
                    .unwrap_or_else(|| k.to_string());
                let decoded_v = reqwest::Url::parse(&format!("http://x/?k={v}"))
                    .ok()
                    .and_then(|u| u.query_pairs().next().map(|(_, b)| b.into_owned()))
                    .unwrap_or_else(|| v.to_string());
                map.insert(decoded_k, decoded_v);
            }
        }
    }
    map
}

fn query_param_from_url(url: &reqwest::Url, key: &str) -> Option<String> {
    if let Some(frag) = url.fragment() {
        if let Some((_, q)) = frag.split_once('?') {
            let map = parse_kv_query(q);
            if let Some(v) = map.get(key) {
                return Some(v.clone());
            }
        }
    }
    if let Some(q) = url.query() {
        let map = parse_kv_query(q);
        if let Some(v) = map.get(key) {
            return Some(v.clone());
        }
    }
    None
}

fn extract_oidc_error(target_url: &str, expected_origin: &str) -> Option<String> {
    if !same_host(target_url, expected_origin) {
        return None;
    }
    let url = reqwest::Url::parse(target_url.trim()).ok()?;
    query_param_from_url(&url, "oidc_error")
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty())
}

fn extract_oidc_callback_token(target_url: &str, expected_origin: &str) -> Option<String> {
    if !same_host(target_url, expected_origin) {
        return None;
    }
    let url = reqwest::Url::parse(target_url.trim()).ok()?;
    let fragment = url.fragment().unwrap_or("");
    let path = url.path();
    if !fragment.contains("oidc-callback") && !path.contains("oidc-callback") {
        return None;
    }
    query_param_from_url(&url, "token")
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty())
}

fn extract_json_error(val: Option<&Value>) -> String {
    let Some(v) = val else {
        return String::new();
    };
    for key in ["error_description", "error", "message", "reason"] {
        if let Some(s) = v.get(key).and_then(Value::as_str) {
            let trimmed = s.trim();
            if !trimmed.is_empty() {
                return trimmed.to_string();
            }
        }
    }
    String::new()
}

async fn oidc_start_login(client: &Client, api_base: &str) -> Result<OidcAuthorizeParams, OidcErr> {
    let mut current_url = format!("{}/user/oidc/login", api_base.trim_end_matches('/'));
    let mut cookies = std::collections::BTreeMap::new();
    let mut location: Option<String> = None;

    for attempt in 0..3 {
        let mut req = client
            .get(&current_url)
            .header("Accept", "text/html,application/json");
        let ch = format_cookie_header(&cookies);
        if !ch.is_empty() {
            req = req.header("Cookie", ch);
        }
        let resp = req
            .send()
            .await
            .map_err(|e| OidcErr::Transport(format!("请求服务器 OIDC 接口失败：{e}")))?;
        collect_set_cookies(resp.headers(), &mut cookies);
        let status = resp.status().as_u16();
        let raw_loc = resp
            .headers()
            .get(reqwest::header::LOCATION)
            .and_then(|v| v.to_str().ok())
            .unwrap_or("")
            .trim()
            .to_string();
        if !matches!(status, 301 | 302 | 303 | 307 | 308) || raw_loc.is_empty() {
            return Err(OidcErr::Fatal(format!(
                "当前服务器未启用 hamptt 登录（HTTP {status}）"
            )));
        }
        let resolved =
            resolve_redirect_url(&current_url, &raw_loc).map_err(OidcErr::Fatal)?;
        if let Some(err) = extract_oidc_error(&resolved, api_base) {
            return Err(OidcErr::Fatal(format!("当前服务器未启用 hamptt 登录：{err}")));
        }
        let is_auth_path = reqwest::Url::parse(&resolved)
            .map(|u| u.path().ends_with("/oauth/authorize"))
            .unwrap_or(false);
        if same_host(&resolved, api_base) && !is_auth_path && attempt + 1 < 3 {
            current_url = resolved;
            continue;
        }
        location = Some(resolved);
        break;
    }

    let authorize_url =
        location.ok_or_else(|| OidcErr::Fatal("服务器未返回 OIDC 授权地址".into()))?;
    let uri = reqwest::Url::parse(&authorize_url)
        .map_err(|_| OidcErr::Fatal("OIDC 授权地址格式无效".into()))?;
    let scheme = uri.scheme();
    let Some(host) = uri.host_str() else {
        return Err(OidcErr::Fatal("OIDC 授权地址缺少主机名".into()));
    };
    let raw_path = uri.path();
    if !matches!(scheme, "http" | "https") || !raw_path.ends_with("/oauth/authorize") {
        return Err(OidcErr::Fatal(
            "当前服务器的认证平台不支持直接接口登录".into(),
        ));
    }
    let path_prefix = raw_path
        .strip_suffix("/oauth/authorize")
        .unwrap_or("")
        .trim_end_matches('/');
    let provider_base_url = if let Some(port) = uri.port() {
        format!("{scheme}://{host}:{port}{path_prefix}")
    } else {
        format!("{scheme}://{host}{path_prefix}")
    };
    let q = parse_kv_query(uri.query().unwrap_or(""));
    let client_id = q.get("client_id").cloned().unwrap_or_default();
    let redirect_uri = q.get("redirect_uri").cloned().unwrap_or_default();
    let state = q.get("state").cloned().unwrap_or_default();
    if client_id.is_empty() || redirect_uri.is_empty() || state.is_empty() {
        return Err(OidcErr::Fatal("OIDC 授权参数不完整".into()));
    }
    let cookie_header = format_cookie_header(&cookies);
    if cookie_header.is_empty() {
        return Err(OidcErr::Fatal("服务器未返回 OIDC 会话 Cookie".into()));
    }
    Ok(OidcAuthorizeParams {
        provider_base_url,
        client_id,
        redirect_uri,
        scope: q.get("scope").cloned().unwrap_or_default(),
        state,
        code_challenge: q.get("code_challenge").cloned().unwrap_or_default(),
        code_challenge_method: q.get("code_challenge_method").cloned().unwrap_or_default(),
        nonce: q.get("nonce").cloned().unwrap_or_default(),
        cookie_header,
    })
}

async fn oidc_login_provider(
    client: &Client,
    provider_base: &str,
    username: &str,
    password: &str,
) -> Result<String, OidcErr> {
    let url = format!("{}/api/auth/login", provider_base.trim_end_matches('/'));
    let resp = client
        .post(&url)
        .header("Accept", "application/json")
        .json(&json!({ "username": username, "password": password }))
        .send()
        .await
        .map_err(|e| OidcErr::Fatal(format!("连接 hamptt 登录失败：{e}")))?;
    let status = resp.status().as_u16();
    let text = resp
        .text()
        .await
        .map_err(|e| OidcErr::Fatal(format!("读取 hamptt 登录响应失败：{e}")))?;
    let parsed = serde_json::from_str::<Value>(&text).ok();
    if status == 404 || status == 405 {
        return Err(OidcErr::Fatal(
            "当前服务器的认证平台不支持直接接口登录".into(),
        ));
    }
    if !(200..300).contains(&status) {
        let reason = extract_json_error(parsed.as_ref());
        return Err(OidcErr::Fatal(if reason.is_empty() {
            format!("hamptt 账号或密码错误（HTTP {status}）")
        } else {
            reason
        }));
    }
    let token = parsed
        .as_ref()
        .and_then(|v| v.get("token"))
        .and_then(Value::as_str)
        .map(str::trim)
        .unwrap_or("");
    if token.is_empty() {
        return Err(OidcErr::Fatal("hamptt 登录响应缺少 token".into()));
    }
    Ok(token.to_string())
}

async fn oidc_approve_authorize(
    client: &Client,
    params: &OidcAuthorizeParams,
    provider_token: &str,
) -> Result<String, OidcErr> {
    let url = format!("{}/oauth/authorize", params.provider_base_url.trim_end_matches('/'));
    let payload = json!({
        "client_id": params.client_id,
        "redirect_uri": params.redirect_uri,
        "scope": params.scope,
        "state": params.state,
        "code_challenge": params.code_challenge,
        "code_challenge_method": params.code_challenge_method,
        "nonce": params.nonce,
        "approve": true,
    });
    let resp = client
        .post(&url)
        .header("Accept", "application/json")
        .header("Authorization", format!("Bearer {provider_token}"))
        .json(&payload)
        .send()
        .await
        .map_err(|e| OidcErr::Fatal(format!("OIDC 授权请求失败：{e}")))?;
    let status = resp.status().as_u16();
    let text = resp
        .text()
        .await
        .map_err(|e| OidcErr::Fatal(format!("读取 OIDC 授权响应失败：{e}")))?;
    let parsed = serde_json::from_str::<Value>(&text).ok();
    if status == 404 || status == 405 {
        return Err(OidcErr::Fatal(
            "当前服务器的认证平台不支持直接授权".into(),
        ));
    }
    if !(200..300).contains(&status) {
        let reason = extract_json_error(parsed.as_ref());
        return Err(OidcErr::Fatal(if reason.is_empty() {
            format!("OIDC 授权失败（HTTP {status}）")
        } else {
            reason
        }));
    }
    let redirect = parsed
        .as_ref()
        .and_then(|v| v.get("redirect"))
        .and_then(Value::as_str)
        .map(str::trim)
        .unwrap_or("");
    if !redirect.starts_with("http://") && !redirect.starts_with("https://") {
        return Err(OidcErr::Fatal("OIDC 授权响应缺少回调地址".into()));
    }
    Ok(redirect.to_string())
}

async fn oidc_complete_callback(
    client: &Client,
    callback_url: &str,
    cookie_header: &str,
    api_base: &str,
) -> Result<String, OidcErr> {
    if !same_host(callback_url, api_base) {
        return Err(OidcErr::Fatal("OIDC 回调域名与当前服务器不匹配".into()));
    }
    let resp = client
        .get(callback_url)
        .header("Accept", "text/html,application/json")
        .header("Cookie", cookie_header)
        .send()
        .await
        .map_err(|e| OidcErr::Fatal(format!("OIDC 回调请求失败：{e}")))?;
    let status = resp.status().as_u16();
    let raw_loc = resp
        .headers()
        .get(reqwest::header::LOCATION)
        .and_then(|v| v.to_str().ok())
        .unwrap_or("")
        .trim()
        .to_string();
    if !matches!(status, 301 | 302 | 303 | 307 | 308) || raw_loc.is_empty() {
        return Err(OidcErr::Fatal(format!("OIDC 回调失败（HTTP {status}）")));
    }
    let resolved = resolve_redirect_url(callback_url, &raw_loc).map_err(OidcErr::Fatal)?;
    if let Some(err) = extract_oidc_error(&resolved, api_base) {
        return Err(OidcErr::Fatal(format!("OIDC 登录失败：{err}")));
    }
    extract_oidc_callback_token(&resolved, api_base)
        .ok_or_else(|| OidcErr::Fatal("OIDC 回调中未找到登录令牌".into()))
}

/// Direct hamptt (OIDC) username/password login against an NRL server,
/// ported from Android `OidcDirectLoginClient`.
pub async fn login_with_hamptt(
    server: PlatformServer,
    username: String,
    password: String,
) -> Result<LoginBootstrap, String> {
    let trimmed_user = username.trim();
    if trimmed_user.is_empty() || password.is_empty() {
        return Err("请输入 hamptt 账号（呼号/手机号）和密码".into());
    }
    let oidc_client = oidc_http_client()?;
    let candidates = base_candidates(&server.host);
    let mut last_err = String::new();
    let mut resolved: Option<(String, String)> = None;

    for candidate in candidates {
        let params = match oidc_start_login(&oidc_client, &candidate).await {
            Ok(p) => p,
            Err(OidcErr::Transport(e)) => {
                last_err = e;
                continue;
            }
            Err(OidcErr::Fatal(e)) => return Err(e),
        };
        let provider_token =
            oidc_login_provider(&oidc_client, &params.provider_base_url, trimmed_user, &password)
                .await
                .map_err(|e| match e {
                    OidcErr::Transport(s) | OidcErr::Fatal(s) => s,
                })?;
        let callback_url = oidc_approve_authorize(&oidc_client, &params, &provider_token)
            .await
            .map_err(|e| match e {
                OidcErr::Transport(s) | OidcErr::Fatal(s) => s,
            })?;
        let nrl_token =
            oidc_complete_callback(&oidc_client, &callback_url, &params.cookie_header, &candidate)
                .await
                .map_err(|e| match e {
                    OidcErr::Transport(s) | OidcErr::Fatal(s) => s,
                })?;
        resolved = Some((candidate, nrl_token));
        break;
    }

    let (api_base, nrl_token) =
        resolved.ok_or_else(|| if last_err.is_empty() { "无法连接服务器".into() } else { last_err })?;
    let client = http_client()?;
    restore_session_with_client(&client, api_base, nrl_token, server, 0).await
}

pub async fn fetch_current_device_group(
    server: String,
    callsign: String,
    ssid: u8,
) -> Result<i32, String> {
    let client = http_client()?;
    let candidates = base_candidates(&server);
    let body = json!({
        "callsign": callsign.trim().to_uppercase(),
        "ssid": ssid,
    });

    let mut last_error = String::new();
    for base in candidates {
        let response: Result<Value, String> = post_json_exact(
            &client,
            &base,
            "/device/get",
            None,
            &body,
        ).await;
        match response {
            Ok(value) => {
                let code = value.get("code").and_then(Value::as_i64).unwrap_or_default();
                if code != 20000 {
                    // 设备尚未心跳建档时，按协议默认落在 0 号公共群组。
                    return Ok(0);
                }
                let data = value.get("data").cloned().unwrap_or(Value::Null);
                let device = if data.is_object() {
                    data
                } else if data.get("item").map(Value::is_object).unwrap_or(false) {
                    data["item"].clone()
                } else {
                    Value::Null
                };
                if device.is_object() {
                    let device_callsign = device.get("callsign").and_then(Value::as_str).unwrap_or_default();
                    let device_ssid = device.get("ssid").and_then(Value::as_u64).unwrap_or(u64::MAX);
                    if device_callsign.eq_ignore_ascii_case(callsign.trim()) && device_ssid == ssid as u64 {
                        return Ok(device.get("group_id").and_then(Value::as_i64).unwrap_or(0) as i32);
                    }
                }
                return Ok(0);
            }
            Err(err) => last_error = err,
        }
    }
    Err(last_error)
}

pub async fn register(
    host: String,
    payload: PlatformRegisterPayload,
    license_filename: String,
    license_bytes: Vec<u8>,
) -> Result<PlatformRegisterResult, String> {
    #[cfg(feature = "mas")]
    {
        let _ = (host, payload, license_filename, license_bytes);
        return Err("当前分发渠道不提供账号注册".into());
    }
    #[cfg(not(feature = "mas"))]
    {
        let client = http_client()?;
        let candidates = base_candidates(&host);
        let (_api_base, value): (String, Value) = post_multipart_candidates(
            &client,
            &candidates,
            "/user/reg/create",
            &payload,
            &license_filename,
            &license_bytes,
        )
        .await?;
        let code = value
            .get("code")
            .and_then(Value::as_i64)
            .unwrap_or_default() as i32;
        let message = value
            .get("message")
            .and_then(Value::as_str)
            .map(str::to_string);
        Ok(PlatformRegisterResult { code, message })
    }
}

/// 账号删除（5.1.1(v)）：POST /user/delete，body 需带 /user/info 的 data.id，x-token 鉴权。
/// 外层 code 仅为接口状态；操作结果看 data.isok（0=成功）与 data.message。
pub async fn delete_account(api_base: String, token: String) -> Result<String, String> {
    let client = http_client()?;
    let info: Value = get_data(&client, &api_base, "/user/info", Some(&token)).await?;
    let uid = info
        .get("id")
        .cloned()
        .ok_or_else(|| "无法获取用户 ID，请重新登录后再试".to_string())?;
    let envelope: Value =
        post_json_exact(&client, &api_base, "/user/delete", Some(&token), &json!({ "id": uid })).await?;
    let code = envelope.get("code").and_then(Value::as_i64).unwrap_or_default() as i32;
    let outer = envelope
        .get("message")
        .and_then(Value::as_str)
        .unwrap_or_default()
        .to_string();
    if code != 20000 {
        return Err(if outer.is_empty() { format!("账号删除失败: code {code}") } else { outer });
    }
    let data = envelope.get("data");
    let inner = data
        .and_then(|d| d.get("message"))
        .and_then(Value::as_str)
        .unwrap_or_default()
        .to_string();
    let isok = data.and_then(|d| d.get("isok")).and_then(Value::as_i64).unwrap_or(-1);
    if isok != 0 {
        return Err(if inner.is_empty() { format!("账号删除失败: isok {isok}") } else { inner });
    }
    // 终验：同 token 复查 /user/info，仍可访问则判定删除未生效
    if get_data::<Value>(&client, &api_base, "/user/info", Some(&token))
        .await
        .is_ok()
    {
        return Err(if inner.is_empty() {
            "删除未生效，请稍后重试或联系支持".to_string()
        } else {
            format!("删除未生效: {inner}")
        });
    }
    Ok(inner)
}

pub async fn fetch_groups(
    api_base: String,
    token: String,
    current_group_id: i32,
) -> Result<GroupSnapshot, String> {
    let client = http_client()?;
    let groups = fetch_group_list_with_client(&client, &api_base, &token).await?;
    let target_group_id = resolve_group_id(&groups, current_group_id);
    let devices = if groups.iter().any(|group| group.id == target_group_id) {
        fetch_group_devices_with_client(&client, &api_base, Some(&token), target_group_id).await?
    } else {
        Vec::new()
    };
    Ok(GroupSnapshot {
        groups,
        current_group_id: target_group_id,
        devices,
    })
}

pub async fn fetch_group_devices(
    api_base: String,
    token: String,
    group_id: i32,
) -> Result<Vec<PlatformDevice>, String> {
    let client = http_client()?;
    fetch_group_devices_with_client(&client, &api_base, Some(&token), group_id).await
}

pub async fn fetch_group_devices_public(
    server_or_base: String,
    token: Option<String>,
    group_id: i32,
) -> Result<Vec<PlatformDevice>, String> {
    let client = http_client()?;
    let candidates = base_candidates(&server_or_base);
    let mut last_error = String::new();
    for base in candidates {
        match fetch_group_devices_with_client(&client, &base, token.as_deref(), group_id).await {
            Ok(devices) => return Ok(devices),
            Err(err) => last_error = err,
        }
    }
    Err(last_error)
}

pub async fn fetch_device_info(
    server_or_base: String,
    token: Option<String>,
    callsign: String,
    ssid: u8,
) -> Result<Option<PlatformDevice>, String> {
    let normalized = callsign.trim().to_uppercase();
    if normalized.is_empty() {
        return Ok(None);
    }
    let client = http_client()?;
    let candidates = base_candidates(&server_or_base);
    let body = json!({
        "callsign": normalized,
        "ssid": ssid,
    });
    let mut last_error = String::new();
    for base in candidates {
        match post_json_exact::<Value>(&client, &base, "/device/get", token.as_deref(), &body).await
        {
            Ok(value) => {
                let code = value.get("code").and_then(Value::as_i64).unwrap_or_default();
                if code != 20000 {
                    return Ok(None);
                }
                let parsed = extract_platform_devices(&value);
                let exact = parsed
                    .iter()
                    .find(|d| d.callsign.eq_ignore_ascii_case(&normalized) && d.ssid == ssid)
                    .cloned()
                    .or_else(|| parsed.into_iter().next());
                return Ok(exact);
            }
            Err(err) => last_error = err,
        }
    }
    Err(last_error)
}

pub async fn switch_group(
    api_base: String,
    token: String,
    callsign: String,
    ssid: u8,
    group_id: i32,
) -> Result<GroupSnapshot, String> {
    let client = http_client()?;
    let body = json!({
        "callsign": callsign,
        "ssid": ssid,
        "group_id": group_id,
    });
    let response: Value = post_json_exact(
        &client,
        &api_base,
        "/device/changegroupnrl",
        Some(&token),
        &body,
    )
    .await?;
    let code = response
        .get("code")
        .and_then(Value::as_i64)
        .unwrap_or_default();
    if code != 20000 {
        return Err(response
            .get("message")
            .and_then(Value::as_str)
            .unwrap_or("switch group failed")
            .to_string());
    }
    let message = response
        .get("data")
        .and_then(|data| data.get("message"))
        .and_then(Value::as_str)
        .unwrap_or_default();
    if !message.contains("成功") {
        return Err(if message.is_empty() {
            format!("switch group failed: {response}")
        } else {
            message.to_string()
        });
    }
    fetch_groups(api_base, token, group_id).await
}

async fn fetch_group_devices_with_client(
    client: &Client,
    api_base: &str,
    token: Option<&str>,
    group_id: i32,
) -> Result<Vec<PlatformDevice>, String> {
    let body = json!({ "group_id": group_id.to_string() });
    let mut last_err: Option<String> = None;
    match post_json_exact::<Value>(client, api_base, "/group/get", token, &body).await {
        Ok(value) => {
            let code = value.get("code").and_then(Value::as_i64).unwrap_or_default();
            if code == 20000 {
                let devices = extract_platform_devices(&value);
                if !devices.is_empty() || token.is_none() {
                    return Ok(devices);
                }
            } else {
                last_err = Some(format!("api returned code {code}"));
            }
        }
        Err(err) => last_err = Some(err),
    }
    if token.is_some() {
        let value: Value =
            post_json_exact(client, api_base, "/group/device/list", token, &body).await?;
        let code = value.get("code").and_then(Value::as_i64).unwrap_or_default();
        if code != 20000 {
            return Err(format!("api returned code {code}"));
        }
        return Ok(extract_platform_devices(&value));
    }
    Err(last_err.unwrap_or_else(|| "fetch group devices failed".into()))
}

async fn restore_session_with_client(
    client: &Client,
    api_base: String,
    token: String,
    server: PlatformServer,
    current_group_id: i32,
) -> Result<LoginBootstrap, String> {
    let user: PlatformUser = get_data(client, &api_base, "/user/info", Some(&token)).await?;
    let groups = fetch_group_list_with_client(client, &api_base, &token).await?;
    let selected_group_id = resolve_group_id(&groups, current_group_id);
    let devices = if groups.iter().any(|group| group.id == selected_group_id) {
        fetch_group_devices_with_client(client, &api_base, Some(&token), selected_group_id)
            .await
            .unwrap_or_default()
    } else {
        Vec::new()
    };
    Ok(LoginBootstrap {
        api_base,
        token,
        user,
        groups,
        current_group_id: selected_group_id,
        devices,
        server,
    })
}

async fn fetch_group_list_with_client(
    client: &Client,
    api_base: &str,
    token: &str,
) -> Result<Vec<PlatformGroup>, String> {
    let value: Value = post_json_exact(
        client,
        api_base,
        "/group/list/mini",
        Some(token),
        &json!({}),
    )
    .await?;
    let code = value
        .get("code")
        .and_then(Value::as_i64)
        .unwrap_or_default();
    if code != 20000 {
        return Err(format!("api returned code {}", code));
    }
    let data = value
        .get("data")
        .and_then(Value::as_array)
        .ok_or_else(|| format!("unexpected group list response: {value}"))?;
    data.iter().map(parse_platform_group).collect()
}

pub(crate) fn http_client() -> Result<Client, String> {
    Client::builder()
        .user_agent("NRL Pulse/0.1.0")
        .timeout(std::time::Duration::from_secs(10))
        .connect_timeout(std::time::Duration::from_secs(6))
        .build()
        .map_err(|err| format!("build http client failed: {err}"))
}

fn base_candidates(host: &str) -> Vec<String> {
    let trimmed = host.trim().trim_end_matches('/').to_string();
    if trimmed.starts_with("http://") || trimmed.starts_with("https://") {
        return vec![trimmed];
    }
    let is_ip = IpAddr::from_str(&trimmed).is_ok() || trimmed.eq_ignore_ascii_case("localhost");
    if is_ip {
        vec![format!("http://{trimmed}"), format!("https://{trimmed}")]
    } else {
        vec![format!("https://{trimmed}"), format!("http://{trimmed}")]
    }
}

#[cfg(not(feature = "mas"))]
fn build_register_form(
    payload: PlatformRegisterPayload,
    license_filename: String,
    license_bytes: Vec<u8>,
) -> Result<multipart::Form, String> {
    let mime = if license_filename.ends_with(".png") {
        "image/png"
    } else if license_filename.ends_with(".webp") {
        "image/webp"
    } else {
        "image/jpeg"
    };
    let license_part = multipart::Part::bytes(license_bytes)
        .file_name(license_filename)
        .mime_str(mime)
        .map_err(|err| format!("build upload part failed: {err}"))?;
    Ok(multipart::Form::new()
        .text("callsign", payload.callsign)
        .text("name", payload.name)
        .text("phone", payload.phone)
        .text("password", payload.password)
        .text("address", payload.address)
        .text("mail", payload.mail)
        .part("license", license_part))
}

async fn post_json_candidates<T: DeserializeOwned>(
    client: &Client,
    candidates: &[String],
    path: &str,
    token: Option<&str>,
    body: &Value,
) -> Result<(String, T), String> {
    let mut last_error = String::new();
    for base in candidates {
        match post_json_exact(client, base, path, token, body).await {
            Ok(value) => return Ok((base.clone(), value)),
            Err(err) => last_error = err,
        }
    }
    Err(last_error)
}

pub(crate) async fn post_json_exact<T: DeserializeOwned>(
    client: &Client,
    api_base: &str,
    path: &str,
    token: Option<&str>,
    body: &Value,
) -> Result<T, String> {
    let url = format!("{}{}", api_base.trim_end_matches('/'), path);
    let mut request = client.post(url).json(body);
    if let Some(token) = token {
        request = request.header("x-token", token);
    }
    let response = request
        .send()
        .await
        .map_err(|err| format!("request failed: {err}"))?;
    let status = response.status();
    let text = response
        .text()
        .await
        .map_err(|err| format!("read response failed: {err}"))?;
    if !status.is_success() {
        return Err(format!("http {} {}", status.as_u16(), text));
    }
    serde_json::from_str::<T>(&text)
        .map_err(|err| format!("decode response failed: {err}; body={text}"))
}

#[cfg(not(feature = "mas"))]
async fn post_multipart_candidates<T: DeserializeOwned>(
    client: &Client,
    candidates: &[String],
    path: &str,
    payload: &PlatformRegisterPayload,
    license_filename: &str,
    license_bytes: &[u8],
) -> Result<(String, T), String> {
    let mut last_error = String::new();
    for base in candidates {
        let current_form = build_register_form(
            payload.clone(),
            license_filename.to_string(),
            license_bytes.to_vec(),
        )?;
        match post_multipart_exact(client, base, path, current_form).await {
            Ok(value) => return Ok((base.clone(), value)),
            Err(err) => last_error = err,
        }
    }
    Err(last_error)
}

#[cfg(not(feature = "mas"))]
async fn post_multipart_exact<T: DeserializeOwned>(
    client: &Client,
    api_base: &str,
    path: &str,
    form: multipart::Form,
) -> Result<T, String> {
    let url = format!("{}{}", api_base.trim_end_matches('/'), path);
    let response = client
        .post(url)
        .multipart(form)
        .send()
        .await
        .map_err(|err| format!("request failed: {err}"))?;
    let status = response.status();
    let text = response
        .text()
        .await
        .map_err(|err| format!("read response failed: {err}"))?;
    if !status.is_success() {
        return Err(format!("http {} {}", status.as_u16(), text));
    }
    serde_json::from_str::<T>(&text)
        .map_err(|err| format!("decode response failed: {err}; body={text}"))
}

async fn get_data<T: DeserializeOwned>(
    client: &Client,
    api_base: &str,
    path: &str,
    token: Option<&str>,
) -> Result<T, String> {
    let url = format!("{}{}", api_base.trim_end_matches('/'), path);
    let mut request = client.get(url);
    if let Some(token) = token {
        request = request.header("x-token", token);
    }
    let response = request
        .send()
        .await
        .map_err(|err| format!("request failed: {err}"))?;
    let status = response.status();
    let text = response
        .text()
        .await
        .map_err(|err| format!("read response failed: {err}"))?;
    if !status.is_success() {
        return Err(format!("http {} {}", status.as_u16(), text));
    }
    let envelope = serde_json::from_str::<DataEnvelope<T>>(&text)
        .map_err(|err| format!("decode response failed: {err}; body={text}"))?;
    if envelope.code != 20000 {
        return Err(format!("api returned code {}", envelope.code));
    }
    Ok(envelope.data)
}

async fn post_items<T: DeserializeOwned>(
    client: &Client,
    api_base: &str,
    path: &str,
    token: Option<&str>,
    body: &Value,
) -> Result<T, String> {
    let value: Value = post_json_exact(client, api_base, path, token, body).await?;
    let code = value
        .get("code")
        .and_then(Value::as_i64)
        .unwrap_or_default();
    if code != 20000 {
        return Err(format!("api returned code {}", code));
    }
    if let Some(data) = value.get("data") {
        if let Ok(items) = serde_json::from_value::<ItemsData<T>>(data.clone()) {
            return Ok(items.items);
        }
        if let Ok(list) = serde_json::from_value::<T>(data.clone()) {
            return Ok(list);
        }
    }
    Err(format!("unexpected items response: {value}"))
}

fn decode_platform_servers(body: &str) -> Result<Vec<PlatformServer>, String> {
    if let Ok(list) = serde_json::from_str::<Vec<PlatformServer>>(body) {
        return Ok(list);
    }
    if let Ok(envelope) = serde_json::from_str::<ItemsEnvelope<Vec<PlatformServer>>>(body) {
        if envelope.code == 20000 {
            return Ok(envelope.data.items);
        }
    }
    if let Ok(value) = serde_json::from_str::<Value>(body) {
        if let Some(data) = value.get("data") {
            if let Ok(list) = serde_json::from_value::<Vec<PlatformServer>>(data.clone()) {
                return Ok(list);
            }
        }
    }
    Err(format!("unexpected platform server response: {body}"))
}

fn parse_platform_group(value: &Value) -> Result<PlatformGroup, String> {
    Ok(PlatformGroup {
        id: value
            .get("id")
            .and_then(Value::as_i64)
            .ok_or_else(|| format!("group missing id: {value}"))? as i32,
        name: value
            .get("name")
            .and_then(Value::as_str)
            .ok_or_else(|| format!("group missing name: {value}"))?
            .to_string(),
        group_type: value
            .get("type")
            .and_then(Value::as_i64)
            .ok_or_else(|| format!("group missing type: {value}"))? as i32,
        online_dev_number: value
            .get("online_dev_number")
            .or_else(|| value.get("onlineDevNumber"))
            .and_then(Value::as_i64)
            .unwrap_or_default() as i32,
        total_dev_number: value
            .get("total_dev_number")
            .or_else(|| value.get("totalDevNumber"))
            .and_then(Value::as_i64)
            .unwrap_or_default() as i32,
    })
}

fn resolve_group_id(groups: &[PlatformGroup], preferred_group_id: i32) -> i32 {
    if groups.iter().any(|group| group.id == preferred_group_id) {
        preferred_group_id
    } else {
        groups.first().map(|group| group.id).unwrap_or_default()
    }
}

fn value_as_i64(value: &Value) -> Option<i64> {
    match value {
        Value::Number(n) => n.as_i64().or_else(|| n.as_u64().map(|u| u as i64)),
        Value::String(s) => s.trim().parse::<i64>().ok(),
        _ => None,
    }
}

fn value_as_bool(value: &Value) -> bool {
    match value {
        Value::Bool(b) => *b,
        Value::Number(n) => n.as_i64().unwrap_or(0) == 1,
        Value::String(s) => matches!(s.trim().to_ascii_lowercase().as_str(), "1" | "true"),
        _ => false,
    }
}

fn value_as_non_empty_string(value: &Value) -> Option<String> {
    match value {
        Value::String(s) => {
            let trimmed = s.trim();
            if trimmed.is_empty() {
                None
            } else {
                Some(trimmed.to_string())
            }
        }
        Value::Number(n) => Some(n.to_string()),
        _ => None,
    }
}

fn is_single_device_object(obj: &serde_json::Map<String, Value>) -> bool {
    obj.contains_key("callsign") || obj.contains_key("id") || obj.contains_key("ssid")
}

pub fn parse_platform_device(value: &Value) -> Option<PlatformDevice> {
    let obj = value.as_object()?;
    let callsign = obj
        .get("callsign")
        .and_then(value_as_non_empty_string)?;
    let id = obj.get("id").and_then(value_as_i64).unwrap_or(0) as i32;
    let ssid = obj
        .get("ssid")
        .and_then(value_as_i64)
        .unwrap_or(1)
        .clamp(0, 255) as u8;
    let group_id = obj
        .get("group_id")
        .or_else(|| obj.get("groupId"))
        .and_then(value_as_i64)
        .unwrap_or(0) as i32;
    let dev_model = obj
        .get("dev_model")
        .or_else(|| obj.get("devModel"))
        .and_then(value_as_i64)
        .and_then(|v| u8::try_from(v).ok());
    let dev_model_name = obj
        .get("dev_model_name")
        .or_else(|| obj.get("devModelName"))
        .and_then(value_as_non_empty_string)
        .or_else(|| obj.get("model").and_then(value_as_non_empty_string));
    let dmrid = obj
        .get("dmrid")
        .or_else(|| obj.get("dmrId"))
        .and_then(value_as_non_empty_string)
        .filter(|s| s != "0");
    let qth = obj.get("qth").and_then(value_as_non_empty_string);
    let note = obj.get("note").and_then(value_as_non_empty_string);
    let name = obj
        .get("name")
        .and_then(value_as_non_empty_string)
        .unwrap_or_default();
    let is_online = obj
        .get("is_online")
        .or_else(|| obj.get("isOnline"))
        .or_else(|| obj.get("online"))
        .map(value_as_bool)
        .unwrap_or(false);

    Some(PlatformDevice {
        id,
        name,
        callsign,
        ssid,
        group_id,
        dev_model,
        dev_model_name,
        dmrid,
        qth,
        note,
        is_online,
    })
}

fn collect_device_values(container: &Value, out: &mut Vec<PlatformDevice>) {
    match container {
        Value::Array(arr) => {
            for item in arr {
                if let Some(dev) = parse_platform_device(item) {
                    out.push(dev);
                }
            }
        }
        Value::Object(map) => {
            if is_single_device_object(map) {
                if let Some(dev) = parse_platform_device(container) {
                    out.push(dev);
                }
            } else {
                for item in map.values() {
                    if let Some(dev) = parse_platform_device(item) {
                        out.push(dev);
                    }
                }
            }
        }
        _ => {}
    }
}

pub fn extract_platform_devices(value: &Value) -> Vec<PlatformDevice> {
    let Some(data) = value.get("data") else {
        return Vec::new();
    };
    let mut out = Vec::new();
    match data {
        Value::Array(_) => collect_device_values(data, &mut out),
        Value::Object(map) => {
            if let Some(container) = map
                .get("items")
                .or_else(|| map.get("devices"))
                .or_else(|| map.get("devmap"))
                .or_else(|| map.get("item"))
            {
                collect_device_values(container, &mut out);
            } else if is_single_device_object(map) {
                if let Some(dev) = parse_platform_device(data) {
                    out.push(dev);
                }
            }
        }
        _ => {}
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn extract_devices_from_devmap_object() {
        let payload = json!({
            "code": 20000,
            "data": {
                "id": 1254,
                "name": "音乐房",
                "devmap": {
                    "BA4TMI-250": {
                        "id": 7,
                        "callsign": "BA4TMI",
                        "ssid": 250,
                        "name": "南京节点",
                        "dev_model": 21,
                        "dev_model_name": "NRL-2100",
                        "qth": "江苏南京",
                        "dmrid": 4601234,
                        "is_online": 1,
                        "group_id": 1254
                    }
                }
            }
        });
        let devices = extract_platform_devices(&payload);
        assert_eq!(devices.len(), 1);
        let d = &devices[0];
        assert_eq!(d.cache_key(), "BA4TMI-250");
        assert_eq!(d.clean_model(), Some("NRL-2100"));
        assert_eq!(d.clean_qth(), Some("江苏南京"));
        assert_eq!(d.clean_name(), Some("南京节点"));
        assert_eq!(d.clean_dmrid(), Some("4601234"));
        assert_eq!(d.dev_model, Some(21));
        assert!(d.is_online);
    }

    #[test]
    fn extract_devices_from_items_array() {
        let payload = json!({
            "code": 20000,
            "data": {
                "items": [
                    {
                        "id": "9",
                        "callsign": "BH4RPN",
                        "ssid": "115",
                        "name": "BH4RPN-115",
                        "model": "Android",
                        "dev_model": "115",
                        "qth": "上海",
                        "dmrid": "0",
                        "online": true,
                        "group_id": "1"
                    }
                ]
            }
        });
        let devices = extract_platform_devices(&payload);
        assert_eq!(devices.len(), 1);
        let d = &devices[0];
        assert_eq!(d.id, 9);
        assert_eq!(d.ssid, 115);
        assert_eq!(d.group_id, 1);
        assert_eq!(d.dev_model, Some(115));
        assert_eq!(d.clean_model(), Some("Android"));
        assert_eq!(d.clean_qth(), Some("上海"));
        assert_eq!(d.clean_name(), None);
        assert_eq!(d.clean_dmrid(), None);
        assert!(d.is_online);
    }

    #[test]
    fn extract_device_from_single_object_data() {
        let payload = json!({
            "code": 20000,
            "data": {
                "callsign": "BG4HAM",
                "ssid": 100,
                "name": "家里台",
                "dev_model_name": "NRL-3100",
                "qth": "苏州",
                "is_online": 0
            }
        });
        let devices = extract_platform_devices(&payload);
        assert_eq!(devices.len(), 1);
        let d = &devices[0];
        assert_eq!(d.cache_key(), "BG4HAM-100");
        assert_eq!(d.clean_model(), Some("NRL-3100"));
        assert_eq!(d.clean_qth(), Some("苏州"));
        assert!(!d.is_online);
    }

    #[test]
    fn extract_oidc_callback_token_from_hash_fragment() {
        let tok = extract_oidc_callback_token(
            "https://js.nrlptt.com/#/oidc-callback?token=nrl_tok_123&foo=bar",
            "https://js.nrlptt.com",
        );
        assert_eq!(tok.as_deref(), Some("nrl_tok_123"));
    }

    #[test]
    fn extract_oidc_callback_token_rejects_wrong_host_or_route() {
        assert_eq!(
            extract_oidc_callback_token(
                "https://evil.example/#/oidc-callback?token=abc",
                "https://js.nrlptt.com",
            ),
            None
        );
        assert_eq!(
            extract_oidc_callback_token(
                "https://js.nrlptt.com/#/login?token=abc",
                "https://js.nrlptt.com",
            ),
            None
        );
    }

    #[test]
    fn extract_oidc_error_from_fragment() {
        assert_eq!(
            extract_oidc_error(
                "https://js.nrlptt.com/#/login?oidc_error=access_denied",
                "https://js.nrlptt.com",
            )
            .as_deref(),
            Some("access_denied")
        );
    }

    #[test]
    fn collect_and_format_cookies_works() {
        let mut headers = reqwest::header::HeaderMap::new();
        headers.append(
            reqwest::header::SET_COOKIE,
            "oidc_state=xyz123; Path=/; HttpOnly".parse().unwrap(),
        );
        headers.append(
            reqwest::header::SET_COOKIE,
            "sid=999; SameSite=Lax".parse().unwrap(),
        );
        let mut map = std::collections::BTreeMap::new();
        collect_set_cookies(&headers, &mut map);
        assert_eq!(format_cookie_header(&map), "oidc_state=xyz123; sid=999");
    }
}
