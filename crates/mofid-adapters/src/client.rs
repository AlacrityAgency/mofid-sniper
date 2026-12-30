use chrono::Utc;
use mofid_core::{
    parse_broker_order_response, redact_secrets, Account, HostRttStatus, MofidPanel, OrderRequest,
    OrderResult, OrderSide, OrderValidity, SymbolInfo, WarmupMethod,
};
use rand::Rng;
use reqwest::{header, Client, Method};
use serde_json::{json, Value};
use std::sync::RwLock;
use std::time::{Duration, Instant};
use thiserror::Error;
use uuid::Uuid;

const BROWSER_UA: &str =
    "Mozilla/5.0 (Windows NT 10.0; Win64; x64) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/131.0.0.0 Safari/537.36";

#[derive(Debug, Error)]
pub enum AdapterError {
    #[error("خطای شبکه: {0}")]
    Network(String),
    #[error("خطای پروتکل: {0}")]
    Protocol(String),
}

/// Isolated HTTP Keep-Alive connection pools for Mofid's two distinct backend hosts:
/// 1) `orbis_client` -> `api-mts.orbis.easytrader.ir` (EasyTrader)
/// 2) `gateway_client` -> `mofidonline.com/apigateway` (Mofid Online / Titan & Hamrah Plus / Atlas)
pub struct MofidAdapterPool {
    orbis_client: Client,
    gateway_client: Client,
    hamrah_order_from: RwLock<String>,
}

impl Default for MofidAdapterPool {
    fn default() -> Self {
        Self::new("Atlas".into())
    }
}

impl MofidAdapterPool {
    pub fn new(hamrah_order_from: String) -> Self {
        let build_pool = || {
            Client::builder()
                .user_agent(BROWSER_UA)
                .pool_idle_timeout(Duration::from_secs(90))
                .pool_max_idle_per_host(32)
                .tcp_nodelay(true)
                .tcp_keepalive(Duration::from_secs(30))
                .connect_timeout(Duration::from_secs(4))
                .timeout(Duration::from_secs(6))
                .build()
                .expect("failed to build reqwest keep-alive pool")
        };
        Self {
            orbis_client: build_pool(),
            gateway_client: build_pool(),
            hamrah_order_from: RwLock::new(hamrah_order_from),
        }
    }

    pub fn set_hamrah_order_from(&self, value: String) {
        if let Ok(mut guard) = self.hamrah_order_from.write() {
            *guard = if value.trim().is_empty() {
                "Atlas".into()
            } else {
                value.trim().to_string()
            };
        }
    }

    fn client_for(&self, panel: MofidPanel) -> &Client {
        match panel {
            MofidPanel::EasyTrader => &self.orbis_client,
            MofidPanel::MofidOnline | MofidPanel::HamrahPlus => &self.gateway_client,
        }
    }

    pub fn build_order_payload(&self, panel: MofidPanel, order: &OrderRequest) -> Value {
        let validity_code = match order.validity {
            OrderValidity::Day => 0,
            OrderValidity::GoodTillCancel => 2,
            OrderValidity::FillAndKill => 3,
        };
        match panel {
            MofidPanel::EasyTrader => {
                let side_num = match order.side {
                    OrderSide::Buy => 0,
                    OrderSide::Sell => 1,
                };
                let sym_name = if order.symbol_name.trim().is_empty() {
                    order.symbol_isin.as_str()
                } else {
                    order.symbol_name.as_str()
                };
                json!({
                    "order": {
                        "symbolIsin": order.symbol_isin,
                        "symbolName": sym_name,
                        "price": order.price,
                        "quantity": order.quantity,
                        "side": side_num,
                        "validityType": validity_code,
                        "orderFrom": 34
                    }
                })
            }
            MofidPanel::MofidOnline => {
                let side_str = match order.side {
                    OrderSide::Buy => "Buy",
                    OrderSide::Sell => "Sell",
                };
                json!({
                    "orderSide": side_str,
                    "price": order.price,
                    "quantity": order.quantity,
                    "symbolIsin": order.symbol_isin,
                    "validityType": validity_code,
                    "orderFrom": "Titan"
                })
            }
            MofidPanel::HamrahPlus => {
                let side_str = match order.side {
                    OrderSide::Buy => "Buy",
                    OrderSide::Sell => "Sell",
                };
                let order_from = self
                    .hamrah_order_from
                    .read()
                    .map(|g| g.clone())
                    .unwrap_or_else(|_| "Atlas".into());
                json!({
                    "orderSide": side_str,
                    "price": order.price,
                    "quantity": order.quantity,
                    "symbolIsin": order.symbol_isin,
                    "validityType": validity_code,
                    "orderFrom": order_from
                })
            }
        }
    }

    fn apply_panel_headers(
        &self,
        req: reqwest::RequestBuilder,
        panel: MofidPanel,
        token: &str,
    ) -> reqwest::RequestBuilder {
        let origin = panel.origin_url();
        let mut r = req
            .header(header::ACCEPT, "application/json, text/plain, */*")
            .header(header::ORIGIN, origin)
            .header(header::REFERER, format!("{origin}/"));
        if let Some(app_name) = panel.app_name_header() {
            r = r.header("x-appname", app_name);
        }
        let clean = token.trim().strip_prefix("Bearer ").unwrap_or(token.trim());
        if !clean.is_empty() {
            r = r.bearer_auth(clean);
        }
        r
    }

    /// Places a single order (either realistic Dry-Run simulation or live Mofid API call).
    pub async fn place_order(
        &self,
        account: &Account,
        token: Option<&str>,
        order: &OrderRequest,
        dry_run: bool,
        delta_ms: i64,
        dispatched_at: String,
    ) -> OrderResult {
        let log_id = Uuid::new_v4().to_string();

        if dry_run {
            let sim_rtt: u64 = {
                let mut rng = rand::thread_rng();
                match account.panel {
                    MofidPanel::EasyTrader => rng.gen_range(18..=46),
                    MofidPanel::MofidOnline => rng.gen_range(24..=58),
                    MofidPanel::HamrahPlus => rng.gen_range(26..=62),
                }
            };
            tokio::time::sleep(Duration::from_millis(sim_rtt)).await;
            let sim_rank = rand::thread_rng().gen_range(1..=48);
            let sim_vol = (sim_rank as i64 - 1) * rand::thread_rng().gen_range(1_200..=8_500);
            let sim_oid = format!(
                "DRY-{}-{}",
                match account.panel {
                    MofidPanel::EasyTrader => "ET",
                    MofidPanel::MofidOnline => "MO",
                    MofidPanel::HamrahPlus => "HP",
                },
                rand::thread_rng().gen_range(100_000..=999_999)
            );
            return OrderResult {
                id: log_id,
                account_id: account.id.clone(),
                account_title: account.title.clone(),
                panel: account.panel,
                symbol_isin: order.symbol_isin.clone(),
                symbol_name: order.symbol_name.clone(),
                side: order.side,
                price: order.price,
                quantity: order.quantity,
                success: true,
                http_status: 200,
                broker_order_id: Some(sim_oid.clone()),
                message: format!("[شبیه‌ساز] سفارش با موفقیت ثبت شد (شناسه: {sim_oid})"),
                delta_ms,
                rtt_ms: sim_rtt,
                queue_rank: Some(sim_rank),
                queue_volume_ahead: Some(sim_vol),
                dry_run: true,
                dispatched_at,
                timestamp: Utc::now(),
                cancelled: false,
            };
        }

        let Some(tok) = token.filter(|t| !t.trim().is_empty()) else {
            return OrderResult {
                id: log_id,
                account_id: account.id.clone(),
                account_title: account.title.clone(),
                panel: account.panel,
                symbol_isin: order.symbol_isin.clone(),
                symbol_name: order.symbol_name.clone(),
                side: order.side,
                price: order.price,
                quantity: order.quantity,
                success: false,
                http_status: 401,
                broker_order_id: None,
                message: "توکن احراز هویت برای این اکانت ثبت نشده یا منقضی شده است".into(),
                delta_ms,
                rtt_ms: 0,
                queue_rank: None,
                queue_volume_ahead: None,
                dry_run: false,
                dispatched_at,
                timestamp: Utc::now(),
                cancelled: false,
            };
        };

        let url = account.panel.order_endpoint();
        let payload = self.build_order_payload(account.panel, order);
        let client = self.client_for(account.panel);
        let req = self
            .apply_panel_headers(client.post(url), account.panel, tok)
            .json(&payload);

        let t0 = Instant::now();
        match req.send().await {
            Ok(resp) => {
                let rtt_ms = t0.elapsed().as_millis() as u64;
                let status = resp.status().as_u16();
                let body = resp.text().await.unwrap_or_default();
                let parsed = parse_broker_order_response(account.panel, status, &body);
                OrderResult {
                    id: log_id,
                    account_id: account.id.clone(),
                    account_title: account.title.clone(),
                    panel: account.panel,
                    symbol_isin: order.symbol_isin.clone(),
                    symbol_name: order.symbol_name.clone(),
                    side: order.side,
                    price: order.price,
                    quantity: order.quantity,
                    success: parsed.success,
                    http_status: status,
                    broker_order_id: parsed.broker_order_id,
                    message: redact_secrets(&parsed.message),
                    delta_ms,
                    rtt_ms,
                    queue_rank: None,
                    queue_volume_ahead: None,
                    dry_run: false,
                    dispatched_at,
                    timestamp: Utc::now(),
                    cancelled: false,
                }
            }
            Err(err) => {
                let rtt_ms = t0.elapsed().as_millis() as u64;
                OrderResult {
                    id: log_id,
                    account_id: account.id.clone(),
                    account_title: account.title.clone(),
                    panel: account.panel,
                    symbol_isin: order.symbol_isin.clone(),
                    symbol_name: order.symbol_name.clone(),
                    side: order.side,
                    price: order.price,
                    quantity: order.quantity,
                    success: false,
                    http_status: 0,
                    broker_order_id: None,
                    message: redact_secrets(&format!("خطای اتصال به سرور: {err}")),
                    delta_ms,
                    rtt_ms,
                    queue_rank: None,
                    queue_volume_ahead: None,
                    dry_run: false,
                    dispatched_at,
                    timestamp: Utc::now(),
                    cancelled: false,
                }
            }
        }
    }

    pub async fn cancel_order(
        &self,
        panel: MofidPanel,
        token: Option<&str>,
        broker_order_id: &str,
        dry_run: bool,
    ) -> Result<String, AdapterError> {
        if dry_run || broker_order_id.starts_with("DRY-") {
            tokio::time::sleep(Duration::from_millis(22)).await;
            return Ok(format!("[شبیه‌ساز] سفارش {broker_order_id} لغو شد"));
        }
        let tok = token
            .filter(|t| !t.trim().is_empty())
            .ok_or_else(|| AdapterError::Protocol("توکن اکانت برای لغو سفارش موجود نیست".into()))?;
        let url = panel.cancel_endpoint();
        let client = self.client_for(panel);
        let payload = match panel {
            MofidPanel::EasyTrader => json!({ "orderId": broker_order_id }),
            MofidPanel::MofidOnline | MofidPanel::HamrahPlus => {
                json!({ "orderId": broker_order_id })
            }
        };
        let resp = self
            .apply_panel_headers(client.post(url), panel, tok)
            .json(&payload)
            .timeout(Duration::from_secs(4))
            .send()
            .await
            .map_err(|e| AdapterError::Network(redact_secrets(&e.to_string())))?;
        let status = resp.status().as_u16();
        let body = resp.text().await.unwrap_or_default();
        let parsed = parse_broker_order_response(panel, status, &body);
        if parsed.success {
            Ok(parsed.message)
        } else {
            Err(AdapterError::Protocol(redact_secrets(&parsed.message)))
        }
    }

    /// Queries live queue rank (`نفر چندم`) & volume ahead (`حجم جلوی صف`) from Mofid endpoints.
    pub async fn query_queue_rank(
        &self,
        panel: MofidPanel,
        token: Option<&str>,
        broker_order_id: &str,
        dry_run: bool,
    ) -> Result<(Option<u32>, Option<i64>), AdapterError> {
        if dry_run || broker_order_id.starts_with("DRY-") {
            let mut rng = rand::thread_rng();
            let rank = rng.gen_range(1..=35);
            let vol = (rank as i64 - 1) * rng.gen_range(1_000..=6_000);
            return Ok((Some(rank), Some(vol)));
        }
        let tok = token
            .filter(|t| !t.trim().is_empty())
            .ok_or_else(|| AdapterError::Protocol("توکن اکانت موجود نیست".into()))?;

        match panel {
            MofidPanel::EasyTrader => {
                let url = "https://api-mts.orbis.easytrader.ir/ms/api/MarketSheet/order-place?actionType=get";
                let resp = self
                    .apply_panel_headers(self.orbis_client.get(url), panel, tok)
                    .header("order-id", broker_order_id)
                    .timeout(Duration::from_millis(2600))
                    .send()
                    .await
                    .map_err(|e| AdapterError::Network(redact_secrets(&e.to_string())))?;
                if !resp.status().is_success() {
                    return Ok((None, None));
                }
                let val: Value = resp.json().await.unwrap_or(Value::Null);
                Ok(extract_queue_place(&val, broker_order_id))
            }
            MofidPanel::MofidOnline | MofidPanel::HamrahPlus => {
                let url = "https://mofidonline.com/apigateway/api/v1/Order/OrderPlaceInfo";
                let resp = self
                    .apply_panel_headers(self.gateway_client.post(url), panel, tok)
                    .json(&json!({ "orderIds": [broker_order_id] }))
                    .timeout(Duration::from_millis(2600))
                    .send()
                    .await
                    .map_err(|e| AdapterError::Network(redact_secrets(&e.to_string())))?;
                if resp.status().is_success() {
                    let val: Value = resp.json().await.unwrap_or(Value::Null);
                    let res = extract_queue_place(&val, broker_order_id);
                    if res.0.is_some() || res.1.is_some() {
                        return Ok(res);
                    }
                }
                Ok((None, None))
            }
        }
    }

    /// Parallel non-order HTTP warmup (`HEAD`/`GET`/`OPTIONS`) to pre-establish TLS & Keep-Alive sockets
    /// without ever placing a dummy order (fixes legacy Bug #5).
    pub async fn warmup_panel(
        &self,
        panel: MofidPanel,
        method: WarmupMethod,
        timeout_ms: u64,
    ) -> HostRttStatus {
        let endpoint = panel.warmup_endpoint();
        let client = self.client_for(panel);
        let http_method = match method {
            WarmupMethod::Head => Method::HEAD,
            WarmupMethod::Get => Method::GET,
            WarmupMethod::Options => Method::OPTIONS,
        };
        let req = self
            .apply_panel_headers(client.request(http_method, endpoint), panel, "")
            .timeout(Duration::from_millis(timeout_ms.max(300)));

        let t0 = Instant::now();
        match req.send().await {
            Ok(resp) => {
                let rtt = t0.elapsed().as_millis() as u64;
                let code = resp.status().as_u16();
                HostRttStatus {
                    host_group: panel.host_group().into(),
                    label_fa: match panel.host_group() {
                        "orbis" => "هسته Orbis (ایزی‌تریدر)".into(),
                        _ => "درگاه ApiGateway (مفید آنلاین و همراه پلاس)".into(),
                    },
                    endpoint: endpoint.into(),
                    rtt_ms: Some(rtt),
                    reachable: true,
                    http_status: Some(code),
                    checked_at: Utc::now(),
                    detail: format!("اتصال Keep-Alive آماده ({rtt}ms · HTTP {code})"),
                }
            }
            Err(err) => HostRttStatus {
                host_group: panel.host_group().into(),
                label_fa: match panel.host_group() {
                    "orbis" => "هسته Orbis (ایزی‌تریدر)".into(),
                    _ => "درگاه ApiGateway (مفید آنلاین و همراه پلاس)".into(),
                },
                endpoint: endpoint.into(),
                rtt_ms: None,
                reachable: false,
                http_status: None,
                checked_at: Utc::now(),
                detail: format!("عدم پاسخ سرور: {}", redact_secrets(&err.to_string())),
            },
        }
    }

    pub async fn probe_all_hosts(&self, method: WarmupMethod, timeout_ms: u64) -> Vec<HostRttStatus> {
        let (orbis, gateway) = tokio::join!(
            self.warmup_panel(MofidPanel::EasyTrader, method, timeout_ms),
            self.warmup_panel(MofidPanel::MofidOnline, method, timeout_ms),
        );
        vec![orbis, gateway]
    }

    /// Searches Mofid ApiGateway for Iranian TSE symbols and enriches price limits via `/Rlc/FullInfo/{isin}`.
    /// Falls back cleanly to a curated TSE symbol catalog when offline or in Dry-Run testing.
    pub async fn search_symbols(&self, query: &str, token: Option<&str>) -> Vec<SymbolInfo> {
        let q = query.trim();
        if q.is_empty() {
            return builtin_tse_catalog();
        }

        let live_url = format!(
            "https://mofidonline.com/apigateway/api/v1/Symbols/GetSymbolbySearch?searchTerm={}",
            urlencoding_minimal(q)
        );
        let req = self
            .apply_panel_headers(
                self.gateway_client.get(&live_url),
                MofidPanel::MofidOnline,
                token.unwrap_or(""),
            )
            .timeout(Duration::from_millis(2400));

        if let Ok(resp) = req.send().await {
            if resp.status().is_success() {
                if let Ok(val) = resp.json::<Value>().await {
                    let parsed = parse_mofid_symbol_search(&val);
                    if !parsed.is_empty() {
                        return parsed;
                    }
                }
            }
        }

        let q_norm = normalize_fa(q);
        builtin_tse_catalog()
            .into_iter()
            .filter(|s| {
                normalize_fa(&s.name).contains(&q_norm)
                    || normalize_fa(&s.title).contains(&q_norm)
                    || s.isin.to_ascii_lowercase().contains(&q.to_ascii_lowercase())
            })
            .collect()
    }

    pub async fn fetch_symbol_full_info(
        &self,
        isin: &str,
        token: Option<&str>,
    ) -> Option<SymbolInfo> {
        let url = format!("https://mofidonline.com/apigateway/api/v1/Rlc/FullInfo/{isin}");
        let req = self
            .apply_panel_headers(
                self.gateway_client.get(&url),
                MofidPanel::MofidOnline,
                token.unwrap_or(""),
            )
            .timeout(Duration::from_millis(2400));

        if let Ok(resp) = req.send().await {
            if resp.status().is_success() {
                if let Ok(val) = resp.json::<Value>().await {
                    let d = val.get("data").unwrap_or(&val);
                    let high = d
                        .get("highAllowedPrice")
                        .or_else(|| d.get("maxAllowedPrice"))
                        .and_then(Value::as_i64)
                        .unwrap_or(0);
                    let low = d
                        .get("lowAllowedPrice")
                        .or_else(|| d.get("minAllowedPrice"))
                        .and_then(Value::as_i64)
                        .unwrap_or(0);
                    if high > 0 || low > 0 {
                        return Some(SymbolInfo {
                            isin: isin.to_string(),
                            name: d
                                .get("symbol")
                                .or_else(|| d.get("lVal18AFC"))
                                .and_then(Value::as_str)
                                .unwrap_or(isin)
                                .to_string(),
                            title: d
                                .get("title")
                                .or_else(|| d.get("lVal30"))
                                .and_then(Value::as_str)
                                .unwrap_or("")
                                .to_string(),
                            low_allowed_price: low,
                            high_allowed_price: high,
                            last_price: d
                                .get("lastPrice")
                                .or_else(|| d.get("closingPrice"))
                                .and_then(Value::as_i64)
                                .unwrap_or(high),
                            min_buy_volume: d
                                .get("minBuyVolume")
                                .and_then(Value::as_i64)
                                .unwrap_or(1),
                            max_buy_volume: d
                                .get("maxBuyVolume")
                                .and_then(Value::as_i64)
                                .unwrap_or(100_000),
                            state_code: d
                                .get("stateCode")
                                .or_else(|| d.get("symbolState"))
                                .and_then(Value::as_str)
                                .unwrap_or("مجاز")
                                .to_string(),
                            source: "live_mofid".into(),
                        });
                    }
                }
            }
        }

        builtin_tse_catalog().into_iter().find(|s| s.isin == isin)
    }
}

fn extract_queue_place(val: &Value, target_id: &str) -> (Option<u32>, Option<i64>) {
    let arr = val
        .get("data")
        .and_then(|d| d.get("orderPlaces"))
        .and_then(Value::as_array)
        .or_else(|| val.get("orderPlaces").and_then(Value::as_array))
        .or_else(|| val.get("data").and_then(Value::as_array))
        .or_else(|| val.as_array());
    let Some(items) = arr else {
        return (None, None);
    };
    for item in items {
        let oid = item
            .get("orderId")
            .or_else(|| item.get("id"))
            .and_then(|v| v.as_str().map(str::to_string).or_else(|| v.as_i64().map(|n| n.to_string())));
        if oid.as_deref() == Some(target_id) || items.len() == 1 {
            let rank = item
                .get("orderPlace")
                .or_else(|| item.get("queuePosition"))
                .or_else(|| item.get("place"))
                .and_then(Value::as_u64)
                .map(|v| v as u32);
            let vol = item
                .get("volumeAhead")
                .or_else(|| item.get("aheadVolume"))
                .and_then(Value::as_i64);
            return (rank, vol);
        }
    }
    (None, None)
}

fn parse_mofid_symbol_search(val: &Value) -> Vec<SymbolInfo> {
    let arr = val
        .get("data")
        .and_then(Value::as_array)
        .or_else(|| val.as_array());
    let Some(items) = arr else {
        return Vec::new();
    };
    items
        .iter()
        .take(12)
        .filter_map(|it| {
            let isin = it
                .get("symbolIsin")
                .or_else(|| it.get("isin"))
                .and_then(Value::as_str)?
                .to_string();
            let name = it
                .get("symbol")
                .or_else(|| it.get("name"))
                .and_then(Value::as_str)
                .unwrap_or(&isin)
                .to_string();
            let title = it
                .get("title")
                .or_else(|| it.get("companyName"))
                .and_then(Value::as_str)
                .unwrap_or("")
                .to_string();
            Some(SymbolInfo {
                isin,
                name,
                title,
                low_allowed_price: it.get("lowAllowedPrice").and_then(Value::as_i64).unwrap_or(0),
                high_allowed_price: it.get("highAllowedPrice").and_then(Value::as_i64).unwrap_or(0),
                last_price: it.get("lastPrice").and_then(Value::as_i64).unwrap_or(0),
                min_buy_volume: it.get("minBuyVolume").and_then(Value::as_i64).unwrap_or(1),
                max_buy_volume: it.get("maxBuyVolume").and_then(Value::as_i64).unwrap_or(100_000),
                state_code: it
                    .get("stateCode")
                    .and_then(Value::as_str)
                    .unwrap_or("مجاز")
                    .to_string(),
                source: "live_mofid".into(),
            })
        })
        .collect()
}

fn normalize_fa(s: &str) -> String {
    s.replace('ي', "ی").replace('ك', "ک").trim().to_lowercase()
}

fn urlencoding_minimal(input: &str) -> String {
    let mut out = String::new();
    for b in input.as_bytes() {
        match *b {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'~' => {
                out.push(*b as char)
            }
            _ => out.push_str(&format!("%{:02X}", b)),
        }
    }
    out
}

fn builtin_tse_catalog() -> Vec<SymbolInfo> {
    vec![
        SymbolInfo {
            isin: "IRO1FOLD0001".into(),
            name: "فولاد".into(),
            title: "فولاد مبارکه اصفهان".into(),
            low_allowed_price: 4_820,
            high_allowed_price: 5_120,
            last_price: 4_970,
            min_buy_volume: 1,
            max_buy_volume: 200_000,
            state_code: "مجاز".into(),
            source: "catalog".into(),
        },
        SymbolInfo {
            isin: "IRO1MSMI0001".into(),
            name: "فملی".into(),
            title: "ملی صنایع مس ایران".into(),
            low_allowed_price: 7_450,
            high_allowed_price: 7_910,
            last_price: 7_680,
            min_buy_volume: 1,
            max_buy_volume: 150_000,
            state_code: "مجاز".into(),
            source: "catalog".into(),
        },
        SymbolInfo {
            isin: "IRO1IKCO0001".into(),
            name: "خودرو".into(),
            title: "ایران خودرو".into(),
            low_allowed_price: 2_610,
            high_allowed_price: 2_770,
            last_price: 2_690,
            min_buy_volume: 1,
            max_buy_volume: 250_000,
            state_code: "مجاز".into(),
            source: "catalog".into(),
        },
        SymbolInfo {
            isin: "IRO1SIPA0001".into(),
            name: "خساپا".into(),
            title: "سایپا".into(),
            low_allowed_price: 2_380,
            high_allowed_price: 2_520,
            last_price: 2_450,
            min_buy_volume: 1,
            max_buy_volume: 250_000,
            state_code: "مجاز".into(),
            source: "catalog".into(),
        },
        SymbolInfo {
            isin: "IRO1BMLT0001".into(),
            name: "وبملت".into(),
            title: "بانک ملت".into(),
            low_allowed_price: 3_950,
            high_allowed_price: 4_190,
            last_price: 4_070,
            min_buy_volume: 1,
            max_buy_volume: 200_000,
            state_code: "مجاز".into(),
            source: "catalog".into(),
        },
        SymbolInfo {
            isin: "IRO1PNES0001".into(),
            name: "شپنا".into(),
            title: "پالایش نفت اصفهان".into(),
            low_allowed_price: 6_180,
            high_allowed_price: 6_560,
            last_price: 6_370,
            min_buy_volume: 1,
            max_buy_volume: 150_000,
            state_code: "مجاز".into(),
            source: "catalog".into(),
        },
        SymbolInfo {
            isin: "IRO1PBAZ0001".into(),
            name: "شبندر".into(),
            title: "پالایش نفت بندرعباس".into(),
            low_allowed_price: 8_820,
            high_allowed_price: 9_360,
            last_price: 9_090,
            min_buy_volume: 1,
            max_buy_volume: 100_000,
            state_code: "مجاز".into(),
            source: "catalog".into(),
        },
        SymbolInfo {
            isin: "IRO1TAMN0001".into(),
            name: "شستا".into(),
            title: "سرمایه‌گذاری تامین اجتماعی".into(),
            low_allowed_price: 1_510,
            high_allowed_price: 1_600,
            last_price: 1_555,
            min_buy_volume: 1,
            max_buy_volume: 300_000,
            state_code: "مجاز".into(),
            source: "catalog".into(),
        },
        SymbolInfo {
            isin: "IRO1GOLG0001".into(),
            name: "کگل".into(),
            title: "معدنی و صنعتی گل‌گهر".into(),
            low_allowed_price: 5_340,
            high_allowed_price: 5_660,
            last_price: 5_500,
            min_buy_volume: 1,
            max_buy_volume: 150_000,
            state_code: "مجاز".into(),
            source: "catalog".into(),
        },
        SymbolInfo {
            isin: "IRO1CHML0001".into(),
            name: "کچاد".into(),
            title: "معدنی و صنعتی چادرملو".into(),
            low_allowed_price: 4_120,
            high_allowed_price: 4_380,
            last_price: 4_250,
            min_buy_volume: 1,
            max_buy_volume: 150_000,
            state_code: "مجاز".into(),
            source: "catalog".into(),
        },
    ]
}
