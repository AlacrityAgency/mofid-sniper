use crate::oidc::MofidOidcClient;
use async_trait::async_trait;
use chrono::Utc;
use mofid_core::{
    parse_broker_order_response, redact_secrets, Account, BrokerProvider, LoginOutcome, MofidPanel,
    OrderRequest, OrderResult, OrderSide, OrderValidity, PanelWarmupConfig, ProviderError,
    SymbolInfo, WarmupMethod, WarmupStats,
};
use rand::Rng;
use reqwest::{header, Client, Method};
use serde_json::{json, Value};
use std::collections::HashMap;
use std::sync::{Arc, RwLock};
use std::time::{Duration, Instant};
use tokio::task::JoinSet;
use uuid::Uuid;

const BROWSER_UA: &str =
    "Mozilla/5.0 (Windows NT 10.0; Win64; x64) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/131.0.0.0 Safari/537.36";

fn build_keepalive_pool() -> Client {
    Client::builder()
        .user_agent(BROWSER_UA)
        .pool_idle_timeout(Duration::from_secs(90))
        .pool_max_idle_per_host(40)
        .tcp_nodelay(true)
        .tcp_keepalive(Duration::from_secs(30))
        .connect_timeout(Duration::from_secs(4))
        .timeout(Duration::from_secs(6))
        .build()
        .expect("failed to build keep-alive HTTP pool")
}

/// Registry holding decoupled `dyn BrokerProvider` instances (Interface / Provider Design Pattern).
pub struct ProviderRegistry {
    providers: HashMap<MofidPanel, Arc<dyn BrokerProvider>>,
    hamrah_order_from: Arc<RwLock<String>>,
}

impl ProviderRegistry {
    pub fn new(hamrah_order_from: String) -> Self {
        let oidc = Arc::new(MofidOidcClient::new());
        let hamrah_flag = Arc::new(RwLock::new(hamrah_order_from));
        let mut providers: HashMap<MofidPanel, Arc<dyn BrokerProvider>> = HashMap::new();
        providers.insert(
            MofidPanel::EasyTrader,
            Arc::new(EasyTraderProvider::new(Arc::clone(&oidc))),
        );
        providers.insert(
            MofidPanel::MofidOnline,
            Arc::new(MofidOnlineProvider::new(Arc::clone(&oidc))),
        );
        providers.insert(
            MofidPanel::HamrahPlus,
            Arc::new(HamrahPlusProvider::new(
                Arc::clone(&oidc),
                Arc::clone(&hamrah_flag),
            )),
        );
        Self {
            providers,
            hamrah_order_from: hamrah_flag,
        }
    }

    pub fn get(&self, panel: MofidPanel) -> Arc<dyn BrokerProvider> {
        Arc::clone(
            self.providers
                .get(&panel)
                .expect("all Mofid panels registered"),
        )
    }

    pub fn set_hamrah_order_from(&self, val: String) {
        if let Ok(mut g) = self.hamrah_order_from.write() {
            *g = if val.trim().is_empty() {
                "Atlas".into()
            } else {
                val.trim().to_string()
            };
        }
    }
}

struct MofidPanelCore {
    panel: MofidPanel,
    client: Client,
    oidc: Arc<MofidOidcClient>,
    hamrah_order_from: Option<Arc<RwLock<String>>>,
}

impl MofidPanelCore {
    fn apply_headers(
        &self,
        req: reqwest::RequestBuilder,
        token: Option<&str>,
    ) -> reqwest::RequestBuilder {
        let origin = self.panel.origin_url();
        let mut r = req
            .header(header::ACCEPT, "application/json, text/plain, */*")
            .header(header::ORIGIN, origin)
            .header(header::REFERER, format!("{origin}/"));
        if let Some(app_name) = self.panel.app_name_header() {
            r = r.header("x-appname", app_name);
        }
        if let Some(tok) = token {
            let clean = tok.trim().strip_prefix("Bearer ").unwrap_or(tok.trim());
            if !clean.is_empty() {
                r = r.bearer_auth(clean);
            }
        }
        r
    }

    fn build_order_payload(&self, order: &OrderRequest) -> Value {
        let validity_code = match order.validity {
            OrderValidity::Day => 0,
            OrderValidity::GoodTillCancel => 2,
            OrderValidity::FillAndKill => 3,
        };
        match self.panel {
            MofidPanel::EasyTrader => json!({
                "order": {
                    "symbolIsin": order.symbol_isin,
                    "symbolName": if order.symbol_name.trim().is_empty() { order.symbol_isin.as_str() } else { order.symbol_name.as_str() },
                    "price": order.price,
                    "quantity": order.quantity,
                    "side": match order.side { OrderSide::Buy => 0, OrderSide::Sell => 1 },
                    "validityType": validity_code,
                    "orderFrom": 34
                }
            }),
            MofidPanel::MofidOnline => json!({
                "orderSide": match order.side { OrderSide::Buy => "Buy", OrderSide::Sell => "Sell" },
                "price": order.price,
                "quantity": order.quantity,
                "symbolIsin": order.symbol_isin,
                "validityType": validity_code,
                "orderFrom": "Titan"
            }),
            MofidPanel::HamrahPlus => {
                let order_from = self
                    .hamrah_order_from
                    .as_ref()
                    .and_then(|l| l.read().ok().map(|g| g.clone()))
                    .unwrap_or_else(|| "Atlas".into());
                json!({
                    "orderSide": match order.side { OrderSide::Buy => "Buy", OrderSide::Sell => "Sell" },
                    "price": order.price,
                    "quantity": order.quantity,
                    "symbolIsin": order.symbol_isin,
                    "validityType": validity_code,
                    "orderFrom": order_from
                })
            }
        }
    }

    async fn login_impl(
        &self,
        account: &Account,
        username: &str,
        password: &str,
        captcha_code: Option<&str>,
        dry_run: bool,
    ) -> Result<LoginOutcome, ProviderError> {
        if dry_run {
            tokio::time::sleep(Duration::from_millis(85)).await;
            return Ok(LoginOutcome::Authenticated {
                token: format!("dry-jwt-{}-{}", self.panel.id(), Uuid::new_v4()),
                cookie_header: None,
                message: format!("[شبیه‌ساز] ورود موفق به {} با نام کاربری {}", self.panel.label_fa(), username),
            });
        }
        self.oidc
            .login(&account.id, self.panel, username, password, captcha_code)
            .await
    }

    async fn place_order_impl(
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
                match self.panel {
                    MofidPanel::EasyTrader => rng.gen_range(16..=42),
                    MofidPanel::MofidOnline => rng.gen_range(22..=54),
                    MofidPanel::HamrahPlus => rng.gen_range(24..=58),
                }
            };
            tokio::time::sleep(Duration::from_millis(sim_rtt)).await;
            let sim_rank = rand::thread_rng().gen_range(1..=45);
            let sim_vol = (sim_rank as i64 - 1) * rand::thread_rng().gen_range(1_200..=7_500);
            let sim_oid = format!(
                "DRY-{}-{}",
                match self.panel {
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
                panel: self.panel,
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
                panel: self.panel,
                symbol_isin: order.symbol_isin.clone(),
                symbol_name: order.symbol_name.clone(),
                side: order.side,
                price: order.price,
                quantity: order.quantity,
                success: false,
                http_status: 401,
                broker_order_id: None,
                message: "اکانت وارد نشده یا توکن آن منقضی شده است؛ ابتدا دکمه ورود را بزنید".into(),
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

        let url = self.panel.order_endpoint();
        let payload = self.build_order_payload(order);
        let req = self
            .apply_headers(self.client.post(url), Some(tok))
            .json(&payload);

        let t0 = Instant::now();
        match req.send().await {
            Ok(resp) => {
                let rtt_ms = t0.elapsed().as_millis() as u64;
                let status = resp.status().as_u16();
                let body = resp.text().await.unwrap_or_default();
                let parsed = parse_broker_order_response(self.panel, status, &body);
                OrderResult {
                    id: log_id,
                    account_id: account.id.clone(),
                    account_title: account.title.clone(),
                    panel: self.panel,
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
            Err(err) => OrderResult {
                id: log_id,
                account_id: account.id.clone(),
                account_title: account.title.clone(),
                panel: self.panel,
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
                rtt_ms: t0.elapsed().as_millis() as u64,
                queue_rank: None,
                queue_volume_ahead: None,
                dry_run: false,
                dispatched_at,
                timestamp: Utc::now(),
                cancelled: false,
            },
        }
    }

    async fn cancel_order_impl(
        &self,
        token: Option<&str>,
        broker_order_id: &str,
        dry_run: bool,
    ) -> Result<String, ProviderError> {
        if dry_run || broker_order_id.starts_with("DRY-") {
            tokio::time::sleep(Duration::from_millis(18)).await;
            return Ok(format!("[شبیه‌ساز] سفارش {broker_order_id} لغو شد"));
        }
        let tok = token
            .filter(|t| !t.trim().is_empty())
            .ok_or_else(|| ProviderError::Auth("توکن اکانت برای لغو سفارش موجود نیست".into()))?;
        let resp = self
            .apply_headers(self.client.post(self.panel.cancel_endpoint()), Some(tok))
            .json(&json!({ "orderId": broker_order_id }))
            .timeout(Duration::from_secs(4))
            .send()
            .await
            .map_err(|e| ProviderError::Network(redact_secrets(&e.to_string())))?;
        let status = resp.status().as_u16();
        let body = resp.text().await.unwrap_or_default();
        let parsed = parse_broker_order_response(self.panel, status, &body);
        if parsed.success {
            Ok(parsed.message)
        } else {
            Err(ProviderError::Protocol(redact_secrets(&parsed.message)))
        }
    }

    async fn query_queue_rank_impl(
        &self,
        token: Option<&str>,
        broker_order_id: &str,
        dry_run: bool,
    ) -> Result<(Option<u32>, Option<i64>), ProviderError> {
        if dry_run || broker_order_id.starts_with("DRY-") {
            let mut rng = rand::thread_rng();
            let rank = rng.gen_range(1..=35);
            let vol = (rank as i64 - 1) * rng.gen_range(1_000..=6_000);
            return Ok((Some(rank), Some(vol)));
        }
        let tok = token
            .filter(|t| !t.trim().is_empty())
            .ok_or_else(|| ProviderError::Auth("توکن اکانت موجود نیست".into()))?;
        match self.panel {
            MofidPanel::EasyTrader => {
                let url = "https://api-mts.orbis.easytrader.ir/ms/api/MarketSheet/order-place?actionType=get";
                let resp = self
                    .apply_headers(self.client.get(url), Some(tok))
                    .header("order-id", broker_order_id)
                    .timeout(Duration::from_millis(2500))
                    .send()
                    .await
                    .map_err(|e| ProviderError::Network(redact_secrets(&e.to_string())))?;
                if !resp.status().is_success() {
                    return Ok((None, None));
                }
                let val: Value = resp.json().await.unwrap_or(Value::Null);
                Ok(extract_queue_place(&val, broker_order_id))
            }
            MofidPanel::MofidOnline | MofidPanel::HamrahPlus => {
                let url = "https://mofidonline.com/apigateway/api/v1/Order/OrderPlaceInfo";
                let resp = self
                    .apply_headers(self.client.post(url), Some(tok))
                    .json(&json!({ "orderIds": [broker_order_id] }))
                    .timeout(Duration::from_millis(2500))
                    .send()
                    .await
                    .map_err(|e| ProviderError::Network(redact_secrets(&e.to_string())))?;
                if resp.status().is_success() {
                    let val: Value = resp.json().await.unwrap_or(Value::Null);
                    return Ok(extract_queue_place(&val, broker_order_id));
                }
                Ok((None, None))
            }
        }
    }

    /// Dedicated per-panel concurrent non-order warmup with Network Response Rate (%) and RTT metrics.
    async fn warmup_impl(
        &self,
        config: &PanelWarmupConfig,
        tokens: &[String],
        dry_run: bool,
    ) -> WarmupStats {
        let base = self.panel.base_api_url().trim_end_matches('/');
        let path = if config.endpoint_path.trim().is_empty() {
            self.panel.default_warmup_path().to_string()
        } else if config.endpoint_path.starts_with("http") {
            config.endpoint_path.clone()
        } else if config.endpoint_path.starts_with('/') {
            config.endpoint_path.clone()
        } else {
            format!("/{}", config.endpoint_path)
        };
        let endpoint = if path.starts_with("http") {
            path
        } else {
            format!("{base}{path}")
        };

        let probes = config.concurrent_probes.clamp(1, 20);
        if dry_run {
            let mut rtts = Vec::with_capacity(probes as usize);
            for _ in 0..probes {
                let r: u64 = rand::thread_rng().gen_range(14..=38);
                rtts.push(r);
            }
            tokio::time::sleep(Duration::from_millis(28)).await;
            let avg = rtts.iter().sum::<u64>() / rtts.len() as u64;
            let min = *rtts.iter().min().unwrap_or(&avg);
            let last = *rtts.last().unwrap_or(&avg);
            return WarmupStats {
                panel: self.panel,
                label_fa: format!("{} ({})", self.panel.label_fa(), self.panel.host_group()),
                endpoint,
                method: config.method,
                total_requests: probes,
                succeeded: probes,
                response_rate_pct: 100.0,
                last_rtt_ms: Some(last),
                avg_rtt_ms: Some(avg),
                min_rtt_ms: Some(min),
                last_http_status: Some(204),
                reachable: true,
                checked_at: Utc::now(),
                detail: format!("[شبیه‌ساز] {probes}/{probes} سوکت گرم شد (نرخ پاسخ ۱۰۰٪ · میانگین {avg}ms)"),
            };
        }

        let http_method = match config.method {
            WarmupMethod::Options => Method::OPTIONS,
            WarmupMethod::Head => Method::HEAD,
            WarmupMethod::Get => Method::GET,
        };
        let timeout = Duration::from_millis(config.timeout_ms.max(300));
        let mut set = JoinSet::new();

        for i in 0..probes {
            let client = self.client.clone();
            let ep = endpoint.clone();
            let origin = self.panel.origin_url();
            let app_name = self.panel.app_name_header();
            let method = http_method.clone();
            let tok_opt = if config.use_auth_token && !tokens.is_empty() {
                Some(tokens[(i as usize) % tokens.len()].clone())
            } else {
                None
            };

            set.spawn(async move {
                let mut req = client
                    .request(method.clone(), &ep)
                    .header(header::ACCEPT, "application/json, text/plain, */*")
                    .header(header::ORIGIN, origin)
                    .header(header::REFERER, format!("{origin}/"))
                    .timeout(timeout);
                if method == Method::OPTIONS {
                    req = req
                        .header("Access-Control-Request-Method", "POST")
                        .header("Access-Control-Request-Headers", "authorization,content-type");
                }
                if let Some(an) = app_name {
                    req = req.header("x-appname", an);
                }
                if let Some(t) = tok_opt {
                    req = req.bearer_auth(t.trim());
                }
                let t0 = Instant::now();
                match req.send().await {
                    Ok(resp) => Ok((t0.elapsed().as_millis() as u64, resp.status().as_u16())),
                    Err(e) => Err(redact_secrets(&e.to_string())),
                }
            });
        }

        let mut ok_count = 0u32;
        let mut rtts = Vec::new();
        let mut last_status = None;
        let mut last_err = None;

        while let Some(res) = set.join_next().await {
            if let Ok(inner) = res {
                match inner {
                    Ok((rtt, code)) => {
                        // Any real HTTP response (200/204/401/403/405) proves TCP+TLS+HTTP/2 socket is warm.
                        // Count 2xx/3xx/401/403 as healthy warm responses; 5xx/network errors as failed.
                        last_status = Some(code);
                        if code < 500 {
                            ok_count += 1;
                            rtts.push(rtt);
                        }
                    }
                    Err(e) => last_err = Some(e),
                }
            }
        }

        let rate = if probes > 0 {
            ((ok_count as f64 / probes as f64) * 1000.0).round() / 10.0
        } else {
            0.0
        };
        let avg = (!rtts.is_empty()).then(|| rtts.iter().sum::<u64>() / rtts.len() as u64);
        let min = rtts.iter().min().copied();
        let last = rtts.last().copied();
        let reachable = ok_count > 0;
        let detail = if reachable {
            format!(
                "{ok_count}/{probes} پاسخ موفق (نرخ پاسخ {rate:.1}% · میانگین {}ms · HTTP {})",
                avg.unwrap_or(0),
                last_status.unwrap_or(0)
            )
        } else {
            format!(
                "خطای گرم‌کن: {}",
                last_err.unwrap_or_else(|| "سرور پاسخ نداد".into())
            )
        };

        WarmupStats {
            panel: self.panel,
            label_fa: format!("{} ({})", self.panel.label_fa(), self.panel.host_group()),
            endpoint,
            method: config.method,
            total_requests: probes,
            succeeded: ok_count,
            response_rate_pct: rate,
            last_rtt_ms: last,
            avg_rtt_ms: avg,
            min_rtt_ms: min,
            last_http_status: last_status,
            reachable,
            checked_at: Utc::now(),
            detail,
        }
    }

    async fn search_symbols_impl(&self, query: &str, token: Option<&str>) -> Vec<SymbolInfo> {
        let q = query.trim();
        if q.is_empty() {
            return builtin_tse_catalog();
        }
        let url = format!(
            "https://mofidonline.com/apigateway/api/v1/Symbols/GetSymbolbySearch?searchTerm={}",
            urlencoding_minimal(q)
        );
        let req = self
            .apply_headers(self.client.get(&url), token)
            .header("x-appname", "titan")
            .timeout(Duration::from_millis(2200));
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

    async fn fetch_symbol_full_info_impl(
        &self,
        isin: &str,
        token: Option<&str>,
    ) -> Option<SymbolInfo> {
        let url = format!("https://mofidonline.com/apigateway/api/v1/Rlc/FullInfo/{isin}");
        let req = self
            .apply_headers(self.client.get(&url), token)
            .header("x-appname", "titan")
            .timeout(Duration::from_millis(2200));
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
                            ins_code: None,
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

macro_rules! impl_provider {
    ($name:ident) => {
        #[async_trait]
        impl BrokerProvider for $name {
            fn panel(&self) -> MofidPanel {
                self.core.panel
            }

            async fn login(
                &self,
                account: &Account,
                username: &str,
                password: &str,
                captcha_code: Option<&str>,
                dry_run: bool,
            ) -> Result<LoginOutcome, ProviderError> {
                self.core
                    .login_impl(account, username, password, captcha_code, dry_run)
                    .await
            }

            async fn place_order(
                &self,
                account: &Account,
                token: Option<&str>,
                order: &OrderRequest,
                dry_run: bool,
                delta_ms: i64,
                dispatched_at: String,
            ) -> OrderResult {
                self.core
                    .place_order_impl(account, token, order, dry_run, delta_ms, dispatched_at)
                    .await
            }

            async fn cancel_order(
                &self,
                token: Option<&str>,
                broker_order_id: &str,
                dry_run: bool,
            ) -> Result<String, ProviderError> {
                self.core
                    .cancel_order_impl(token, broker_order_id, dry_run)
                    .await
            }

            async fn query_queue_rank(
                &self,
                token: Option<&str>,
                broker_order_id: &str,
                dry_run: bool,
            ) -> Result<(Option<u32>, Option<i64>), ProviderError> {
                self.core
                    .query_queue_rank_impl(token, broker_order_id, dry_run)
                    .await
            }

            async fn warmup_panel(
                &self,
                config: &PanelWarmupConfig,
                tokens: &[String],
                dry_run: bool,
            ) -> WarmupStats {
                self.core.warmup_impl(config, tokens, dry_run).await
            }

            async fn search_symbols(&self, query: &str, token: Option<&str>) -> Vec<SymbolInfo> {
                self.core.search_symbols_impl(query, token).await
            }

            async fn fetch_symbol_full_info(
                &self,
                isin: &str,
                token: Option<&str>,
            ) -> Option<SymbolInfo> {
                self.core.fetch_symbol_full_info_impl(isin, token).await
            }
        }
    };
}

pub struct EasyTraderProvider {
    core: MofidPanelCore,
}

impl EasyTraderProvider {
    pub fn new(oidc: Arc<MofidOidcClient>) -> Self {
        Self {
            core: MofidPanelCore {
                panel: MofidPanel::EasyTrader,
                client: build_keepalive_pool(),
                oidc,
                hamrah_order_from: None,
            },
        }
    }
}
impl_provider!(EasyTraderProvider);

pub struct MofidOnlineProvider {
    core: MofidPanelCore,
}

impl MofidOnlineProvider {
    pub fn new(oidc: Arc<MofidOidcClient>) -> Self {
        Self {
            core: MofidPanelCore {
                panel: MofidPanel::MofidOnline,
                client: build_keepalive_pool(),
                oidc,
                hamrah_order_from: None,
            },
        }
    }
}
impl_provider!(MofidOnlineProvider);

pub struct HamrahPlusProvider {
    core: MofidPanelCore,
}

impl HamrahPlusProvider {
    pub fn new(oidc: Arc<MofidOidcClient>, hamrah_order_from: Arc<RwLock<String>>) -> Self {
        Self {
            core: MofidPanelCore {
                panel: MofidPanel::HamrahPlus,
                client: build_keepalive_pool(),
                oidc,
                hamrah_order_from: Some(hamrah_order_from),
            },
        }
    }
}
impl_provider!(HamrahPlusProvider);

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
        let oid = item.get("orderId").or_else(|| item.get("id")).and_then(|v| {
            v.as_str()
                .map(str::to_string)
                .or_else(|| v.as_i64().map(|n| n.to_string()))
        });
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
                ins_code: None,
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
            ins_code: Some("46348559193224090".into()),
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
            ins_code: Some("35425587644337450".into()),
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
            ins_code: Some("65883838195688438".into()),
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
            ins_code: Some("44891482026867833".into()),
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
            ins_code: Some("778253364357513".into()),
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
            ins_code: Some("7745894403636165".into()),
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
            ins_code: Some("53449700212786324".into()),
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
            ins_code: Some("2400322364771558".into()),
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
    ]
}
