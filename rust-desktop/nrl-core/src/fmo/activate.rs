//! FMO device activation: POST /api/device/activate to the certificate server
//! with an Ed25519-signed deterministic CBOR request. On success the returned
//! userCert/intermediateCert are written into the cert store and FMO (MQTT)
//! reconnects with the new identity.
//!
//! Ported from firmware src/services/fmo_activate.cpp / fmo_activate_core.cpp;
//! protocol details in docs/fmo-device-activate-api.md.

use crate::fmo::certstore::CertStore;
use crate::fmo::protocol::{self, CborValue};
use crate::fmo::state::FmoState;
use serde_json::{json, Value};
use sha2::{Digest, Sha256};
use std::path::{Path, PathBuf};

pub const DEFAULT_SERVER: &str = "www.hamptt.com";
const ACTIVATE_PATH: &str = "/api/device/activate";
const COUNTRY_CODE: &str = "CN";
const CONFIG_FILE: &str = "activate_config.json";

fn config_path(data_dir: &Path) -> PathBuf {
    data_dir.join(CONFIG_FILE)
}

/// Certificate server host (default www.hamptt.com), persisted in
/// fmo/activate_config.json.
pub fn get_server(data_dir: &Path) -> String {
    if let Ok(text) = std::fs::read_to_string(config_path(data_dir)) {
        if let Ok(v) = serde_json::from_str::<Value>(&text) {
            if let Some(s) = v.get("server").and_then(Value::as_str) {
                let s = s.trim();
                if !s.is_empty() {
                    return s.to_string();
                }
            }
        }
    }
    DEFAULT_SERVER.to_string()
}

pub fn set_server(data_dir: &Path, server: &str) -> Result<(), String> {
    let cleaned = server.trim().trim_end_matches('/');
    if cleaned.is_empty() || cleaned.len() > 128 {
        return Err("证书服务器地址为空或过长".into());
    }
    let text = serde_json::to_string_pretty(&json!({ "server": cleaned }))
        .map_err(|e| e.to_string())?;
    std::fs::write(config_path(data_dir), text).map_err(|e| format!("保存激活配置失败: {e}"))
}

/// Snapshot returned to the UI: configured server + this machine's binding ID
/// (48-bit derived ID, MAC-shaped; see crate::machine_id).
pub fn config(data_dir: &Path) -> Value {
    json!({
        "server": get_server(data_dir),
        "mac": crate::machine_id::stable_machine_id_string(),
    })
}

/// Load the device Ed25519 key from the cert store, generating and persisting a
/// fresh keypair on first activation. The seed (private key) never leaves this
/// machine. Returns (seed_b64, public_key).
pub async fn ensure_device_key(store: &CertStore) -> Result<(String, [u8; 32]), String> {
    let path = store.dir.join("cert_devicekey.json");
    if path.is_file() {
        let text = std::fs::read_to_string(&path)
            .map_err(|e| format!("cert_devicekey.json: {e}"))?;
        let v: Value = serde_json::from_str(&text)
            .map_err(|e| format!("cert_devicekey.json: {e}"))?;
        let seed = v
            .get("seed")
            .and_then(Value::as_str)
            .unwrap_or("")
            .to_string();
        let pub_key = v
            .get("pubKey")
            .and_then(Value::as_str)
            .and_then(protocol::decode_seed)
            .and_then(|b| <[u8; 32]>::try_from(b.as_slice()).ok());
        match (seed.is_empty(), pub_key) {
            (false, Some(pk)) => return Ok((seed, pk)),
            _ => return Err("设备密钥文件损坏，请手动导入 deviceKey JSON".into()),
        }
    }

    let mut obj = protocol::generate_keypair();
    obj.insert("type".into(), Value::String("deviceKey".into()));
    let seed = obj["seed"].as_str().unwrap_or("").to_string();
    let pub_key: [u8; 32] = protocol::decode_seed(obj["pubKey"].as_str().unwrap_or(""))
        .and_then(|b| b.try_into().ok())
        .ok_or_else(|| "设备密钥生成失败".to_string())?;
    store
        .import_json("cert_devicekey", Value::Object(obj), "activate")
        .await;
    Ok((seed, pub_key))
}

/// SHA-256 of the running executable; falls back to hashing the version string
/// when the exe cannot be read.
fn firmware_hash() -> [u8; 32] {
    if let Ok(exe) = std::env::current_exe() {
        if let Ok(bytes) = std::fs::read(&exe) {
            return Sha256::digest(&bytes).into();
        }
    }
    Sha256::digest(env!("CARGO_PKG_VERSION").as_bytes()).into()
}

/// All fields that go into the signed activate request.
pub struct ActivateFields<'a> {
    pub mac: [u8; 6],
    pub timestamp: u64,
    pub nonce: [u8; 6],
    pub firmware_version: &'a str,
    pub firmware_hash: [u8; 32],
    pub country_code: &'a str,
    pub device_public_key: [u8; 32],
}

/// Deterministic CBOR of the 10-element activateReq array (API doc §3).
/// The MAC is a 6-byte byte string, not text.
pub fn build_request_cbor(f: &ActivateFields) -> Vec<u8> {
    protocol::cbor_tbs(&[
        CborValue::Text("FMO".into()),
        CborValue::UInt(4),
        CborValue::Text("activateReq".into()),
        CborValue::Bytes(f.mac.to_vec()),
        CborValue::UInt(f.timestamp),
        CborValue::Bytes(f.nonce.to_vec()),
        CborValue::Text(f.firmware_version.to_string()),
        CborValue::Bytes(f.firmware_hash.to_vec()),
        CborValue::Text(f.country_code.to_string()),
        CborValue::Bytes(f.device_public_key.to_vec()),
    ])
}

/// JSON request body; all byte fields are hex (MAC uppercase, rest lowercase).
pub fn build_request_json(f: &ActivateFields, signature: &[u8]) -> Value {
    json!({
        "version": "4",
        "action": "activate",
        "mac": hex::encode(f.mac).to_uppercase(),
        "timestamp": f.timestamp,
        "firmwareVersion": f.firmware_version,
        "firmwareHash": hex::encode(f.firmware_hash),
        "countryCode": f.country_code,
        "devicePublicKey": hex::encode(f.device_public_key),
        "nonce": hex::encode(f.nonce),
        "signature": hex::encode(signature),
    })
}

/// Chinese messages for the platform error codes (firmware codeMessage()).
fn code_message(code: i64) -> Option<&'static str> {
    match code {
        1 => Some("本机 MAC 未绑定用户：请先在 hamptt.com 登记并绑定本机 MAC"),
        2 => Some("本机 MAC 未登记：请先在 hamptt.com 登记并绑定本机 MAC"),
        3 => Some("时间戳误差过大：请检查系统时间同步"),
        4 => Some("请求被判为重放：请稍后重试"),
        5 => Some("请求格式错误"),
        6 => Some("国家码受限"),
        7 => Some("设备或用户已被封禁"),
        8 => Some("超出申请频率限制（每 MAC 每小时 5 次）：请稍后重试"),
        9 => Some("设备签名验证失败"),
        10 => Some("平台 CA 未配置"),
        100 => Some("已转人工审核：请审核通过后重试"),
        _ => None,
    }
}

/// Run one activation round. Returns a human-readable success message; errors
/// are already mapped to Chinese hints.
pub async fn run(fmo: &FmoState) -> Result<String, String> {
    let mac = crate::machine_id::stable_machine_id()?;
    let (seed, pub_key) = ensure_device_key(&fmo.cert_store).await?;

    let fields = ActivateFields {
        mac,
        timestamp: protocol::now_ts() as u64,
        nonce: rand::random(),
        firmware_version: env!("CARGO_PKG_VERSION"),
        firmware_hash: firmware_hash(),
        country_code: COUNTRY_CODE,
        device_public_key: pub_key,
    };
    let cbor = build_request_cbor(&fields);
    let signature = protocol::sign(&seed, &cbor)?;
    let body = build_request_json(&fields, &signature);

    let server = get_server(&fmo.data_dir);
    let base = if server.starts_with("http://") || server.starts_with("https://") {
        server.trim_end_matches('/').to_string()
    } else {
        format!("https://{}", server.trim_end_matches('/'))
    };
    let client = crate::platform::http_client()?;
    let response: Value =
        crate::platform::post_json_exact(&client, &base, ACTIVATE_PATH, None, &body).await?;

    let result = response.get("result").and_then(Value::as_str).unwrap_or("");
    let code = response.get("code").and_then(Value::as_i64).unwrap_or(-1);
    if result != "ok" {
        if let Some(msg) = code_message(code) {
            return Err(msg.to_string());
        }
        let reason = response.get("reason").and_then(Value::as_str).unwrap_or("");
        return Err(if reason.is_empty() {
            format!("激活失败 code={code}")
        } else {
            format!("激活失败 code={code}：{reason}")
        });
    }

    let package = response.get("certPackage").cloned().unwrap_or(Value::Null);
    let user_cert = package.get("userCert").cloned().unwrap_or(Value::Null);
    let int_cert = package
        .get("intermediateCert")
        .cloned()
        .unwrap_or(Value::Null);
    if !user_cert.is_object() || !int_cert.is_object() {
        return Err("激活响应缺少证书包（certPackage）".into());
    }
    fmo.cert_store
        .import_json("cert_user", user_cert, "activate")
        .await;
    fmo.cert_store
        .import_json("cert_int", int_cert, "activate")
        .await;

    // Identity self-check before touching MQTT (key must match the new cert).
    let certs_dir = fmo.data_dir.join("certs");
    crate::fmo::fmo_auth::validate_identity(&certs_dir)?;

    let (callsign, uid) = crate::fmo::state::read_identity(&fmo.data_dir, "");
    let mut msg = format!("OK 已获取证书：{callsign} / UID {uid}");
    (fmo.emit)(json!({"type": "log", "level": "info", "msg": msg.clone()}));

    // Reconnect FMO (MQTT) with the new identity when it was connected.
    if fmo.mqtt_client.state_str().await == "connected" {
        fmo.disconnect_mqtt().await;
        if let Err(e) = fmo.connect_mqtt(false).await {
            (fmo.emit)(json!({"type": "log", "level": "warn",
                "msg": format!("激活后 MQTT 重连失败：{e}")}));
            msg = format!("{msg}（MQTT 重连失败：{e}）");
        }
    }
    Ok(msg)
}

fn extract_response_reason(json: Option<&Value>) -> String {
    let Some(v) = json else {
        return String::new();
    };
    for key in ["reason", "error", "message"] {
        if let Some(s) = v.get(key).and_then(Value::as_str) {
            let trimmed = s.trim();
            if !trimmed.is_empty() {
                return trimmed.to_string();
            }
        }
    }
    String::new()
}

pub(crate) fn extract_login_token(resp: &Value) -> Result<String, String> {
    let token = resp
        .get("token")
        .and_then(Value::as_str)
        .map(str::trim)
        .unwrap_or("");
    if token.is_empty() {
        return Err("HAM ID 登录响应无效：缺少 token".into());
    }
    Ok(token.to_string())
}

pub(crate) fn check_bind_response(resp: &Value) -> Result<(), String> {
    if let Some(r) = resp.get("result").and_then(Value::as_str) {
        let trimmed = r.trim();
        if !trimmed.is_empty() && trimmed != "ok" && trimmed != "success" {
            let code = resp.get("code").and_then(Value::as_i64).unwrap_or(-1);
            let reason = extract_response_reason(Some(resp));
            return Err(if reason.is_empty() {
                format!("设备绑定失败 code={code}")
            } else {
                format!("设备绑定失败 code={code}：{reason}")
            });
        }
    }
    if let Some(err) = resp.get("error").and_then(Value::as_str) {
        let trimmed = err.trim();
        if !trimmed.is_empty() {
            return Err(format!("设备绑定失败：{trimmed}"));
        }
    }
    Ok(())
}

async fn post_hamptt_json(
    client: &reqwest::Client,
    url: &str,
    token: Option<&str>,
    body: &Value,
    action: &str,
) -> Result<Value, String> {
    let mut req = client
        .post(url)
        .header("Accept", "application/json")
        .json(body);
    if let Some(tok) = token {
        let t = tok.trim();
        if !t.is_empty() {
            req = req
                .header("Authorization", format!("Bearer {t}"))
                .header("x-token", t);
        }
    }
    let response = req
        .send()
        .await
        .map_err(|e| format!("{action} 网络请求失败：{e}"))?;
    let status = response.status();
    let text = response
        .text()
        .await
        .map_err(|e| format!("{action} 读取响应失败：{e}"))?;
    let parsed = serde_json::from_str::<Value>(&text).ok();
    if !status.is_success() {
        let reason = extract_response_reason(parsed.as_ref());
        return Err(if reason.is_empty() {
            format!("{action} 失败（HTTP {}）", status.as_u16())
        } else {
            format!("{action} 失败（HTTP {}）：{reason}", status.as_u16())
        });
    }
    if text.trim().is_empty() {
        return Ok(Value::Object(Default::default()));
    }
    parsed.ok_or_else(|| format!("{action} 返回非 JSON 对象"))
}

async fn fetch_root_cert(client: &reqwest::Client, base: &str) -> Result<Value, String> {
    let url = format!("{}/api/ca/root.json", base.trim_end_matches('/'));
    let response = client
        .get(&url)
        .header("Accept", "application/json")
        .send()
        .await
        .map_err(|e| format!("获取根证书失败：{e}"))?;
    let status = response.status();
    let text = response
        .text()
        .await
        .map_err(|e| format!("获取根证书读取失败：{e}"))?;
    if !status.is_success() {
        let detail = if status.as_u16() == 404 {
            "服务端未发布根证书（HTTP 404）".to_string()
        } else {
            format!("HTTP {}", status.as_u16())
        };
        return Err(format!("获取根证书失败：{detail}"));
    }
    let val: Value =
        serde_json::from_str(&text).map_err(|_| "获取根证书失败：返回非 JSON 对象".to_string())?;
    if !val.is_object() {
        return Err("获取根证书失败：返回非 JSON 对象".into());
    }
    Ok(val)
}

/// Sign in to hamptt.com, auto-bind this desktop device, activate & install
/// user/intermediate/root certificates into the cert store, and validate identity.
pub async fn login_and_install(
    fmo: &FmoState,
    username: &str,
    password: &str,
) -> Result<String, String> {
    let user = username.trim();
    if user.is_empty() || password.is_empty() {
        return Err("请输入 hamptt 账号（呼号/手机号）和密码".into());
    }

    let server = get_server(&fmo.data_dir);
    let base = if server.starts_with("http://") || server.starts_with("https://") {
        server.trim_end_matches('/').to_string()
    } else {
        format!("https://{}", server.trim_end_matches('/'))
    };
    let client = crate::platform::http_client()?;

    // 1. Login hamptt.com
    let login_resp = post_hamptt_json(
        &client,
        &format!("{base}/api/auth/login"),
        None,
        &json!({ "username": user, "password": password }),
        "HAM ID 登录",
    )
    .await?;
    let token = extract_login_token(&login_resp)?;

    // 2. Bind this machine ID
    let mac = crate::machine_id::stable_machine_id()?;
    let mac_hex = hex::encode(mac).to_uppercase();
    let bind_resp = post_hamptt_json(
        &client,
        &format!("{base}/api/account/devices/bind"),
        Some(&token),
        &json!({ "mac": mac_hex, "model": "NRL Pulse Desktop" }),
        "设备绑定",
    )
    .await?;
    check_bind_response(&bind_resp)?;

    // 3. Sign activation request & issue certificates
    let (seed, pub_key) = ensure_device_key(&fmo.cert_store).await?;
    let fields = ActivateFields {
        mac,
        timestamp: protocol::now_ts() as u64,
        nonce: rand::random(),
        firmware_version: env!("CARGO_PKG_VERSION"),
        firmware_hash: firmware_hash(),
        country_code: COUNTRY_CODE,
        device_public_key: pub_key,
    };
    let cbor = build_request_cbor(&fields);
    let signature = protocol::sign(&seed, &cbor)?;
    let body = build_request_json(&fields, &signature);

    let response = post_hamptt_json(
        &client,
        &format!("{base}{ACTIVATE_PATH}"),
        Some(&token),
        &body,
        "证书申请",
    )
    .await?;
    let result = response.get("result").and_then(Value::as_str).unwrap_or("");
    let code = response.get("code").and_then(Value::as_i64).unwrap_or(-1);
    if result == "pending" || code == 100 {
        return Err(code_message(100).unwrap_or("已转人工审核").to_string());
    }
    if result != "ok" {
        if let Some(msg) = code_message(code) {
            return Err(msg.to_string());
        }
        let reason = extract_response_reason(Some(&response));
        return Err(if reason.is_empty() {
            format!("激活失败 code={code}")
        } else {
            format!("激活失败 code={code}：{reason}")
        });
    }

    let package = response.get("certPackage").cloned().unwrap_or(Value::Null);
    let user_cert = package.get("userCert").cloned().unwrap_or(Value::Null);
    let int_cert = package
        .get("intermediateCert")
        .cloned()
        .unwrap_or(Value::Null);
    if !user_cert.is_object() || !int_cert.is_object() {
        return Err("激活响应缺少证书包（certPackage）".into());
    }

    // 4. Fetch root CA cert and store full certificate bundle
    let root_cert = fetch_root_cert(&client, &base).await?;
    fmo.cert_store
        .import_json("cert_user", user_cert, "hamptt_login")
        .await;
    fmo.cert_store
        .import_json("cert_int", int_cert, "hamptt_login")
        .await;
    fmo.cert_store
        .import_json("cert_root", root_cert, "hamptt_login")
        .await;

    let certs_dir = fmo.data_dir.join("certs");
    crate::fmo::fmo_auth::validate_identity(&certs_dir)?;

    let (callsign, uid) = crate::fmo::state::read_identity(&fmo.data_dir, "");
    let mut msg = format!("已自动安装证书：{callsign} / UID {uid}");
    (fmo.emit)(json!({"type": "log", "level": "info", "msg": msg.clone()}));

    if fmo.mqtt_client.state_str().await == "connected" {
        fmo.disconnect_mqtt().await;
        if let Err(e) = fmo.connect_mqtt(false).await {
            (fmo.emit)(json!({"type": "log", "level": "warn",
                "msg": format!("安装证书后 MQTT 重连失败：{e}")}));
            msg = format!("{msg}（MQTT 重连失败：{e}）");
        }
    }
    Ok(msg)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Golden vector from docs/fmo-device-activate-api.md §3 (same as firmware
    /// tests/fmo_activate_test.cpp): byte-exact CBOR comparison.
    #[test]
    fn activate_cbor_golden_vector() {
        let fields = ActivateFields {
            mac: [0xD0, 0xCF, 0x13, 0x51, 0x0C, 0x4C],
            timestamp: 1783291391,
            nonce: [0x01, 0x02, 0x03, 0x04, 0x05, 0x06],
            firmware_version: "4.0.0",
            firmware_hash: [0x07; 32],
            country_code: "CN",
            device_public_key: hex::decode(
                "ED4928C628D1C2C6EAE90338905995612959273A5C63F93636C14614AC8737D1",
            )
            .unwrap()
            .try_into()
            .unwrap(),
        };
        let encoded = build_request_cbor(&fields);
        let expect = "8A63464D4F046B616374697661746552657146D0CF13510C4C1A6A4ADDFF\
4601020304050665342E302E30582007070707070707070707070707070707070707\
0707070707070707070707070762434E5820ED4928C628D1C2C6EAE903389059\
95612959273A5C63F93636C14614AC8737D1";
        assert_eq!(hex::encode(&encoded).to_uppercase(), expect);
    }

    #[test]
    fn request_json_field_shapes() {
        let fields = ActivateFields {
            mac: [0xD0, 0xCF, 0x13, 0x51, 0x0C, 0x4C],
            timestamp: 1783291391,
            nonce: [0x01, 0x02, 0x03, 0x04, 0x05, 0x06],
            firmware_version: "4.0.0",
            firmware_hash: [0x07; 32],
            country_code: "CN",
            device_public_key: [0xED; 32],
        };
        let body = build_request_json(&fields, &[0xAB; 64]);
        assert_eq!(body["version"], "4");
        assert_eq!(body["action"], "activate");
        assert_eq!(body["mac"], "D0CF13510C4C");
        assert_eq!(body["timestamp"], 1783291391);
        assert_eq!(body["firmwareVersion"], "4.0.0");
        assert_eq!(body["firmwareHash"].as_str().unwrap().len(), 64);
        assert_eq!(body["countryCode"], "CN");
        assert_eq!(body["devicePublicKey"].as_str().unwrap().len(), 64);
        assert_eq!(body["nonce"], "010203040506");
        assert_eq!(body["signature"].as_str().unwrap().len(), 128);
    }

    #[test]
    fn extract_login_token_validates_non_empty() {
        assert_eq!(
            extract_login_token(&json!({ "token": "  abc123  " })).unwrap(),
            "abc123"
        );
        assert!(extract_login_token(&json!({ "token": "   " })).is_err());
        assert!(extract_login_token(&json!({})).is_err());
    }

    #[test]
    fn check_bind_response_accepts_ok_and_rejects_errors() {
        assert!(check_bind_response(&json!({})).is_ok());
        assert!(check_bind_response(&json!({ "result": "ok" })).is_ok());
        assert!(check_bind_response(&json!({ "result": "success" })).is_ok());
        assert!(check_bind_response(&json!({ "result": "fail", "code": 42, "reason": "bad mac" })).is_err());
        assert!(check_bind_response(&json!({ "error": "unauthorized" })).is_err());
    }
}
