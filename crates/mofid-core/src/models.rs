use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};
use uuid::Uuid;

/// Exact Mofid OIDC Bearer JWT lifetime: 6 hours.
pub const MOFID_TOKEN_TTL_SECS: i64 = 21_600;
pub const TOKEN_WARNING_THRESHOLD_SECS: i64 = 1_800;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum MofidPanel {
    EasyTrader,
    MofidOnline,
    HamrahPlus,
}

impl MofidPanel {
    pub const ALL: [MofidPanel; 3] = [
        MofidPanel::EasyTrader,
        MofidPanel::MofidOnline,
        MofidPanel::HamrahPlus,
    ];

    pub fn id(self) -> &'static str {
        match self {
            Self::EasyTrader => "easy_trader",
            Self::MofidOnline => "mofid_online",
            Self::HamrahPlus => "hamrah_plus",
        }
    }

    pub fn label_fa(self) -> &'static str {
        match self {
            Self::EasyTrader => "ایزی‌تریدر",
            Self::MofidOnline => "مفید آنلاین",
            Self::HamrahPlus => "همراه پلاس",
        }
    }

    pub fn host_group(self) -> &'static str {
        match self {
            Self::EasyTrader => "orbis",
            Self::MofidOnline => "apigateway_titan",
            Self::HamrahPlus => "apigateway_atlas",
        }
    }

    pub fn origin_url(self) -> &'static str {
        match self {
            Self::EasyTrader => "https://d.easytrader.ir",
            Self::MofidOnline => "https://tg.mofidonline.com",
            Self::HamrahPlus => "https://mobile.mofidonline.com",
        }
    }

    pub fn base_api_url(self) -> &'static str {
        match self {
            Self::EasyTrader => "https://api-mts.orbis.easytrader.ir",
            Self::MofidOnline | Self::HamrahPlus => "https://mofidonline.com/apigateway",
        }
    }

    pub fn order_endpoint(self) -> &'static str {
        match self {
            Self::EasyTrader => "https://api-mts.orbis.easytrader.ir/core/api/v2/order",
            Self::MofidOnline | Self::HamrahPlus => {
                "https://mofidonline.com/apigateway/api/v1/Order/send"
            }
        }
    }

    pub fn cancel_endpoint(self) -> &'static str {
        match self {
            Self::EasyTrader => "https://api-mts.orbis.easytrader.ir/core/api/v2/delete-order",
            Self::MofidOnline | Self::HamrahPlus => {
                "https://mofidonline.com/apigateway/api/v1/Order/delete"
            }
        }
    }

    pub fn default_warmup_path(self) -> &'static str {
        match self {
            Self::EasyTrader => "/core/api/v2/order",
            Self::MofidOnline | Self::HamrahPlus => "/api/v1/Order/send",
        }
    }

    pub fn app_name_header(self) -> Option<&'static str> {
        match self {
            Self::EasyTrader => None,
            Self::MofidOnline => Some("titan"),
            Self::HamrahPlus => Some("atlas"),
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum OrderSide {
    Buy,
    Sell,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "snake_case")]
pub enum OrderValidity {
    #[default]
    Day,
    GoodTillCancel,
    FillAndKill,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum TokenHealth {
    Missing,
    Valid,
    ExpiringSoon,
    Expired,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "UPPERCASE")]
pub enum WarmupMethod {
    #[default]
    Options,
    Head,
    Get,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "snake_case")]
pub enum DispatchOrder {
    #[default]
    Priority,
    Randomize,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AccountOrderOverride {
    pub symbol_isin: String,
    pub symbol_name: String,
    pub side: OrderSide,
    pub price: i64,
    pub quantity: i64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Account {
    pub id: String,
    pub title: String,
    pub owner_group: String,
    pub panel: MofidPanel,
    #[serde(default)]
    pub username: String,
    #[serde(default)]
    pub has_password: bool,
    #[serde(default = "default_priority")]
    pub priority: i32,
    pub active_today: bool,
    pub active_tomorrow: bool,
    pub has_token: bool,
    pub token_updated_at: Option<DateTime<Utc>>,
    pub token_remaining_secs: i64,
    pub token_health: TokenHealth,
    pub buying_power: i64,
    pub order_override: Option<AccountOrderOverride>,
    pub created_at: DateTime<Utc>,
}

fn default_priority() -> i32 {
    10
}

impl Account {
    pub fn compute_token_health(
        has_token: bool,
        updated_at: Option<DateTime<Utc>>,
        now: DateTime<Utc>,
    ) -> (i64, TokenHealth) {
        if !has_token {
            return (0, TokenHealth::Missing);
        }
        let Some(ts) = updated_at else {
            return (0, TokenHealth::Expired);
        };
        let elapsed = (now - ts).num_seconds().max(0);
        let remaining = (MOFID_TOKEN_TTL_SECS - elapsed).max(0);
        let health = if remaining == 0 {
            TokenHealth::Expired
        } else if remaining <= TOKEN_WARNING_THRESHOLD_SECS {
            TokenHealth::ExpiringSoon
        } else {
            TokenHealth::Valid
        };
        (remaining, health)
    }

    pub fn new(title: String, owner_group: String, panel: MofidPanel) -> Self {
        Self {
            id: Uuid::new_v4().to_string(),
            title,
            owner_group,
            panel,
            username: String::new(),
            has_password: false,
            priority: 10,
            active_today: true,
            active_tomorrow: true,
            has_token: false,
            token_updated_at: None,
            token_remaining_secs: 0,
            token_health: TokenHealth::Missing,
            buying_power: 0,
            order_override: None,
            created_at: Utc::now(),
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct OrderRequest {
    pub symbol_isin: String,
    pub symbol_name: String,
    pub side: OrderSide,
    pub price: i64,
    pub quantity: i64,
    #[serde(default)]
    pub validity: OrderValidity,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SymbolInfo {
    pub isin: String,
    #[serde(default)]
    pub ins_code: Option<String>,
    pub name: String,
    pub title: String,
    pub low_allowed_price: i64,
    pub high_allowed_price: i64,
    pub last_price: i64,
    pub min_buy_volume: i64,
    pub max_buy_volume: i64,
    pub state_code: String,
    pub source: String,
}

/// Dedicated per-panel non-order warmup configuration (EasyTrader / MofidOnline / HamrahPlus).
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PanelWarmupConfig {
    pub panel: MofidPanel,
    pub enabled: bool,
    pub method: WarmupMethod,
    pub endpoint_path: String,
    pub use_auth_token: bool,
    pub before_ms: u64,
    pub timeout_ms: u64,
    pub concurrent_probes: u32,
}

impl PanelWarmupConfig {
    pub fn default_for(panel: MofidPanel) -> Self {
        match panel {
            MofidPanel::EasyTrader => Self {
                panel,
                enabled: true,
                // OPTIONS preflight on /core/api/v2/order warms the exact Orbis TLS/HTTP2 order socket
                // without hitting GET restrictions or sending dummy orders.
                method: WarmupMethod::Options,
                endpoint_path: "/core/api/v2/order".into(),
                use_auth_token: false,
                before_ms: 1500,
                timeout_ms: 900,
                concurrent_probes: 3,
            },
            MofidPanel::MofidOnline => Self {
                panel,
                enabled: true,
                method: WarmupMethod::Options,
                endpoint_path: "/api/v1/Order/send".into(),
                use_auth_token: false,
                before_ms: 1500,
                timeout_ms: 900,
                concurrent_probes: 3,
            },
            MofidPanel::HamrahPlus => Self {
                panel,
                enabled: true,
                method: WarmupMethod::Options,
                endpoint_path: "/api/v1/Order/send".into(),
                use_auth_token: false,
                before_ms: 1500,
                timeout_ms: 900,
                concurrent_probes: 3,
            },
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct WarmupStats {
    pub panel: MofidPanel,
    pub label_fa: String,
    pub endpoint: String,
    pub method: WarmupMethod,
    pub total_requests: u32,
    pub succeeded: u32,
    pub response_rate_pct: f64,
    pub last_rtt_ms: Option<u64>,
    pub avg_rtt_ms: Option<u64>,
    pub min_rtt_ms: Option<u64>,
    pub last_http_status: Option<u16>,
    pub reachable: bool,
    pub checked_at: DateTime<Utc>,
    pub detail: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ScheduleConfig {
    /// Start time in `HH:MM:SS.mmm` (Tehran local time).
    pub start_time: String,
    /// End time in `HH:MM:SS.mmm` (used when burst_enabled = true).
    pub end_time: String,
    pub dry_run: bool,
    /// Compensate dispatch time by RTT offset (ms).
    pub rtt_compensation_ms: i64,
    /// Asynchronous Fire-and-Forget burst mode (1..=1000 ms interval between waves without waiting for responses).
    pub burst_enabled: bool,
    pub burst_interval_ms: u64,
    /// Maximum waves safety cap when burst is enabled.
    pub max_waves: u32,
    /// Priority order or randomized distribution across accounts.
    #[serde(default)]
    pub dispatch_order: DispatchOrder,
    /// Optional micro-stagger between accounts within a wave (ms).
    pub stagger_ms: u64,
    /// Run per-panel dedicated non-order warmups before start_time.
    pub warmup_before_fire: bool,
}

impl Default for ScheduleConfig {
    fn default() -> Self {
        Self {
            start_time: "08:44:59.950".into(),
            end_time: "08:45:03.000".into(),
            dry_run: true,
            rtt_compensation_ms: 0,
            burst_enabled: true,
            burst_interval_ms: 100,
            max_waves: 30,
            dispatch_order: DispatchOrder::Priority,
            stagger_ms: 0,
            warmup_before_fire: true,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct OrderResult {
    pub id: String,
    pub account_id: String,
    pub account_title: String,
    pub panel: MofidPanel,
    pub symbol_isin: String,
    pub symbol_name: String,
    pub side: OrderSide,
    pub price: i64,
    pub quantity: i64,
    pub success: bool,
    pub http_status: u16,
    pub broker_order_id: Option<String>,
    pub message: String,
    pub delta_ms: i64,
    pub rtt_ms: u64,
    pub queue_rank: Option<u32>,
    pub queue_volume_ahead: Option<i64>,
    pub dry_run: bool,
    pub dispatched_at: String,
    pub timestamp: DateTime<Utc>,
    pub cancelled: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct NtpSyncResult {
    pub server: String,
    pub offset_ms: i64,
    pub rtt_ms: u64,
    pub synced: bool,
    pub synced_at: DateTime<Utc>,
    pub detail: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AppSettings {
    pub ntp_server: String,
    pub hamrah_order_from: String,
    pub default_dry_run: bool,
    pub lock_enabled: bool,
    pub panel_warmups: Vec<PanelWarmupConfig>,
}

impl Default for AppSettings {
    fn default() -> Self {
        Self {
            ntp_server: "ir.pool.ntp.org".into(),
            hamrah_order_from: "Atlas".into(),
            default_dry_run: true,
            lock_enabled: false,
            panel_warmups: vec![
                PanelWarmupConfig::default_for(MofidPanel::EasyTrader),
                PanelWarmupConfig::default_for(MofidPanel::MofidOnline),
                PanelWarmupConfig::default_for(MofidPanel::HamrahPlus),
            ],
        }
    }
}
