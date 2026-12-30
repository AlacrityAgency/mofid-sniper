use chrono::{Local, NaiveTime, Timelike};
use mofid_adapters::MofidAdapterPool;
use mofid_core::{Account, HostRttStatus, OrderRequest, OrderResult, ScheduleConfig};
use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::sync::Arc;
use std::time::{Duration, Instant};
use tokio::sync::{mpsc, watch, Semaphore};
use tokio::task::JoinSet;

const MAX_GLOBAL_INFLIGHT: usize = 96;

/// Raises Windows multimedia timer resolution to 1ms ONLY while armed, restoring on Drop.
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
        target_time: String,
        wait_ms: u64,
    },
    WarmupCompleted {
        hosts: Vec<HostRttStatus>,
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
    pool: Arc<MofidAdapterPool>,
}

impl SniperScheduler {
    pub fn new(pool: Arc<MofidAdapterPool>) -> Self {
        Self { pool }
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
                    "فرمت زمان «{}» نامعتبر است (مثال صحیح: 08:44:59.950)",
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
        accounts: Vec<Account>,
        tokens: HashMap<String, String>,
        base_order: OrderRequest,
        dry_run: bool,
        stagger_ms: u64,
        ntp_offset_ms: i64,
    ) -> Vec<OrderResult> {
        let now_ms = Self::current_day_ms(ntp_offset_ms);
        self.dispatch_wave(
            &accounts,
            &tokens,
            &base_order,
            dry_run,
            stagger_ms,
            now_ms,
            ntp_offset_ms,
        )
        .await
    }

    #[allow(clippy::too_many_arguments)]
    pub async fn run_scheduled(
        &self,
        accounts: Vec<Account>,
        tokens: HashMap<String, String>,
        base_order: OrderRequest,
        config: ScheduleConfig,
        ntp_offset_ms: i64,
        mut cancel_rx: watch::Receiver<bool>,
        events_tx: mpsc::UnboundedSender<ScheduleEvent>,
    ) {
        let _timer_guard = HighResTimerGuard::enable_1ms();

        let Ok(raw_target_ms) = Self::parse_time_of_day_ms(&config.target_time) else {
            let _ = events_tx.send(ScheduleEvent::Finished {
                total_sent: 0,
                succeeded: 0,
                cancelled: true,
            });
            return;
        };

        // Apply RTT compensation (firing slightly earlier so the packet hits the matching engine on time).
        let effective_target_ms = (raw_target_ms - config.rtt_compensation_ms).max(0);
        let now_ms = Self::current_day_ms(ntp_offset_ms);
        let wait_ms = if effective_target_ms > now_ms {
            (effective_target_ms - now_ms) as u64
        } else {
            0
        };

        let _ = events_tx.send(ScheduleEvent::Armed {
            total_accounts: accounts.len(),
            target_time: config.target_time.clone(),
            wait_ms,
        });

        let deadline = Instant::now() + Duration::from_millis(wait_ms);

        // Parallel non-order warmup before target time
        if config.warmup.enabled && wait_ms > config.warmup.before_ms + 50 {
            let warmup_sleep = wait_ms - config.warmup.before_ms;
            tokio::select! {
                _ = tokio::time::sleep(Duration::from_millis(warmup_sleep)) => {}
                res = cancel_rx.changed() => {
                    if res.is_err() || *cancel_rx.borrow() {
                        let _ = events_tx.send(ScheduleEvent::Finished {
                            total_sent: 0,
                            succeeded: 0,
                            cancelled: true,
                        });
                        return;
                    }
                }
            }
            let hosts = self
                .pool
                .probe_all_hosts(config.warmup.method, config.warmup.timeout_ms)
                .await;
            let _ = events_tx.send(ScheduleEvent::WarmupCompleted { hosts });
        }

        // Sleep until 3ms before deadline, then brief Monotonic Instant spin for sub-ms precision.
        let now_inst = Instant::now();
        if deadline > now_inst + Duration::from_millis(3) {
            let coarse = deadline - now_inst - Duration::from_millis(3);
            tokio::select! {
                _ = tokio::time::sleep(coarse) => {}
                res = cancel_rx.changed() => {
                    if res.is_err() || *cancel_rx.borrow() {
                        let _ = events_tx.send(ScheduleEvent::Finished {
                            total_sent: 0,
                            succeeded: 0,
                            cancelled: true,
                        });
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

        let waves = config.burst_count.clamp(1, 20);
        let mut total_sent = 0usize;
        let mut succeeded = 0usize;

        for wave in 0..waves {
            if *cancel_rx.borrow() {
                let _ = events_tx.send(ScheduleEvent::Finished {
                    total_sent,
                    succeeded,
                    cancelled: true,
                });
                return;
            }

            let wave_target = effective_target_ms + (wave as i64) * (config.burst_interval_ms as i64);
            let results = self
                .dispatch_wave(
                    &accounts,
                    &tokens,
                    &base_order,
                    config.dry_run,
                    config.stagger_ms,
                    wave_target,
                    ntp_offset_ms,
                )
                .await;

            for r in results {
                total_sent += 1;
                if r.success {
                    succeeded += 1;
                }
                let _ = events_tx.send(ScheduleEvent::OrderCompleted { result: r });
            }

            if wave + 1 < waves && config.burst_interval_ms > 0 {
                tokio::select! {
                    _ = tokio::time::sleep(Duration::from_millis(config.burst_interval_ms)) => {}
                    res = cancel_rx.changed() => {
                        if res.is_err() || *cancel_rx.borrow() {
                            let _ = events_tx.send(ScheduleEvent::Finished {
                                total_sent,
                                succeeded,
                                cancelled: true,
                            });
                            return;
                        }
                    }
                }
            }
        }

        let _ = events_tx.send(ScheduleEvent::Finished {
            total_sent,
            succeeded,
            cancelled: false,
        });
    }

    #[allow(clippy::too_many_arguments)]
    async fn dispatch_wave(
        &self,
        accounts: &[Account],
        tokens: &HashMap<String, String>,
        base_order: &OrderRequest,
        dry_run: bool,
        stagger_ms: u64,
        scheduled_ms: i64,
        ntp_offset_ms: i64,
    ) -> Vec<OrderResult> {
        let sem = Arc::new(Semaphore::new(MAX_GLOBAL_INFLIGHT));
        let mut set = JoinSet::new();

        for (idx, acc) in accounts.iter().cloned().enumerate() {
            let pool = Arc::clone(&self.pool);
            let sem_c = Arc::clone(&sem);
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
                let _permit = sem_c.acquire_owned().await.ok();
                if delay > 0 {
                    tokio::time::sleep(Duration::from_millis(delay)).await;
                }
                let actual_ms = Self::current_day_ms(ntp_offset_ms);
                let delta_ms = actual_ms - (scheduled_ms + delay as i64);
                let dispatched_at = Self::format_day_ms(actual_ms);
                pool.place_order(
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

        let mut results = Vec::with_capacity(accounts.len());
        while let Some(joined) = set.join_next().await {
            if let Ok(r) = joined {
                results.push(r);
            }
        }
        results
    }
}
