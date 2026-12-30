use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};
use uuid::Uuid;

/// Exact Mofid OIDC Bearer JWT lifetime: 6 hours (fixes legacy 42,600s bug).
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
            Self::MofidOnline | Self::HamrahPlus => "apigateway",
        }
    }

    pub fn origin_url(self) -> &'static str {
        match self {
            Self::EasyTrader => "https://d.easytrader.ir",
            Self::MofidOnline => "https://tg.mofidonline.com",
            Self::HamrahPlus => "https://mobile.mofidonline.com",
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

    pub fn open_orders_endpoint(self) -> &'static str {
        match self {
            Self::EasyTrader => "https://api-mts.orbis.easytrader.ir/core/api/order",
            Self::MofidOnline | Self::HamrahPlus => {
                "https://mofidonline.com/apigateway/api/v1/Order/open-orders"
            }
        }
    }

    pub fn warmup_endpoint(self) -> &'static str {
        match self {
            Self::EasyTrader => "https://api-mts.orbis.easytrader.ir/easy/api/money",
            Self::MofidOnline | Self::HamrahPlus => {
                "https://mofidonline.com/apigateway/api/v1/Order/open-orders"
            }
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
    Head,
    Get,
    Options,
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

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct WarmupConfig {
    pub enabled: bool,
    pub method: WarmupMethod,
    /// Milliseconds before target_time to execute parallel non-order warmup per host.
    pub before_ms: u64,
    /// Timeout per warmup request (ms) so it never blocks order dispatch.
    pub timeout_ms: u64,
}

impl Default for WarmupConfig {
    fn default() -> Self {
        Self {
            enabled: true,
            method: WarmupMethod::Head,
            before_ms: 1500,
            timeout_ms: 900,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ScheduleConfig {
    /// Target time in `HH:MM:SS.mmm` (Tehran local time).
    pub target_time: String,
    pub dry_run: bool,
    /// Compensate dispatch time by half of measured RTT (ms).
    pub rtt_compensation_ms: i64,
    /// Number of waves to send per account (1 = single sniper shot, >1 = burst).
    pub burst_count: u32,
    /// Interval between burst waves in ms.
    pub burst_interval_ms: u64,
    /// Optional stagger between accounts sharing the same host (ms).
    pub stagger_ms: u64,
    pub warmup: WarmupConfig,
}

impl Default for ScheduleConfig {
    fn default() -> Self {
        Self {
            target_time: "08:44:59.950".into(),
            dry_run: true,
            rtt_compensation_ms: 0,
            burst_count: 1,
            burst_interval_ms: 60,
            stagger_ms: 0,
            warmup: WarmupConfig::default(),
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
    /// Exact dispatch deviation from scheduled target time in milliseconds (negative = early, positive = late).
    pub delta_ms: i64,
    /// Measured network round-trip time in milliseconds.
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
pub struct HostRttStatus {
    pub host_group: String,
    pub label_fa: String,
    pub endpoint: String,
    pub rtt_ms: Option<u64>,
    pub reachable: bool,
    pub http_status: Option<u16>,
    pub checked_at: DateTime<Utc>,
    pub detail: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AppSettings {
    pub ntp_server: String,
    pub hamrah_order_from: String,
    pub default_dry_run: bool,
    pub lock_enabled: bool,
    pub warmup: WarmupConfig,
}

impl Default for AppSettings {
    fn default() -> Self {
        Self {
            ntp_server: "ir.pool.ntp.org".into(),
            hamrah_order_from: "Atlas".into(),
            default_dry_run: true,
            lock_enabled: false,
            warmup: WarmupConfig::default(),
        }
    }
}
