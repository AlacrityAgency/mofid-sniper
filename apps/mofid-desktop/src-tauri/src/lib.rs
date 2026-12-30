use mofid_adapters::MofidAdapterPool;
use mofid_core::{
    Account, AccountOrderOverride, AppSettings, HostRttStatus, MofidPanel, NtpSyncResult,
    OrderRequest, OrderResult, ScheduleConfig, SymbolInfo, WarmupMethod,
};
use mofid_scheduler::{NtpClient, ScheduleEvent, SniperScheduler};
use mofid_storage::VaultDb;
use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::{Arc, Mutex, RwLock};
use tauri::{AppHandle, Emitter, Manager, State};
use tokio::sync::{mpsc, watch};

pub struct AppState {
    db: VaultDb,
    pool: Arc<MofidAdapterPool>,
    scheduler: SniperScheduler,
    ntp_status: RwLock<Option<NtpSyncResult>>,
    host_rtt: RwLock<Vec<HostRttStatus>>,
    cancel_tx: Mutex<Option<watch::Sender<bool>>>,
    armed: RwLock<bool>,
    unlocked: RwLock<bool>,
}

#[derive(Debug, Serialize)]
pub struct BootstrapState {
    pub locked: bool,
    pub has_password: bool,
    pub armed: bool,
    pub accounts: Vec<Account>,
    pub settings: AppSettings,
    pub ntp_status: Option<NtpSyncResult>,
    pub host_rtt: Vec<HostRttStatus>,
    pub logs: Vec<OrderResult>,
}

#[derive(Debug, Deserialize)]
pub struct SaveAccountPayload {
    pub id: Option<String>,
    pub title: String,
    pub owner_group: String,
    pub panel: MofidPanel,
    pub active_today: bool,
    pub active_tomorrow: bool,
    pub buying_power: i64,
    pub raw_token: Option<String>,
    pub order_override: Option<AccountOrderOverride>,
}

fn data_dir_path(app: &AppHandle) -> PathBuf {
    app.path()
        .app_data_dir()
        .unwrap_or_else(|_| std::env::current_dir().unwrap_or_else(|_| PathBuf::from(".")))
        .join("mofid-sniper-vault.db")
}

fn machine_vault_seed() -> String {
    let user = std::env::var("USERNAME")
        .or_else(|_| std::env::var("USER"))
        .unwrap_or_else(|_| "mofid-local".into());
    let host = std::env::var("COMPUTERNAME")
        .or_else(|_| std::env::var("HOSTNAME"))
        .unwrap_or_else(|_| "workstation".into());
    format!("mofid-sniper::{host}::{user}")
}

#[tauri::command]
async fn get_bootstrap_state(state: State<'_, Arc<AppState>>) -> Result<BootstrapState, String> {
    let settings = state.db.get_settings().map_err(|e| e.to_string())?;
    let has_password = state.db.has_password().map_err(|e| e.to_string())?;
    let unlocked = *state.unlocked.read().unwrap();
    let locked = settings.lock_enabled && has_password && !unlocked;

    let accounts = if locked {
        Vec::new()
    } else {
        state.db.list_accounts().map_err(|e| e.to_string())?
    };
    let logs = if locked {
        Vec::new()
    } else {
        state.db.list_order_logs(250).map_err(|e| e.to_string())?
    };

    Ok(BootstrapState {
        locked,
        has_password,
        armed: *state.armed.read().unwrap(),
        accounts,
        settings,
        ntp_status: state.ntp_status.read().unwrap().clone(),
        host_rtt: state.host_rtt.read().unwrap().clone(),
        logs,
    })
}

#[tauri::command]
async fn unlock_app(password: String, state: State<'_, Arc<AppState>>) -> Result<bool, String> {
    let ok = state
        .db
        .check_password(&password)
        .map_err(|e| e.to_string())?;
    if ok {
        *state.unlocked.write().unwrap() = true;
    }
    Ok(ok)
}

#[tauri::command]
async fn lock_app(state: State<'_, Arc<AppState>>) -> Result<(), String> {
    *state.unlocked.write().unwrap() = false;
    Ok(())
}

#[tauri::command]
async fn set_app_password(
    new_password: String,
    enable_lock: bool,
    state: State<'_, Arc<AppState>>,
) -> Result<(), String> {
    if !new_password.trim().is_empty() {
        state
            .db
            .set_password(&new_password)
            .map_err(|e| e.to_string())?;
    } else if !enable_lock {
        state.db.set_password("").map_err(|e| e.to_string())?;
    }
    let mut settings = state.db.get_settings().map_err(|e| e.to_string())?;
    settings.lock_enabled = enable_lock;
    state
        .db
        .save_settings(&settings)
        .map_err(|e| e.to_string())?;
    *state.unlocked.write().unwrap() = true;
    Ok(())
}

#[tauri::command]
async fn list_accounts(state: State<'_, Arc<AppState>>) -> Result<Vec<Account>, String> {
    state.db.list_accounts().map_err(|e| e.to_string())
}

#[tauri::command]
async fn save_account(
    payload: SaveAccountPayload,
    state: State<'_, Arc<AppState>>,
) -> Result<Vec<Account>, String> {
    if payload.title.trim().is_empty() {
        return Err("عنوان اکانت نمی‌تواند خالی باشد".into());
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
    acc.active_today = payload.active_today;
    acc.active_tomorrow = payload.active_tomorrow;
    acc.buying_power = payload.buying_power.max(0);
    acc.order_override = payload.order_override;

    state
        .db
        .upsert_account(&acc, payload.raw_token.as_deref())
        .map_err(|e| e.to_string())?;
    state.db.list_accounts().map_err(|e| e.to_string())
}

#[tauri::command]
async fn update_account_token(
    account_id: String,
    raw_token: String,
    state: State<'_, Arc<AppState>>,
) -> Result<Vec<Account>, String> {
    state
        .db
        .update_account_token(&account_id, &raw_token)
        .map_err(|e| e.to_string())?;
    state.db.list_accounts().map_err(|e| e.to_string())
}

#[tauri::command]
async fn set_account_daily_queue(
    account_id: String,
    active_today: bool,
    active_tomorrow: bool,
    state: State<'_, Arc<AppState>>,
) -> Result<Vec<Account>, String> {
    state
        .db
        .set_daily_queue(&account_id, active_today, active_tomorrow)
        .map_err(|e| e.to_string())?;
    state.db.list_accounts().map_err(|e| e.to_string())
}

#[tauri::command]
async fn rollover_tomorrow_queue(state: State<'_, Arc<AppState>>) -> Result<Vec<Account>, String> {
    state
        .db
        .rollover_tomorrow_to_today()
        .map_err(|e| e.to_string())?;
    state.db.list_accounts().map_err(|e| e.to_string())
}

#[tauri::command]
async fn delete_account(
    account_id: String,
    state: State<'_, Arc<AppState>>,
) -> Result<Vec<Account>, String> {
    state
        .db
        .delete_account(&account_id)
        .map_err(|e| e.to_string())?;
    state.db.list_accounts().map_err(|e| e.to_string())
}

#[tauri::command]
async fn seed_demo_accounts(state: State<'_, Arc<AppState>>) -> Result<Vec<Account>, String> {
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
        acc.active_today = true;
        acc.active_tomorrow = i % 4 != 0;
        acc.buying_power = 250_000_000;
        let demo_token = format!("demo.jwt.token.account-{i:02}.{}", panel.id());
        state
            .db
            .upsert_account(&acc, Some(&demo_token))
            .map_err(|e| e.to_string())?;
    }
    state.db.list_accounts().map_err(|e| e.to_string())
}

#[tauri::command]
async fn search_symbols(
    query: String,
    state: State<'_, Arc<AppState>>,
) -> Result<Vec<SymbolInfo>, String> {
    let first_tok = state
        .db
        .list_accounts()
        .ok()
        .and_then(|list| {
            list.into_iter()
                .find(|a| a.has_token)
                .and_then(|a| state.db.get_decrypted_token(&a.id).ok().flatten())
        });
    Ok(state
        .pool
        .search_symbols(&query, first_tok.as_deref())
        .await)
}

#[tauri::command]
async fn get_symbol_info(
    isin: String,
    state: State<'_, Arc<AppState>>,
) -> Result<Option<SymbolInfo>, String> {
    let first_tok = state
        .db
        .list_accounts()
        .ok()
        .and_then(|list| {
            list.into_iter()
                .find(|a| a.has_token)
                .and_then(|a| state.db.get_decrypted_token(&a.id).ok().flatten())
        });
    Ok(state
        .pool
        .fetch_symbol_full_info(&isin, first_tok.as_deref())
        .await)
}

#[tauri::command]
async fn sync_ntp(
    server: Option<String>,
    state: State<'_, Arc<AppState>>,
) -> Result<NtpSyncResult, String> {
    let target = match server.filter(|s| !s.trim().is_empty()) {
        Some(s) => s,
        None => state
            .db
            .get_settings()
            .map(|s| s.ntp_server)
            .unwrap_or_else(|_| "ir.pool.ntp.org".into()),
    };
    let res = NtpClient::sync(&target).await;
    *state.ntp_status.write().unwrap() = Some(res.clone());
    Ok(res)
}

#[tauri::command]
async fn probe_hosts_rtt(
    method: Option<WarmupMethod>,
    timeout_ms: Option<u64>,
    state: State<'_, Arc<AppState>>,
) -> Result<Vec<HostRttStatus>, String> {
    let settings = state.db.get_settings().unwrap_or_default();
    let m = method.unwrap_or(settings.warmup.method);
    let t = timeout_ms.unwrap_or(settings.warmup.timeout_ms);
    let hosts = state.pool.probe_all_hosts(m, t).await;
    *state.host_rtt.write().unwrap() = hosts.clone();
    Ok(hosts)
}

fn collect_active_accounts_and_tokens(
    db: &VaultDb,
) -> Result<(Vec<Account>, HashMap<String, String>), String> {
    let all = db.list_accounts().map_err(|e| e.to_string())?;
    let active: Vec<Account> = all.into_iter().filter(|a| a.active_today).collect();
    if active.is_empty() {
        return Err("هیچ اکانت فعالی برای امروز انتخاب نشده است".into());
    }
    let mut tokens = HashMap::with_capacity(active.len());
    for acc in &active {
        if let Ok(Some(tok)) = db.get_decrypted_token(&acc.id) {
            tokens.insert(acc.id.clone(), tok);
        }
    }
    Ok((active, tokens))
}

#[tauri::command]
async fn fire_now(
    order: OrderRequest,
    dry_run: bool,
    stagger_ms: u64,
    app: AppHandle,
    state: State<'_, Arc<AppState>>,
) -> Result<Vec<OrderResult>, String> {
    if order.symbol_isin.trim().is_empty() || order.price <= 0 || order.quantity <= 0 {
        return Err("مشخصات نماد، قیمت یا حجم سفارش نامعتبر است".into());
    }
    let (active, tokens) = collect_active_accounts_and_tokens(&state.db)?;
    let ntp_offset = state
        .ntp_status
        .read()
        .unwrap()
        .as_ref()
        .map(|n| n.offset_ms)
        .unwrap_or(0);

    let results = state
        .scheduler
        .fire_now(active, tokens, order, dry_run, stagger_ms, ntp_offset)
        .await;

    for r in &results {
        let _ = state.db.insert_order_log(r);
        let _ = app.emit("order-log", r);
    }
    Ok(results)
}

#[tauri::command]
async fn start_schedule(
    order: OrderRequest,
    config: ScheduleConfig,
    app: AppHandle,
    state: State<'_, Arc<AppState>>,
) -> Result<(), String> {
    if order.symbol_isin.trim().is_empty() || order.price <= 0 || order.quantity <= 0 {
        return Err("مشخصات نماد، قیمت یا حجم سفارش نامعتبر است".into());
    }
    SniperScheduler::parse_time_of_day_ms(&config.target_time)?;
    let (active, tokens) = collect_active_accounts_and_tokens(&state.db)?;

    // Stop any previous armed schedule cleanly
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

    let scheduler = state.scheduler.clone();
    let state_bg = Arc::clone(&state);
    let app_bg = app.clone();

    tokio::spawn(async move {
        scheduler
            .run_scheduled(
                active,
                tokens,
                order,
                config,
                ntp_offset,
                cancel_rx,
                ev_tx,
            )
            .await;
    });

    tokio::spawn(async move {
        while let Some(ev) = ev_rx.recv().await {
            match &ev {
                ScheduleEvent::OrderCompleted { result } => {
                    let _ = state_bg.db.insert_order_log(result);
                    let _ = app_bg.emit("order-log", result);
                }
                ScheduleEvent::WarmupCompleted { hosts } => {
                    *state_bg.host_rtt.write().unwrap() = hosts.clone();
                    let _ = app_bg.emit("host-rtt", hosts);
                }
                ScheduleEvent::Finished { .. } => {
                    *state_bg.armed.write().unwrap() = false;
                }
                ScheduleEvent::Armed { .. } => {}
            }
            let _ = app_bg.emit("schedule-event", &ev);
        }
        *state_bg.armed.write().unwrap() = false;
    });

    Ok(())
}

#[tauri::command]
async fn stop_schedule(state: State<'_, Arc<AppState>>) -> Result<(), String> {
    if let Some(tx) = state.cancel_tx.lock().unwrap().take() {
        let _ = tx.send(true);
    }
    *state.armed.write().unwrap() = false;
    Ok(())
}

#[tauri::command]
async fn cancel_order(
    log_id: String,
    state: State<'_, Arc<AppState>>,
) -> Result<String, String> {
    let logs = state.db.list_order_logs(250).map_err(|e| e.to_string())?;
    let target = logs
        .into_iter()
        .find(|l| l.id == log_id)
        .ok_or_else(|| "سفارش مورد نظر در گزارش یافت نشد".to_string())?;
    let oid = target
        .broker_order_id
        .as_deref()
        .ok_or_else(|| "این ردیف شناسه سفارش معتبر برای لغو ندارد".to_string())?;
    let tok = state
        .db
        .get_decrypted_token(&target.account_id)
        .ok()
        .flatten();
    let msg = state
        .pool
        .cancel_order(target.panel, tok.as_deref(), oid, target.dry_run)
        .await
        .map_err(|e| e.to_string())?;
    state
        .db
        .mark_log_cancelled(&log_id)
        .map_err(|e| e.to_string())?;
    Ok(msg)
}

#[tauri::command]
async fn cancel_all_orders(state: State<'_, Arc<AppState>>) -> Result<usize, String> {
    let logs = state.db.list_order_logs(250).map_err(|e| e.to_string())?;
    let cancellable: Vec<OrderResult> = logs
        .into_iter()
        .filter(|l| l.success && !l.cancelled && l.broker_order_id.is_some())
        .collect();
    let mut cancelled_count = 0usize;
    for item in cancellable {
        let Some(oid) = item.broker_order_id.as_deref() else {
            continue;
        };
        let tok = state
            .db
            .get_decrypted_token(&item.account_id)
            .ok()
            .flatten();
        if state
            .pool
            .cancel_order(item.panel, tok.as_deref(), oid, item.dry_run)
            .await
            .is_ok()
        {
            let _ = state.db.mark_log_cancelled(&item.id);
            cancelled_count += 1;
        }
    }
    Ok(cancelled_count)
}

#[tauri::command]
async fn refresh_queue_ranks(state: State<'_, Arc<AppState>>) -> Result<Vec<OrderResult>, String> {
    let logs = state.db.list_order_logs(100).map_err(|e| e.to_string())?;
    for item in &logs {
        if !item.success || item.cancelled {
            continue;
        }
        let Some(oid) = item.broker_order_id.as_deref() else {
            continue;
        };
        let tok = state
            .db
            .get_decrypted_token(&item.account_id)
            .ok()
            .flatten();
        if let Ok((rank, vol)) = state
            .pool
            .query_queue_rank(item.panel, tok.as_deref(), oid, item.dry_run)
            .await
        {
            if rank.is_some() || vol.is_some() {
                let _ = state.db.update_log_queue_rank(&item.id, rank, vol);
            }
        }
    }
    state.db.list_order_logs(250).map_err(|e| e.to_string())
}

#[tauri::command]
async fn list_order_logs(state: State<'_, Arc<AppState>>) -> Result<Vec<OrderResult>, String> {
    state.db.list_order_logs(250).map_err(|e| e.to_string())
}

#[tauri::command]
async fn clear_order_logs(state: State<'_, Arc<AppState>>) -> Result<(), String> {
    state.db.clear_order_logs().map_err(|e| e.to_string())
}

#[tauri::command]
async fn save_settings(
    settings: AppSettings,
    state: State<'_, Arc<AppState>>,
) -> Result<AppSettings, String> {
    state
        .pool
        .set_hamrah_order_from(settings.hamrah_order_from.clone());
    state
        .db
        .save_settings(&settings)
        .map_err(|e| e.to_string())?;
    Ok(settings)
}

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    tauri::Builder::default()
        .setup(|app| {
            let db_path = data_dir_path(app.handle());
            let db = VaultDb::open(db_path, machine_vault_seed())
                .expect("failed to initialize Mofid Sniper SQLite vault");
            let settings = db.get_settings().unwrap_or_default();
            let pool = Arc::new(MofidAdapterPool::new(settings.hamrah_order_from.clone()));
            let scheduler = SniperScheduler::new(Arc::clone(&pool));
            let state = Arc::new(AppState {
                db,
                pool,
                scheduler,
                ntp_status: RwLock::new(None),
                host_rtt: RwLock::new(Vec::new()),
                cancel_tx: Mutex::new(None),
                armed: RwLock::new(false),
                unlocked: RwLock::new(!settings.lock_enabled),
            });
            app.manage(state);
            Ok(())
        })
        .invoke_handler(tauri::generate_handler![
            get_bootstrap_state,
            unlock_app,
            lock_app,
            set_app_password,
            list_accounts,
            save_account,
            update_account_token,
            set_account_daily_queue,
            rollover_tomorrow_queue,
            delete_account,
            seed_demo_accounts,
            search_symbols,
            get_symbol_info,
            sync_ntp,
            probe_hosts_rtt,
            fire_now,
            start_schedule,
            stop_schedule,
            cancel_order,
            cancel_all_orders,
            refresh_queue_ranks,
            list_order_logs,
            clear_order_logs,
            save_settings,
        ])
        .run(tauri::generate_context!())
        .expect("error while running Mofid Sniper");
}
