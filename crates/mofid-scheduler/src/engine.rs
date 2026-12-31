use chrono::{Local, NaiveTime, Timelike};
use mofid_adapters::ProviderRegistry;
use mofid_core::{
    Account, DispatchOrder, MofidPanel, OrderRequest, OrderResult, PanelWarmupConfig,
    ScheduleConfig, WarmupStats,
};
use rand::seq::SliceRandom;
use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::sync::Arc;
use std::time::{Duration, Instant};
use tokio::sync::{mpsc, watch, Semaphore};
use tokio::task::JoinSet;

const MAX_GLOBAL_INFLIGHT: usize = 128;

#[cfg(windows)]
struct HighResTimerGuard(bool);

#[cfg(windows)]
impl HighResTimerGuard {
    fn enable_1ms() -> Self {
        #[link(name = "winmm")]
        extern "system" {
            fn timeBeginPeriod(u_period: u32) -> u32;
        }
        let ok = unsafe { timeBeginPeriod(1) == 0 };
        Self(ok)
    }
}

#[cfg(windows)]
impl Drop for HighResTimerGuard {
    fn drop(&mut self) {
        if self.0 {
            #[link(name = "winmm")]
            extern "system" {
                fn timeEndPeriod(u_period: u32) -> u32;
            }
            unsafe {
                timeEndPeriod(1);
            }
        }
    }
}

#[cfg(not(windows))]
struct HighResTimerGuard;

#[cfg(not(windows))]
impl HighResTimerGuard {
    fn enable_1ms() -> Self {
        Self
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum ScheduleEvent {
    Armed {
        total_accounts: usize,
        start_time: String,
        end_time: String,
        wait_ms: u64,
    },
    WarmupCompleted {
        stats: Vec<WarmupStats>,
    },
    OrderCompleted {
        result: OrderResult,
    },
    Finished {
        total_sent: usize,
        succeeded: usize,
        cancelled: bool,
    },
}

#[derive(Clone)]
pub struct SniperScheduler {
    registry: Arc<ProviderRegistry>,
}

impl SniperScheduler {
    pub fn new(registry: Arc<ProviderRegistry>) -> Self {
        Self { registry }
    }

    pub fn parse_time_of_day_ms(raw: &str) -> Result<i64, String> {
        let normalized: String = raw
            .trim()
            .chars()
            .map(|c| match c {
                '\u{06F0}'..='\u{06F9}' => {
                    char::from_u32((c as u32 - 0x06F0) + b'0' as u32).unwrap_or(c)
                }
                '\u{0660}'..='\u{0669}' => {
                    char::from_u32((c as u32 - 0x0660) + b'0' as u32).unwrap_or(c)
                }
                _ => c,
            })
            .collect();

        let parsed = NaiveTime::parse_from_str(&normalized, "%H:%M:%S%.f")
            .or_else(|_| NaiveTime::parse_from_str(&normalized, "%H:%M:%S"))
            .map_err(|_| {
                format!(
                    "فرمت زمان «{}» نامعتبر است (نمونه صحیح: 08:44:59.950)",
                    raw.trim()
                )
            })?;

        let ms = (parsed.num_seconds_from_midnight() as i64) * 1000
            + ((parsed.nanosecond() % 1_000_000_000) as i64) / 1_000_000;
        Ok(ms)
    }

    pub fn current_day_ms(ntp_offset_ms: i64) -> i64 {
        let now_local = Local::now().time();
        let raw = (now_local.num_seconds_from_midnight() as i64) * 1000
            + ((now_local.nanosecond() % 1_000_000_000) as i64) / 1_000_000
            + ntp_offset_ms;
        raw.rem_euclid(86_400_000)
    }

    pub fn format_day_ms(day_ms: i64) -> String {
        let clamped = day_ms.rem_euclid(86_400_000);
        let h = clamped / 3_600_000;
        let m = (clamped % 3_600_000) / 60_000;
        let s = (clamped % 60_000) / 1_000;
        let ms = clamped % 1_000;
        format!("{h:02}:{m:02}:{s:02}.{ms:03}")
    }

    pub async fn fire_now(
        &self,
        mut accounts: Vec<Account>,
        tokens: HashMap<String, String>,
        base_order: OrderRequest,
        dry_run: bool,
        dispatch_order: DispatchOrder,
        stagger_ms: u64,
        ntp_offset_ms: i64,
    ) -> Vec<OrderResult> {
        order_accounts(&mut accounts, dispatch_order);
        let now_ms = Self::current_day_ms(ntp_offset_ms);
        let sem = Arc::new(Semaphore::new(MAX_GLOBAL_INFLIGHT));
        let mut set = JoinSet::new();
        self.spawn_wave(
            &mut set,
            &accounts,
            &tokens,
            &base_order,
            dry_run,
            stagger_ms,
            now_ms,
            ntp_offset_ms,
            &sem,
        );
        let mut out = Vec::with_capacity(accounts.len());
        while let Some(joined) = set.join_next().await {
            if let Ok(r) = joined {
                out.push(r);
            }
        }
        out
    }

    /// True Asynchronous Fire-and-Forget Burst Scheduler with Start/End time window,
    /// per-panel dedicated non-order warmups, Priority/Randomize ordering, and 1ms Windows timer precision.
    #[allow(clippy::too_many_arguments)]
    pub async fn run_scheduled(
        &self,
        accounts: Vec<Account>,
        tokens: HashMap<String, String>,
        base_order: OrderRequest,
        config: ScheduleConfig,
        panel_warmups: Vec<PanelWarmupConfig>,
        ntp_offset_ms: i64,
        mut cancel_rx: watch::Receiver<bool>,
        events_tx: mpsc::UnboundedSender<ScheduleEvent>,
    ) {
        let _timer_guard = HighResTimerGuard::enable_1ms();

        let Ok(raw_start_ms) = Self::parse_time_of_day_ms(&config.start_time) else {
            let _ = events_tx.send(ScheduleEvent::Finished {
                total_sent: 0,
                succeeded: 0,
                cancelled: true,
            });
            return;
        };
        let end_ms = Self::parse_time_of_day_ms(&config.end_time)
            .ok()
            .filter(|&e| e > raw_start_ms)
            .unwrap_or(raw_start_ms + 3_000);

        let effective_start_ms = (raw_start_ms - config.rtt_compensation_ms).max(0);
        let now_ms = Self::current_day_ms(ntp_offset_ms);
        let wait_ms = if effective_start_ms > now_ms {
            (effective_start_ms - now_ms) as u64
        } else {
            0
        };

        let _ = events_tx.send(ScheduleEvent::Armed {
            total_accounts: accounts.len(),
            start_time: config.start_time.clone(),
            end_time: config.end_time.clone(),
            wait_ms,
        });

        let deadline = Instant::now() + Duration::from_millis(wait_ms);

        // Run panel-specific non-order warmups before start_time without blocking the fire deadline
        if config.warmup_before_fire {
            let max_before = panel_warmups
                .iter()
                .filter(|w| w.enabled)
                .map(|w| w.before_ms)
                .max()
                .unwrap_or(1500);
            if wait_ms > max_before + 80 {
                let sleep_until_warmup = wait_ms - max_before;
                tokio::select! {
                    _ = tokio::time::sleep(Duration::from_millis(sleep_until_warmup)) => {}
                    res = cancel_rx.changed() => {
                        if res.is_err() || *cancel_rx.borrow() {
                            let _ = events_tx.send(ScheduleEvent::Finished { total_sent: 0, succeeded: 0, cancelled: true });
                            return;
                        }
                    }
                }
                let mut wset = JoinSet::new();
                for wcfg in panel_warmups.iter().filter(|w| w.enabled).cloned() {
                    let prov = self.registry.get(wcfg.panel);
                    let panel_tokens: Vec<String> = accounts
                        .iter()
                        .filter(|a| a.panel == wcfg.panel)
                        .filter_map(|a| tokens.get(&a.id).cloned())
                        .collect();
                    let dry = config.dry_run;
                    wset.spawn(async move { prov.warmup_panel(&wcfg, &panel_tokens, dry).await });
                }
                let mut stats = Vec::new();
                while let Some(r) = wset.join_next().await {
                    if let Ok(s) = r {
                        stats.push(s);
                    }
                }
                let _ = events_tx.send(ScheduleEvent::WarmupCompleted { stats });
            }
        }

        // Sleep until 3ms before deadline, then brief Monotonic spin for sub-ms precision.
        let now_inst = Instant::now();
        if deadline > now_inst + Duration::from_millis(3) {
            let coarse = deadline - now_inst - Duration::from_millis(3);
            tokio::select! {
                _ = tokio::time::sleep(coarse) => {}
                res = cancel_rx.changed() => {
                    if res.is_err() || *cancel_rx.borrow() {
                        let _ = events_tx.send(ScheduleEvent::Finished { total_sent: 0, succeeded: 0, cancelled: true });
                        return;
                    }
                }
            }
        }

        while Instant::now() < deadline {
            if *cancel_rx.borrow() {
                let _ = events_tx.send(ScheduleEvent::Finished {
                    total_sent: 0,
                    succeeded: 0,
                    cancelled: true,
                });
                return;
            }
            std::hint::spin_loop();
        }

        // True Asynchronous Fire-and-Forget Burst Loop:
        // Spawns waves on exact burst_interval_ms cadence WITHOUT awaiting prior responses.
        let sem = Arc::new(Semaphore::new(MAX_GLOBAL_INFLIGHT));
        let mut inflight = JoinSet::new();
        let interval_ms = config.burst_interval_ms.clamp(1, 1000);
        let max_waves = if config.burst_enabled {
            config.max_waves.clamp(1, 200)
        } else {
            1
        };

        let mut total_sent = 0usize;
        let mut succeeded = 0usize;
        let mut cancelled = false;
        let mut wave_idx = 0u32;

        loop {
            if *cancel_rx.borrow() {
                cancelled = true;
                break;
            }
            let cur_ms = Self::current_day_ms(ntp_offset_ms);
            if wave_idx > 0 && cur_ms >= end_ms {
                break;
            }
            if wave_idx >= max_waves {
                break;
            }

            let mut wave_accounts = accounts.clone();
            order_accounts(&mut wave_accounts, config.dispatch_order);
            let wave_target_ms = effective_start_ms + (wave_idx as i64) * (interval_ms as i64);

            self.spawn_wave(
                &mut inflight,
                &wave_accounts,
                &tokens,
                &base_order,
                config.dry_run,
                config.stagger_ms,
                wave_target_ms,
                ntp_offset_ms,
                &sem,
            );
            wave_idx += 1;

            // Drain any already-completed responses without blocking the next burst wave!
            while let Some(joined) = inflight.try_join_next() {
                if let Ok(r) = joined {
                    total_sent += 1;
                    if r.success {
                        succeeded += 1;
                    }
                    let _ = events_tx.send(ScheduleEvent::OrderCompleted { result: r });
                }
            }

            if !config.burst_enabled || wave_idx >= max_waves {
                break;
            }

            tokio::select! {
                _ = tokio::time::sleep(Duration::from_millis(interval_ms)) => {}
                res = cancel_rx.changed() => {
                    if res.is_err() || *cancel_rx.borrow() {
                        cancelled = true;
                        break;
                    }
                }
            }
        }

        // Collect remaining in-flight responses cleanly
        while let Some(joined) = inflight.join_next().await {
            if let Ok(r) = joined {
                total_sent += 1;
                if r.success {
                    succeeded += 1;
                }
                let _ = events_tx.send(ScheduleEvent::OrderCompleted { result: r });
            }
        }

        let _ = events_tx.send(ScheduleEvent::Finished {
            total_sent,
            succeeded,
            cancelled,
        });
    }

    #[allow(clippy::too_many_arguments)]
    fn spawn_wave(
        &self,
        set: &mut JoinSet<OrderResult>,
        accounts: &[Account],
        tokens: &HashMap<String, String>,
        base_order: &OrderRequest,
        dry_run: bool,
        stagger_ms: u64,
        scheduled_ms: i64,
        ntp_offset_ms: i64,
        sem: &Arc<Semaphore>,
    ) {
        for (idx, acc) in accounts.iter().cloned().enumerate() {
            let provider = self.registry.get(acc.panel);
            let Ok(permit) = Arc::clone(sem).try_acquire_owned() else {
                continue;
            };
            let token_opt = tokens.get(&acc.id).cloned();
            let order = match &acc.order_override {
                Some(ov) if !ov.symbol_isin.trim().is_empty() && ov.price > 0 && ov.quantity > 0 => {
                    OrderRequest {
                        symbol_isin: ov.symbol_isin.clone(),
                        symbol_name: ov.symbol_name.clone(),
                        side: ov.side,
                        price: ov.price,
                        quantity: ov.quantity,
                        validity: base_order.validity,
                    }
                }
                _ => base_order.clone(),
            };
            let delay = stagger_ms.saturating_mul(idx as u64);

            set.spawn(async move {
                let _guard = permit;
                if delay > 0 {
                    tokio::time::sleep(Duration::from_millis(delay)).await;
                }
                let actual_ms = Self::current_day_ms(ntp_offset_ms);
                let delta_ms = actual_ms - (scheduled_ms + delay as i64);
                let dispatched_at = Self::format_day_ms(actual_ms);
                provider
                    .place_order(
                        &acc,
                        token_opt.as_deref(),
                        &order,
                        dry_run,
                        delta_ms,
                        dispatched_at,
                    )
                    .await
            });
        }
    }
}

fn order_accounts(accounts: &mut [Account], mode: DispatchOrder) {
    match mode {
        DispatchOrder::Priority => {
            accounts.sort_by_key(|a| a.priority);
        }
        DispatchOrder::Randomize => {
            let mut rng = rand::thread_rng();
            accounts.shuffle(&mut rng);
        }
    }
}

pub fn panel_tokens_for(
    accounts: &[Account],
    tokens: &HashMap<String, String>,
    panel: MofidPanel,
) -> Vec<String> {
    accounts
        .iter()
        .filter(|a| a.panel == panel)
        .filter_map(|a| tokens.get(&a.id).cloned())
        .collect()
}
