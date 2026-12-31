use base64::{
    engine::general_purpose::{STANDARD as B64_STD, URL_SAFE_NO_PAD as B64_URL},
    Engine as _,
};
use mofid_core::{redact_secrets, LoginOutcome, MofidPanel, ProviderError};
use rand::RngCore;
use regex::Regex;
use reqwest::{header, redirect, Client, Url};
use serde_json::{json, Value};
use sha2::{Digest, Sha256};
use std::collections::HashMap;
use std::sync::{OnceLock, RwLock};
use std::time::{Duration, Instant};
use uuid::Uuid;

const BROWSER_UA: &str =
    "Mozilla/5.0 (Windows NT 10.0; Win64; x64) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/131.0.0.0 Safari/537.36";
const AUTHORITY: &str = "https://login.emofid.com";

#[derive(Clone)]
struct PendingOidc {
    client_id: String,
    redirect_uri: String,
    code_verifier: String,
    form_action: String,
    hidden_fields: Vec<(String, String)>,
    captcha_field: Option<String>,
    cookies: Vec<(String, String)>,
    created_at: Instant,
}

/// Battle-tested Mofid OIDC PKCE (S256) Login Engine ported from Alchimist Mercury.
/// Supports EasyTrader (`easy_pkce`), Mofid Online (`mofidTitan`), and Hamrah Plus (`mofidAtlas`/`mofidTitan`).
pub struct MofidOidcClient {
    no_redirect: Client,
    api_client: Client,
    pending: RwLock<HashMap<String, PendingOidc>>,
}

impl Default for MofidOidcClient {
    fn default() -> Self {
        Self::new()
    }
}

impl MofidOidcClient {
    pub fn new() -> Self {
        let no_redirect = Client::builder()
            .user_agent(BROWSER_UA)
            .redirect(redirect::Policy::none())
            .connect_timeout(Duration::from_secs(6))
            .timeout(Duration::from_secs(12))
            .build()
            .expect("oidc client");
        let api_client = Client::builder()
            .user_agent(BROWSER_UA)
            .connect_timeout(Duration::from_secs(5))
            .timeout(Duration::from_secs(10))
            .build()
            .expect("oidc api client");
        Self {
            no_redirect,
            api_client,
            pending: RwLock::new(HashMap::new()),
        }
    }

    fn client_params(panel: MofidPanel) -> (&'static str, &'static str, &'static str) {
        match panel {
            MofidPanel::EasyTrader => (
                "easy_pkce",
                "https://d.easytrader.ir/auth-callback",
                "easy2_api mts_api openid profile login_delegation-api",
            ),
            MofidPanel::MofidOnline => (
                "mofidTitan",
                "https://tg.mofidonline.com/signin-oidc",
                "openid profile contracts account mofidcard_web_client_api",
            ),
            MofidPanel::HamrahPlus => (
                "mofidTitan",
                "https://tg.mofidonline.com/signin-oidc",
                "openid profile contracts account mofidcard_web_client_api",
            ),
        }
    }

    pub async fn login(
        &self,
        account_id: &str,
        panel: MofidPanel,
        username: &str,
        password: &str,
        captcha_code: Option<&str>,
    ) -> Result<LoginOutcome, ProviderError> {
        if username.trim().is_empty() || password.trim().is_empty() {
            return Ok(LoginOutcome::Failed {
                message: "نام کاربری یا رمز عبور برای این اکانت وارد نشده است".into(),
            });
        }

        let (client_id, redirect_uri, scope) = Self::client_params(panel);
        let manual_cap = captcha_code
            .map(normalize_ascii_digits)
            .map(|s| s.trim().to_string())
            .filter(|s| !s.is_empty());

        let resumed = if manual_cap.is_some() {
            self.pending
                .read()
                .ok()
                .and_then(|m| m.get(account_id).cloned())
                .filter(|p| p.created_at.elapsed() < Duration::from_secs(240))
        } else {
            None
        };

        let (code_verifier, form_action, hidden_fields, captcha_field, mut cookies) =
            if let Some(p) = resumed {
                (
                    p.code_verifier,
                    p.form_action,
                    p.hidden_fields,
                    p.captcha_field,
                    p.cookies,
                )
            } else {
                let (cv, cc, state) = generate_pkce_pair();
                let mut auth_url = Url::parse(&format!("{AUTHORITY}/connect/authorize"))
                    .map_err(|e| ProviderError::Protocol(e.to_string()))?;
                auth_url
                    .query_pairs_mut()
                    .append_pair("client_id", client_id)
                    .append_pair("redirect_uri", redirect_uri)
                    .append_pair("response_type", "code")
                    .append_pair("scope", scope)
                    .append_pair("code_challenge", &cc)
                    .append_pair("code_challenge_method", "S256")
                    .append_pair("state", &state);

                let mut cookies = Vec::new();
                let (landed_url, html, immediate_code) = self
                    .follow_for_html_or_code(auth_url.as_str(), &mut cookies)
                    .await?;
                if let Some(code) = immediate_code {
                    let token = self
                        .exchange_code(client_id, &code, redirect_uri, &cv, &cookies)
                        .await?;
                    self.activate_if_easytrader(panel, &token).await;
                    return Ok(LoginOutcome::Authenticated {
                        token,
                        cookie_header: format_cookie_header(&cookies),
                        message: format!("ورود موفق به {} انجام شد", panel.label_fa()),
                    });
                }

                let action_raw =
                    extract_form_action(&html).unwrap_or_else(|| "/Login".to_string());
                let action_url = resolve_url(&landed_url, &action_raw);
                let hiddens = extract_hidden_inputs(&html);

                if let Some((img_src, cap_field)) = detect_captcha(&html) {
                    if manual_cap.is_none() {
                        let img_url = resolve_url(&landed_url, &img_src);
                        let b64 = self
                            .fetch_image_b64(&img_url, &landed_url, &mut cookies)
                            .await?;
                        if let Ok(mut guard) = self.pending.write() {
                            guard.insert(
                                account_id.to_string(),
                                PendingOidc {
                                    client_id: client_id.to_string(),
                                    redirect_uri: redirect_uri.to_string(),
                                    code_verifier: cv,
                                    form_action: action_url,
                                    hidden_fields: hiddens,
                                    captcha_field: cap_field,
                                    cookies,
                                    created_at: Instant::now(),
                                },
                            );
                        }
                        return Ok(LoginOutcome::CaptchaRequired {
                            captcha_image_base64: b64,
                            message: "سرور مفید کد امنیتی (کپچا) درخواست کرده است؛ لطفاً کد را وارد کنید"
                                .into(),
                        });
                    }
                }

                (cv, action_url, hiddens, None, cookies)
            };

        let mut form: Vec<(String, String)> = vec![
            ("Username".into(), username.trim().to_string()),
            ("Password".into(), password.to_string()),
        ];
        if let Some(cap) = manual_cap {
            let f = captcha_field.unwrap_or_else(|| "DNTCaptchaInputText".into());
            form.push((f, cap));
        }
        for (k, v) in &hidden_fields {
            if !form.iter().any(|(ek, _)| ek.eq_ignore_ascii_case(k)) {
                form.push((k.clone(), v.clone()));
            }
        }

        let mut req = self
            .no_redirect
            .post(&form_action)
            .header(header::ACCEPT, "text/html,application/xhtml+xml,*/*;q=0.8")
            .header(header::ORIGIN, AUTHORITY)
            .header(header::REFERER, &form_action)
            .form(&form);
        if let Some(c) = format_cookie_header(&cookies) {
            req = req.header(header::COOKIE, c);
        }

        let resp = req
            .send()
            .await
            .map_err(|e| ProviderError::Network(redact_secrets(&e.to_string())))?;
        let status = resp.status();
        let loc = resp
            .headers()
            .get(header::LOCATION)
            .and_then(|v| v.to_str().ok())
            .map(str::to_string);
        collect_cookies(resp.headers(), &mut cookies);

        if status.is_redirection() {
            if let Some(loc_raw) = loc {
                let next_url = resolve_url(&form_action, &loc_raw);
                let code_opt = if let Some(c) = extract_query_param(&next_url, "code") {
                    Some(c)
                } else {
                    let (_, _, c2) = self
                        .follow_for_html_or_code(&next_url, &mut cookies)
                        .await?;
                    c2
                };
                if let Some(code) = code_opt {
                    let token = self
                        .exchange_code(client_id, &code, redirect_uri, &code_verifier, &cookies)
                        .await?;
                    if let Ok(mut g) = self.pending.write() {
                        g.remove(account_id);
                    }
                    self.activate_if_easytrader(panel, &token).await;
                    return Ok(LoginOutcome::Authenticated {
                        token,
                        cookie_header: format_cookie_header(&cookies),
                        message: format!("ورود موفق به {} انجام شد (اعتبار ۶ ساعت)", panel.label_fa()),
                    });
                }
            }
        }

        let body_html = resp.text().await.unwrap_or_default();
        if let Some((img_src, cap_field)) = detect_captcha(&body_html) {
            let img_url = resolve_url(&form_action, &img_src);
            if let Ok(b64) = self
                .fetch_image_b64(&img_url, &form_action, &mut cookies)
                .await
            {
                let hiddens = extract_hidden_inputs(&body_html);
                if let Ok(mut guard) = self.pending.write() {
                    guard.insert(
                        account_id.to_string(),
                        PendingOidc {
                            client_id: client_id.to_string(),
                            redirect_uri: redirect_uri.to_string(),
                            code_verifier,
                            form_action,
                            hidden_fields: hiddens,
                            captcha_field: cap_field,
                            cookies,
                            created_at: Instant::now(),
                        },
                    );
                }
                return Ok(LoginOutcome::CaptchaRequired {
                    captcha_image_base64: b64,
                    message: "کد امنیتی (کپچا) جدید از سمت مفید صادر شد".into(),
                });
            }
        }

        Ok(LoginOutcome::Failed {
            message: "ورود تایید نشد؛ نام کاربری/رمز عبور یا وضعیت دو مرحله‌ای حساب را بررسی کنید (یا توکن Bearer را مستقیم ثبت نمایید)"
                .into(),
        })
    }

    async fn activate_if_easytrader(&self, panel: MofidPanel, token: &str) {
        if panel != MofidPanel::EasyTrader {
            return;
        }
        let payload = json!({
            "uuid": Uuid::new_v4().to_string(),
            "appBuildNo": "63233",
            "width": 1920,
            "height": 1080,
            "devicePlatform": "Desktop",
            "platformInfo": BROWSER_UA
        });
        let _ = self
            .api_client
            .post("https://api-mts.orbis.easytrader.ir/easy/api/account/same-login")
            .bearer_auth(token)
            .header(header::ORIGIN, "https://d.easytrader.ir")
            .header(header::REFERER, "https://d.easytrader.ir/")
            .json(&payload)
            .send()
            .await;
    }

    async fn follow_for_html_or_code(
        &self,
        start_url: &str,
        cookies: &mut Vec<(String, String)>,
    ) -> Result<(String, String, Option<String>), ProviderError> {
        let mut current = start_url.to_string();
        for _ in 0..8 {
            if let Some(code) = extract_query_param(&current, "code") {
                return Ok((current, String::new(), Some(code)));
            }
            let mut req = self
                .no_redirect
                .get(&current)
                .header(header::ACCEPT, "text/html,application/xhtml+xml,*/*;q=0.8");
            if let Some(c) = format_cookie_header(cookies) {
                req = req.header(header::COOKIE, c);
            }
            let resp = req
                .send()
                .await
                .map_err(|e| ProviderError::Network(redact_secrets(&e.to_string())))?;
            collect_cookies(resp.headers(), cookies);
            if resp.status().is_redirection() {
                if let Some(loc) = resp.headers().get(header::LOCATION).and_then(|v| v.to_str().ok())
                {
                    current = resolve_url(&current, loc);
                    if let Some(code) = extract_query_param(&current, "code") {
                        return Ok((current, String::new(), Some(code)));
                    }
                    continue;
                }
            }
            let html = resp.text().await.unwrap_or_default();
            return Ok((current, html, None));
        }
        Ok((current, String::new(), None))
    }

    async fn exchange_code(
        &self,
        client_id: &str,
        code: &str,
        redirect_uri: &str,
        code_verifier: &str,
        cookies: &[(String, String)],
    ) -> Result<String, ProviderError> {
        let form = [
            ("grant_type", "authorization_code"),
            ("client_id", client_id),
            ("code", code),
            ("redirect_uri", redirect_uri),
            ("code_verifier", code_verifier),
        ];
        let mut req = self
            .api_client
            .post(format!("{AUTHORITY}/connect/token"))
            .form(&form);
        if let Some(c) = format_cookie_header(cookies) {
            req = req.header(header::COOKIE, c);
        }
        let resp = req
            .send()
            .await
            .map_err(|e| ProviderError::Network(redact_secrets(&e.to_string())))?;
        let val: Value = resp
            .json()
            .await
            .map_err(|e| ProviderError::Protocol(e.to_string()))?;
        val.get("access_token")
            .and_then(Value::as_str)
            .map(str::to_string)
            .ok_or_else(|| {
                ProviderError::Auth("دریافت access_token از login.emofid.com ناموفق بود".into())
            })
    }

    async fn fetch_image_b64(
        &self,
        img_url: &str,
        referer: &str,
        cookies: &mut Vec<(String, String)>,
    ) -> Result<String, ProviderError> {
        let mut req = self.no_redirect.get(img_url).header(header::REFERER, referer);
        if let Some(c) = format_cookie_header(cookies) {
            req = req.header(header::COOKIE, c);
        }
        let resp = req
            .send()
            .await
            .map_err(|e| ProviderError::Network(e.to_string()))?;
        collect_cookies(resp.headers(), cookies);
        let ct = resp
            .headers()
            .get(header::CONTENT_TYPE)
            .and_then(|v| v.to_str().ok())
            .unwrap_or("image/png")
            .to_string();
        let bytes = resp
            .bytes()
            .await
            .map_err(|e| ProviderError::Network(e.to_string()))?;
        Ok(format!("data:{ct};base64,{}", B64_STD.encode(bytes)))
    }
}

fn generate_pkce_pair() -> (String, String, String) {
    let mut vb = [0u8; 32];
    rand::thread_rng().fill_bytes(&mut vb);
    let verifier = B64_URL.encode(vb);
    let mut h = Sha256::new();
    h.update(verifier.as_bytes());
    let challenge = B64_URL.encode(h.finalize());
    let mut sb = [0u8; 16];
    rand::thread_rng().fill_bytes(&mut sb);
    let state = B64_URL.encode(sb);
    (verifier, challenge, state)
}

fn collect_cookies(headers: &header::HeaderMap, store: &mut Vec<(String, String)>) {
    for val in headers.get_all(header::SET_COOKIE) {
        if let Ok(s) = val.to_str() {
            if let Some(pair) = s.split(';').next() {
                if let Some((k, v)) = pair.split_once('=') {
                    let key = k.trim().to_string();
                    let value = v.trim().to_string();
                    if let Some(existing) = store.iter_mut().find(|(ek, _)| ek == &key) {
                        existing.1 = value;
                    } else {
                        store.push((key, value));
                    }
                }
            }
        }
    }
}

fn format_cookie_header(cookies: &[(String, String)]) -> Option<String> {
    if cookies.is_empty() {
        return None;
    }
    Some(
        cookies
            .iter()
            .map(|(k, v)| format!("{k}={v}"))
            .collect::<Vec<_>>()
            .join("; "),
    )
}

fn resolve_url(base: &str, loc: &str) -> String {
    let t = loc.trim();
    if t.starts_with("http://") || t.starts_with("https://") {
        return t.to_string();
    }
    if let Ok(b) = Url::parse(base) {
        if let Ok(j) = b.join(t) {
            return j.to_string();
        }
    }
    format!("{}{}", base.trim_end_matches('/'), t)
}

fn extract_query_param(raw_url: &str, key: &str) -> Option<String> {
    let u = Url::parse(raw_url).ok()?;
    u.query_pairs()
        .find(|(k, _)| k.eq_ignore_ascii_case(key))
        .map(|(_, v)| v.into_owned())
}

fn extract_form_action(html: &str) -> Option<String> {
    static RE: OnceLock<Regex> = OnceLock::new();
    let re = RE.get_or_init(|| Regex::new(r#"(?is)<form\b[^>]*\baction\s*=\s*["']([^"']+)["']"#).unwrap());
    re.captures(html)
        .and_then(|c| c.get(1))
        .map(|m| m.as_str().replace("&amp;", "&"))
}

fn extract_hidden_inputs(html: &str) -> Vec<(String, String)> {
    static TAG_RE: OnceLock<Regex> = OnceLock::new();
    static NAME_RE: OnceLock<Regex> = OnceLock::new();
    static VAL_RE: OnceLock<Regex> = OnceLock::new();
    let tag_re = TAG_RE.get_or_init(|| Regex::new(r"(?is)<input\b[^>]*>").unwrap());
    let name_re = NAME_RE.get_or_init(|| Regex::new(r#"(?is)\bname\s*=\s*["']([^"']+)["']"#).unwrap());
    let val_re = VAL_RE.get_or_init(|| Regex::new(r#"(?is)\bvalue\s*=\s*["']([^"']*)["']"#).unwrap());
    let mut out = Vec::new();
    for m in tag_re.find_iter(html) {
        let tag = m.as_str();
        if !tag.to_ascii_lowercase().contains("hidden") {
            continue;
        }
        if let Some(name) = name_re.captures(tag).and_then(|c| c.get(1)).map(|g| g.as_str()) {
            let val = val_re
                .captures(tag)
                .and_then(|c| c.get(1))
                .map(|g| g.as_str().replace("&amp;", "&"))
                .unwrap_or_default();
            out.push((name.to_string(), val));
        }
    }
    out
}

fn detect_captcha(html: &str) -> Option<(String, Option<String>)> {
    static IMG_RE: OnceLock<Regex> = OnceLock::new();
    static SRC_RE: OnceLock<Regex> = OnceLock::new();
    let img_re = IMG_RE.get_or_init(|| Regex::new(r"(?is)<img\b[^>]*>").unwrap());
    let src_re = SRC_RE.get_or_init(|| Regex::new(r#"(?is)\bsrc\s*=\s*["']([^"']+)["']"#).unwrap());
    let img_src = img_re.find_iter(html).find_map(|m| {
        let tag = m.as_str();
        if tag.to_ascii_lowercase().contains("captcha") {
            src_re
                .captures(tag)
                .and_then(|c| c.get(1))
                .map(|g| g.as_str().replace("&amp;", "&"))
        } else {
            None
        }
    })?;
    Some((img_src, Some("DNTCaptchaInputText".into())))
}

fn normalize_ascii_digits(raw: &str) -> String {
    raw.chars()
        .map(|c| match c {
            '۰'..='۹' => char::from_u32(('0' as u32) + (c as u32 - '۰' as u32)).unwrap_or(c),
            '٠'..='٩' => char::from_u32(('0' as u32) + (c as u32 - '٠' as u32)).unwrap_or(c),
            _ => c,
        })
        .collect()
}
