use axum::{
    extract::{Path, Query, State},
    http::{header, StatusCode, Uri},
    response::{
        sse::{Event, KeepAlive, Sse},
        IntoResponse, Response,
    },
    routing::{delete, get, post},
    Json, Router,
};
use mofid_adapters::{ProviderRegistry, TsetmcClient};
use mofid_core::{
    Account, AccountOrderOverride, AppSettings, DispatchOrder, LoginOutcome, MofidPanel,
    NtpSyncResult, OrderRequest, OrderResult, PanelWarmupConfig, ScheduleConfig, SymbolInfo,
    WarmupStats,
};
use mofid_scheduler::{NtpClient, ScheduleEvent, SniperScheduler};
use mofid_storage::VaultDb;
use rust_embed::RustEmbed;
use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::convert::Infallible;
use std::net::SocketAddr;
use std::path::PathBuf;
use std::sync::{Arc, Mutex, RwLock};
use tokio::net::TcpListener;
use tokio::sync::{broadcast, mpsc, watch};
use tokio_stream::{wrappers::BroadcastStream, StreamExt};

#[derive(RustEmbed)]
#[folder = "../../apps/mofid-desktop/dist"]
struct UiAssets;

#[derive(Clone)]
struct AppState {
    db: VaultDb,
    registry: Arc<ProviderRegistry>,
    tsetmc: Arc<TsetmcClient>,
    scheduler: SniperScheduler,
    ntp_status: Arc<RwLock<Option<NtpSyncResult>>>,
    warmup_stats: Arc<RwLock<Vec<WarmupStats>>>,
    cancel_tx: Arc<Mutex<Option<watch::Sender<bool>>>>,
    armed: Arc<RwLock<bool>>,
    unlocked: Arc<RwLock<bool>>,
    events_tx: broadcast::Sender<String>,
}

#[derive(Serialize)]
struct BootstrapState {
    locked: bool,
    has_password: bool,
    armed: bool,
    accounts: Vec<Account>,
    settings: AppSettings,
    ntp_status: Option<NtpSyncResult>,
    warmup_stats: Vec<WarmupStats>,
    logs: Vec<OrderResult>,
}

#[derive(Deserialize)]
struct SaveAccountPayload {
    id: Option<String>,
    title: String,
    owner_group: String,
    panel: MofidPanel,
    #[serde(default)]
    username: String,
    raw_password: Option<String>,
    #[serde(default = "default_priority")]
    priority: i32,
    active_today: bool,
    active_tomorrow: bool,
    buying_power: i64,
    raw_token: Option<String>,
    order_override: Option<AccountOrderOverride>,
}

fn default_priority() -> i32 {
    10
}

#[derive(Deserialize)]
struct UpdateTokenPayload {
    raw_token: String,
}

#[derive(Deserialize)]
struct LoginAccountPayload {
    captcha_code: Option<String>,
    dry_run: bool,
}

#[derive(Deserialize)]
struct LoginAllPayload {
    dry_run: bool,
}

#[derive(Deserialize)]
struct DailyQueuePayload {
    active_today: bool,
    active_tomorrow: bool,
}

#[derive(Deserialize)]
struct OverridePayload {
    order_override: Option<AccountOrderOverride>,
}

#[derive(Deserialize)]
struct UnlockPayload {
    password: String,
}

#[derive(Deserialize)]
struct SetPasswordPayload {
    new_password: String,
    enable_lock: bool,
}

#[derive(Deserialize)]
struct NtpPayload {
    server: Option<String>,
}

#[derive(Deserialize)]
struct WarmupRunPayload {
    panel: Option<MofidPanel>,
    config: Option<PanelWarmupConfig>,
    dry_run: bool,
}

#[derive(Deserialize)]
struct FireNowPayload {
    order: OrderRequest,
    dry_run: bool,
    #[serde(default)]
    dispatch_order: DispatchOrder,
    stagger_ms: u64,
}

#[derive(Deserialize)]
struct StartSchedulePayload {
    order: OrderRequest,
    config: ScheduleConfig,
}

#[derive(Deserialize)]
struct SearchQuery {
    q: Option<String>,
}

#[derive(Serialize)]
struct ApiErr {
    error: String,
}

fn err_resp(msg: impl ToString) -> (StatusCode, Json<ApiErr>) {
    (
        StatusCode::BAD_REQUEST,
        Json(ApiErr {
            error: msg.to_string(),
        }),
    )
}

fn vault_db_path() -> PathBuf {
    std::env::current_exe()
        .ok()
        .and_then(|p| p.parent().map(|d| d.join("mofid-sniper-vault.db")))
        .unwrap_or_else(|| PathBuf::from("mofid-sniper-vault.db"))
}

fn machine_vault_seed() -> String {
    let user = std::env::var("USERNAME")
        .or_else(|_| std::env::var("USER"))
        .unwrap_or_else(|_| "mofid-local".into());
    let host = std::env::var("COMPUTERNAME")
        .or_else(|_| std::env::var("HOSTNAME"))
        .unwrap_or_else(|_| "vps".into());
    format!("mofid-sniper-v2::{host}::{user}")
}

fn emit_event(state: &AppState, kind: &str, payload: &impl Serialize) {
    if let Ok(json) = serde_json::to_string(&serde_json::json!({
        "event": kind,
        "data": payload
    })) {
        let _ = state.events_tx.send(json);
    }
}

async fn api_bootstrap(State(state): State<AppState>) -> Result<Json<BootstrapState>, (StatusCode, Json<ApiErr>)> {
    let settings = state.db.get_settings().map_err(err_resp)?;
    let has_password = state.db.has_password().map_err(err_resp)?;
    let unlocked = *state.unlocked.read().unwrap();
    let locked = settings.lock_enabled && has_password && !unlocked;

    let accounts = if locked {
        Vec::new()
    } else {
        state.db.list_accounts().map_err(err_resp)?
    };
    let logs = if locked {
        Vec::new()
    } else {
        state.db.list_order_logs(250).map_err(err_resp)?
    };

    Ok(Json(BootstrapState {
        locked,
        has_password,
        armed: *state.armed.read().unwrap(),
        accounts,
        settings,
        ntp_status: state.ntp_status.read().unwrap().clone(),
        warmup_stats: state.warmup_stats.read().unwrap().clone(),
        logs,
    }))
}

async fn api_unlock(
    State(state): State<AppState>,
    Json(body): Json<UnlockPayload>,
) -> Result<Json<bool>, (StatusCode, Json<ApiErr>)> {
    let ok = state.db.check_password(&body.password).map_err(err_resp)?;
    if ok {
        *state.unlocked.write().unwrap() = true;
    }
    Ok(Json(ok))
}

async fn api_lock(State(state): State<AppState>) -> StatusCode {
    *state.unlocked.write().unwrap() = false;
    StatusCode::OK
}

async fn api_set_password(
    State(state): State<AppState>,
    Json(body): Json<SetPasswordPayload>,
) -> Result<StatusCode, (StatusCode, Json<ApiErr>)> {
    if !body.new_password.trim().is_empty() {
        state.db.set_password(&body.new_password).map_err(err_resp)?;
    } else if !body.enable_lock {
        state.db.set_password("").map_err(err_resp)?;
    }
    let mut settings = state.db.get_settings().map_err(err_resp)?;
    settings.lock_enabled = body.enable_lock;
    state.db.save_settings(&settings).map_err(err_resp)?;
    *state.unlocked.write().unwrap() = true;
    Ok(StatusCode::OK)
}

async fn api_list_accounts(
    State(state): State<AppState>,
) -> Result<Json<Vec<Account>>, (StatusCode, Json<ApiErr>)> {
    Ok(Json(state.db.list_accounts().map_err(err_resp)?))
}

async fn api_save_account(
    State(state): State<AppState>,
    Json(payload): Json<SaveAccountPayload>,
) -> Result<Json<Vec<Account>>, (StatusCode, Json<ApiErr>)> {
    if payload.title.trim().is_empty() {
        return Err(err_resp("عنوان اکانت نمی‌تواند خالی باشد"));
    }
    let mut acc = Account::new(
        payload.title.trim().to_string(),
        if payload.owner_group.trim().is_empty() {
            "عمومی".into()
        } else {
            payload.owner_group.trim().to_string()
        },
        payload.panel,
    );
    if let Some(existing_id) = payload.id.filter(|s| !s.trim().is_empty()) {
        acc.id = existing_id;
    }
    acc.username = payload.username.trim().to_string();
    acc.priority = payload.priority;
    acc.active_today = payload.active_today;
    acc.active_tomorrow = payload.active_tomorrow;
    acc.buying_power = payload.buying_power.max(0);
    acc.order_override = payload.order_override;

    state
        .db
        .upsert_account(&acc, payload.raw_password.as_deref(), payload.raw_token.as_deref())
        .map_err(err_resp)?;
    Ok(Json(state.db.list_accounts().map_err(err_resp)?))
}

async fn api_update_token(
    State(state): State<AppState>,
    Path(id): Path<String>,
    Json(body): Json<UpdateTokenPayload>,
) -> Result<Json<Vec<Account>>, (StatusCode, Json<ApiErr>)> {
    state
        .db
        .update_account_token(&id, &body.raw_token)
        .map_err(err_resp)?;
    Ok(Json(state.db.list_accounts().map_err(err_resp)?))
}

async fn api_login_account(
    State(state): State<AppState>,
    Path(id): Path<String>,
    Json(body): Json<LoginAccountPayload>,
) -> Result<Json<LoginOutcome>, (StatusCode, Json<ApiErr>)> {
    let accounts = state.db.list_accounts().map_err(err_resp)?;
    let acc = accounts
        .into_iter()
        .find(|a| a.id == id)
        .ok_or_else(|| err_resp("اکانت یافت نشد"))?;
    let (username, password) = state.db.get_decrypted_credentials(&id).map_err(err_resp)?;
    let provider = state.registry.get(acc.panel);
    let outcome = provider
        .login(
            &acc,
            &username,
            &password,
            body.captcha_code.as_deref(),
            body.dry_run,
        )
        .await
        .map_err(err_resp)?;

    if let LoginOutcome::Authenticated { ref token, .. } = outcome {
        state.db.update_account_token(&id, token).map_err(err_resp)?;
    }
    Ok(Json(outcome))
}

async fn api_login_all(
    State(state): State<AppState>,
    Json(body): Json<LoginAllPayload>,
) -> Result<Json<serde_json::Value>, (StatusCode, Json<ApiErr>)> {
    let accounts = state.db.list_accounts().map_err(err_resp)?;
    let mut succeeded = 0usize;
    let mut failed = 0usize;
    let mut captcha_needed = 0usize;

    for acc in accounts.into_iter().filter(|a| a.active_today) {
        let Ok((user, pwd)) = state.db.get_decrypted_credentials(&acc.id) else {
            failed += 1;
            continue;
        };
        if !body.dry_run && (user.trim().is_empty() || pwd.trim().is_empty()) {
            failed += 1;
            continue;
        }
        let prov = state.registry.get(acc.panel);
        match prov.login(&acc, &user, &pwd, None, body.dry_run).await {
            Ok(LoginOutcome::Authenticated { token, .. }) => {
                let _ = state.db.update_account_token(&acc.id, &token);
                succeeded += 1;
            }
            Ok(LoginOutcome::CaptchaRequired { .. }) => {
                captcha_needed += 1;
            }
            _ => failed += 1,
        }
    }
    let fresh = state.db.list_accounts().map_err(err_resp)?;
    Ok(Json(serde_json::json!({
        "succeeded": succeeded,
        "failed": failed,
        "captcha_needed": captcha_needed,
        "accounts": fresh
    })))
}

async fn api_set_daily_queue(
    State(state): State<AppState>,
    Path(id): Path<String>,
    Json(body): Json<DailyQueuePayload>,
) -> Result<Json<Vec<Account>>, (StatusCode, Json<ApiErr>)> {
    state
        .db
        .set_daily_queue(&id, body.active_today, body.active_tomorrow)
        .map_err(err_resp)?;
    Ok(Json(state.db.list_accounts().map_err(err_resp)?))
}

async fn api_set_override(
    State(state): State<AppState>,
    Path(id): Path<String>,
    Json(body): Json<OverridePayload>,
) -> Result<Json<Vec<Account>>, (StatusCode, Json<ApiErr>)> {
    state
        .db
        .update_account_order_override(&id, body.order_override.as_ref())
        .map_err(err_resp)?;
    Ok(Json(state.db.list_accounts().map_err(err_resp)?))
}

async fn api_rollover(
    State(state): State<AppState>,
) -> Result<Json<Vec<Account>>, (StatusCode, Json<ApiErr>)> {
    state.db.rollover_tomorrow_to_today().map_err(err_resp)?;
    Ok(Json(state.db.list_accounts().map_err(err_resp)?))
}

async fn api_delete_account(
    State(state): State<AppState>,
    Path(id): Path<String>,
) -> Result<Json<Vec<Account>>, (StatusCode, Json<ApiErr>)> {
    state.db.delete_account(&id).map_err(err_resp)?;
    Ok(Json(state.db.list_accounts().map_err(err_resp)?))
}

async fn api_seed_demo(
    State(state): State<AppState>,
) -> Result<Json<Vec<Account>>, (StatusCode, Json<ApiErr>)> {
    let panels = [
        MofidPanel::EasyTrader,
        MofidPanel::MofidOnline,
        MofidPanel::HamrahPlus,
    ];
    for i in 1..=20 {
        let panel = panels[(i - 1) % 3];
        let group_idx = ((i - 1) / 3) + 1;
        let mut acc = Account::new(
            format!("اکانت تست {:02} ({})", i, panel.label_fa()),
            format!("سبد {group_idx}"),
            panel,
        );
        acc.username = format!("demo_user_{i:02}");
        acc.priority = i as i32;
        acc.active_today = true;
        acc.active_tomorrow = i % 4 != 0;
        acc.buying_power = 250_000_000;
        let demo_token = format!("demo.jwt.token.account-{i:02}.{}", panel.id());
        state
            .db
            .upsert_account(&acc, Some("DemoPass#1405"), Some(&demo_token))
            .map_err(err_resp)?;
    }
    Ok(Json(state.db.list_accounts().map_err(err_resp)?))
}

async fn api_search_symbols(
    State(state): State<AppState>,
    Query(q): Query<SearchQuery>,
) -> Json<Vec<SymbolInfo>> {
    let query = q.q.unwrap_or_default();
    let trimmed = query.trim();

    // 1. Live TSETMC search (all ~1,000+ Iranian symbols, works 24/7 even without Mofid token)
    let mut live_list = if !trimmed.is_empty() {
        state.tsetmc.search_symbols(trimmed).await
    } else {
        Vec::new()
    };

    // 2. Also query Mofid ApiGateway if we have a logged-in token and TSETMC returned nothing
    if live_list.is_empty() && !trimmed.is_empty() {
        let first_tok = state.db.list_accounts().ok().and_then(|list| {
            list.into_iter()
                .find(|a| a.has_token)
                .and_then(|a| state.db.get_decrypted_token(&a.id).ok().flatten())
        });
        let prov = state.registry.get(MofidPanel::MofidOnline);
        live_list = prov.search_symbols(trimmed, first_tok.as_deref()).await;
    }

    // Persist newly discovered symbols into local SQLite cache
    if !live_list.is_empty() {
        let _ = state.db.upsert_symbols_cache(&live_list);
    }

    // 3. Merge with local SQLite cache (instant offline resilience)
    let cached = state.db.search_symbols_cache(trimmed, 40).unwrap_or_default();
    let mut merged: Vec<SymbolInfo> = Vec::new();
    for item in live_list.into_iter().chain(cached.into_iter()) {
        if !merged.iter().any(|x| x.isin.eq_ignore_ascii_case(&item.isin)) {
            merged.push(item);
        }
        if merged.len() >= 40 {
            break;
        }
    }
    Json(merged)
}

async fn api_symbol_info(
    State(state): State<AppState>,
    Path(isin): Path<String>,
) -> Json<Option<SymbolInfo>> {
    let cached = state.db.get_symbol_cache(&isin).ok().flatten();
    let mut ins_code = cached.as_ref().and_then(|c| c.ins_code.clone());
    let fallback_name = cached
        .as_ref()
        .map(|c| c.name.clone())
        .unwrap_or_else(|| isin.clone());

    // Resolve ins_code via live TSETMC search if not yet cached
    if ins_code.is_none() {
        let found = state.tsetmc.search_symbols(&fallback_name).await;
        if let Some(m) = found
            .iter()
            .find(|s| s.isin.eq_ignore_ascii_case(&isin))
            .or_else(|| found.first())
        {
            ins_code = m.ins_code.clone();
        }
    }

    // 1. Live TSETMC real-time detail (exact today's floor, ceiling, last price & max order volume)
    if let Some(ref ic) = ins_code {
        if let Some(live) = state
            .tsetmc
            .fetch_live_detail(ic, &isin, &fallback_name)
            .await
        {
            let _ = state.db.upsert_symbols_cache(&[live.clone()]);
            return Json(Some(live));
        }
    }

    // 2. Live Mofid FullInfo fallback
    let first_tok = state.db.list_accounts().ok().and_then(|list| {
        list.into_iter()
            .find(|a| a.has_token)
            .and_then(|a| state.db.get_decrypted_token(&a.id).ok().flatten())
    });
    let prov = state.registry.get(MofidPanel::MofidOnline);
    if let Some(mofid_info) = prov.fetch_symbol_full_info(&isin, first_tok.as_deref()).await {
        let _ = state.db.upsert_symbols_cache(&[mofid_info.clone()]);
        return Json(Some(mofid_info));
    }

    Json(cached)
}

async fn api_sync_symbols(
    State(state): State<AppState>,
) -> Json<serde_json::Value> {
    let list = state.tsetmc.fetch_market_watch().await;
    let synced = if !list.is_empty() {
        state.db.upsert_symbols_cache(&list).unwrap_or(0)
    } else {
        0
    };
    let total_cached = state.db.count_symbols_cache();
    Json(serde_json::json!({
        "synced": synced,
        "total_cached": total_cached
    }))
}

async fn api_sync_ntp(
    State(state): State<AppState>,
    Json(body): Json<NtpPayload>,
) -> Json<NtpSyncResult> {
    let server = body
        .server
        .filter(|s| !s.trim().is_empty())
        .unwrap_or_else(|| {
            state
                .db
                .get_settings()
                .map(|s| s.ntp_server)
                .unwrap_or_else(|_| "ir.pool.ntp.org".into())
        });
    let res = NtpClient::sync(&server).await;
    *state.ntp_status.write().unwrap() = Some(res.clone());
    Json(res)
}

async fn api_run_warmup(
    State(state): State<AppState>,
    Json(body): Json<WarmupRunPayload>,
) -> Result<Json<Vec<WarmupStats>>, (StatusCode, Json<ApiErr>)> {
    let settings = state.db.get_settings().map_err(err_resp)?;
    let accounts = state.db.list_accounts().unwrap_or_default();
    let mut tokens_by_panel: HashMap<MofidPanel, Vec<String>> = HashMap::new();
    for acc in &accounts {
        if let Ok(Some(t)) = state.db.get_decrypted_token(&acc.id) {
            tokens_by_panel.entry(acc.panel).or_default().push(t);
        }
    }

    let targets: Vec<PanelWarmupConfig> = match (body.panel, body.config) {
        (_, Some(cfg)) => vec![cfg],
        (Some(p), None) => settings
            .panel_warmups
            .into_iter()
            .filter(|w| w.panel == p)
            .collect(),
        (None, None) => settings.panel_warmups,
    };

    let mut set = tokio::task::JoinSet::new();
    for cfg in targets {
        let prov = state.registry.get(cfg.panel);
        let toks = tokens_by_panel.remove(&cfg.panel).unwrap_or_default();
        let dry = body.dry_run;
        set.spawn(async move { prov.warmup_panel(&cfg, &toks, dry).await });
    }
    let mut fresh = Vec::new();
    while let Some(res) = set.join_next().await {
        if let Ok(s) = res {
            fresh.push(s);
        }
    }

    {
        let mut guard = state.warmup_stats.write().unwrap();
        for item in &fresh {
            if let Some(pos) = guard.iter().position(|x| x.panel == item.panel) {
                guard[pos] = item.clone();
            } else {
                guard.push(item.clone());
            }
        }
    }
    let all = state.warmup_stats.read().unwrap().clone();
    emit_event(&state, "warmup-stats", &all);
    Ok(Json(all))
}

fn collect_active(db: &VaultDb) -> Result<(Vec<Account>, HashMap<String, String>), String> {
    let all = db.list_accounts().map_err(|e| e.to_string())?;
    let active: Vec<Account> = all.into_iter().filter(|a| a.active_today).collect();
    if active.is_empty() {
        return Err("هیچ اکانت فعالی در صف امروز انتخاب نشده است".into());
    }
    let mut tokens = HashMap::with_capacity(active.len());
    for acc in &active {
        if let Ok(Some(tok)) = db.get_decrypted_token(&acc.id) {
            tokens.insert(acc.id.clone(), tok);
        }
    }
    Ok((active, tokens))
}

async fn api_fire_now(
    State(state): State<AppState>,
    Json(body): Json<FireNowPayload>,
) -> Result<Json<Vec<OrderResult>>, (StatusCode, Json<ApiErr>)> {
    let (active, tokens) = collect_active(&state.db).map_err(err_resp)?;
    let ntp_offset = state
        .ntp_status
        .read()
        .unwrap()
        .as_ref()
        .map(|n| n.offset_ms)
        .unwrap_or(0);
    let results = state
        .scheduler
        .fire_now(
            active,
            tokens,
            body.order,
            body.dry_run,
            body.dispatch_order,
            body.stagger_ms,
            ntp_offset,
        )
        .await;
    for r in &results {
        let _ = state.db.insert_order_log(r);
        emit_event(&state, "order-log", r);
    }
    Ok(Json(results))
}

async fn api_start_schedule(
    State(state): State<AppState>,
    Json(body): Json<StartSchedulePayload>,
) -> Result<StatusCode, (StatusCode, Json<ApiErr>)> {
    SniperScheduler::parse_time_of_day_ms(&body.config.start_time).map_err(err_resp)?;
    let (active, tokens) = collect_active(&state.db).map_err(err_resp)?;
    let settings = state.db.get_settings().map_err(err_resp)?;

    if let Some(prev) = state.cancel_tx.lock().unwrap().take() {
        let _ = prev.send(true);
    }
    let (cancel_tx, cancel_rx) = watch::channel(false);
    *state.cancel_tx.lock().unwrap() = Some(cancel_tx);
    *state.armed.write().unwrap() = true;

    let (ev_tx, mut ev_rx) = mpsc::unbounded_channel::<ScheduleEvent>();
    let ntp_offset = state
        .ntp_status
        .read()
        .unwrap()
        .as_ref()
        .map(|n| n.offset_ms)
        .unwrap_or(0);

    let sched = state.scheduler.clone();
    let warmups = settings.panel_warmups;
    tokio::spawn(async move {
        sched
            .run_scheduled(
                active,
                tokens,
                body.order,
                body.config,
                warmups,
                ntp_offset,
                cancel_rx,
                ev_tx,
            )
            .await;
    });

    let st_bg = state.clone();
    tokio::spawn(async move {
        while let Some(ev) = ev_rx.recv().await {
            match &ev {
                ScheduleEvent::OrderCompleted { result } => {
                    let _ = st_bg.db.insert_order_log(result);
                    emit_event(&st_bg, "order-log", result);
                }
                ScheduleEvent::WarmupCompleted { stats } => {
                    *st_bg.warmup_stats.write().unwrap() = stats.clone();
                    emit_event(&st_bg, "warmup-stats", stats);
                }
                ScheduleEvent::Finished { .. } => {
                    *st_bg.armed.write().unwrap() = false;
                }
                ScheduleEvent::Armed { .. } => {}
            }
            emit_event(&st_bg, "schedule-event", &ev);
        }
        *st_bg.armed.write().unwrap() = false;
    });

    Ok(StatusCode::OK)
}

async fn api_stop_schedule(State(state): State<AppState>) -> StatusCode {
    if let Some(tx) = state.cancel_tx.lock().unwrap().take() {
        let _ = tx.send(true);
    }
    *state.armed.write().unwrap() = false;
    StatusCode::OK
}

async fn api_cancel_order(
    State(state): State<AppState>,
    Path(log_id): Path<String>,
) -> Result<Json<String>, (StatusCode, Json<ApiErr>)> {
    let logs = state.db.list_order_logs(250).map_err(err_resp)?;
    let target = logs
        .into_iter()
        .find(|l| l.id == log_id)
        .ok_or_else(|| err_resp("سفارش در گزارش یافت نشد"))?;
    let oid = target
        .broker_order_id
        .as_deref()
        .ok_or_else(|| err_resp("شناسه سفارش معتبر برای لغو وجود ندارد"))?;
    let tok = state
        .db
        .get_decrypted_token(&target.account_id)
        .ok()
        .flatten();
    let prov = state.registry.get(target.panel);
    let msg = prov
        .cancel_order(tok.as_deref(), oid, target.dry_run)
        .await
        .map_err(err_resp)?;
    state.db.mark_log_cancelled(&log_id).map_err(err_resp)?;
    Ok(Json(msg))
}

async fn api_cancel_all(
    State(state): State<AppState>,
) -> Result<Json<usize>, (StatusCode, Json<ApiErr>)> {
    let logs = state.db.list_order_logs(250).map_err(err_resp)?;
    let mut cancelled = 0usize;
    for item in logs
        .into_iter()
        .filter(|l| l.success && !l.cancelled && l.broker_order_id.is_some())
    {
        let Some(oid) = item.broker_order_id.as_deref() else {
            continue;
        };
        let tok = state.db.get_decrypted_token(&item.account_id).ok().flatten();
        let prov = state.registry.get(item.panel);
        if prov
            .cancel_order(tok.as_deref(), oid, item.dry_run)
            .await
            .is_ok()
        {
            let _ = state.db.mark_log_cancelled(&item.id);
            cancelled += 1;
        }
    }
    Ok(Json(cancelled))
}

async fn api_refresh_ranks(
    State(state): State<AppState>,
) -> Result<Json<Vec<OrderResult>>, (StatusCode, Json<ApiErr>)> {
    let logs = state.db.list_order_logs(100).map_err(err_resp)?;
    for item in &logs {
        if !item.success || item.cancelled {
            continue;
        }
        let Some(oid) = item.broker_order_id.as_deref() else {
            continue;
        };
        let tok = state.db.get_decrypted_token(&item.account_id).ok().flatten();
        let prov = state.registry.get(item.panel);
        if let Ok((rank, vol)) = prov
            .query_queue_rank(tok.as_deref(), oid, item.dry_run)
            .await
        {
            if rank.is_some() || vol.is_some() {
                let _ = state.db.update_log_queue_rank(&item.id, rank, vol);
            }
        }
    }
    Ok(Json(state.db.list_order_logs(250).map_err(err_resp)?))
}

async fn api_list_logs(
    State(state): State<AppState>,
) -> Result<Json<Vec<OrderResult>>, (StatusCode, Json<ApiErr>)> {
    Ok(Json(state.db.list_order_logs(250).map_err(err_resp)?))
}

async fn api_clear_logs(
    State(state): State<AppState>,
) -> Result<StatusCode, (StatusCode, Json<ApiErr>)> {
    state.db.clear_order_logs().map_err(err_resp)?;
    Ok(StatusCode::OK)
}

async fn api_save_settings(
    State(state): State<AppState>,
    Json(settings): Json<AppSettings>,
) -> Result<Json<AppSettings>, (StatusCode, Json<ApiErr>)> {
    state
        .registry
        .set_hamrah_order_from(settings.hamrah_order_from.clone());
    state.db.save_settings(&settings).map_err(err_resp)?;
    Ok(Json(settings))
}

async fn api_events(
    State(state): State<AppState>,
) -> Sse<impl tokio_stream::Stream<Item = Result<Event, Infallible>>> {
    let rx = state.events_tx.subscribe();
    let stream = BroadcastStream::new(rx).filter_map(|msg| match msg {
        Ok(data) => Some(Ok(Event::default().data(data))),
        Err(_) => None,
    });
    Sse::new(stream).keep_alive(KeepAlive::default())
}

async fn static_handler(uri: Uri) -> Response {
    let path = uri.path().trim_start_matches('/');
    let req_path = if path.is_empty() { "index.html" } else { path };

    if let Some(content) = UiAssets::get(req_path) {
        let mime = mime_guess::from_path(req_path).first_or_octet_stream();
        return (
            [(header::CONTENT_TYPE, mime.as_ref())],
            content.data.into_owned(),
        )
            .into_response();
    }
    if let Some(index) = UiAssets::get("index.html") {
        return (
            [(header::CONTENT_TYPE, "text/html; charset=utf-8")],
            index.data.into_owned(),
        )
            .into_response();
    }
    (StatusCode::NOT_FOUND, "UI assets not embedded").into_response()
}

fn open_browser(url: &str) {
    #[cfg(windows)]
    {
        let _ = std::process::Command::new("cmd")
            .args(["/C", "start", "", url])
            .spawn();
    }
}

#[tokio::main]
async fn main() {
    let db = VaultDb::open(vault_db_path(), machine_vault_seed())
        .expect("خطا در باز کردن پایگاه داده محلی");
    let settings = db.get_settings().unwrap_or_default();
    let registry = Arc::new(ProviderRegistry::new(settings.hamrah_order_from.clone()));
    let tsetmc = Arc::new(TsetmcClient::new());
    let scheduler = SniperScheduler::new(Arc::clone(&registry));
    let (events_tx, _) = broadcast::channel(512);

    // Background live sync of all ~1,000+ TSETMC symbols into local SQLite cache on startup
    {
        let db_bg = db.clone();
        let tsetmc_bg = Arc::clone(&tsetmc);
        tokio::spawn(async move {
            let list = tsetmc_bg.fetch_market_watch().await;
            if !list.is_empty() {
                let _ = db_bg.upsert_symbols_cache(&list);
            }
        });
    }

    let state = AppState {
        db,
        registry,
        tsetmc,
        scheduler,
        ntp_status: Arc::new(RwLock::new(None)),
        warmup_stats: Arc::new(RwLock::new(Vec::new())),
        cancel_tx: Arc::new(Mutex::new(None)),
        armed: Arc::new(RwLock::new(false)),
        unlocked: Arc::new(RwLock::new(!settings.lock_enabled)),
        events_tx,
    };

    let app = Router::new()
        .route("/api/bootstrap", get(api_bootstrap))
        .route("/api/unlock", post(api_unlock))
        .route("/api/lock", post(api_lock))
        .route("/api/password", post(api_set_password))
        .route("/api/accounts", get(api_list_accounts).post(api_save_account))
        .route("/api/accounts/seed-demo", post(api_seed_demo))
        .route("/api/accounts/rollover", post(api_rollover))
        .route("/api/accounts/login-all", post(api_login_all))
        .route("/api/accounts/{id}", delete(api_delete_account))
        .route("/api/accounts/{id}/token", post(api_update_token))
        .route("/api/accounts/{id}/login", post(api_login_account))
        .route("/api/accounts/{id}/queue", post(api_set_daily_queue))
        .route("/api/accounts/{id}/override", post(api_set_override))
        .route("/api/symbols/search", get(api_search_symbols))
        .route("/api/symbols/sync", post(api_sync_symbols))
        .route("/api/symbols/{isin}", get(api_symbol_info))
        .route("/api/ntp/sync", post(api_sync_ntp))
        .route("/api/warmup/run", post(api_run_warmup))
        .route("/api/fire-now", post(api_fire_now))
        .route("/api/schedule/start", post(api_start_schedule))
        .route("/api/schedule/stop", post(api_stop_schedule))
        .route("/api/logs", get(api_list_logs).delete(api_clear_logs))
        .route("/api/logs/refresh-ranks", post(api_refresh_ranks))
        .route("/api/logs/cancel-all", post(api_cancel_all))
        .route("/api/logs/{id}/cancel", post(api_cancel_order))
        .route("/api/settings", post(api_save_settings))
        .route("/api/events", get(api_events))
        .fallback(static_handler)
        .with_state(state);

    let mut listener_opt = None;
    let mut chosen_port = 8787u16;
    for port in 8787..=8805 {
        let addr = SocketAddr::from(([127, 0, 0, 1], port));
        if let Ok(l) = TcpListener::bind(addr).await {
            chosen_port = port;
            listener_opt = Some(l);
            break;
        }
    }
    let listener = listener_opt.expect("هیچ پورت آزاد روی 127.0.0.1 یافت نشد");
    let url = format!("http://127.0.0.1:{chosen_port}");
    println!("==========================================================");
    println!("  Mofid Sniper v2.0 (Rust Native Engine - Zero WebView2)");
    println!("  Dashboard URL: {url}");
    println!("  Press Ctrl+C to stop.");
    println!("==========================================================");
    open_browser(&url);

    axum::serve(listener, app).await.expect("server error");
}
