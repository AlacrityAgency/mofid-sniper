use crate::models::{
    Account, MofidPanel, OrderRequest, OrderResult, PanelWarmupConfig, SymbolInfo, WarmupStats,
};
use async_trait::async_trait;
use serde::{Deserialize, Serialize};
use thiserror::Error;

#[derive(Debug, Error)]
pub enum ProviderError {
    #[error("خطای شبکه: {0}")]
    Network(String),
    #[error("خطای احراز هویت: {0}")]
    Auth(String),
    #[error("خطای پروتکل: {0}")]
    Protocol(String),
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(tag = "status", rename_all = "snake_case")]
pub enum LoginOutcome {
    Authenticated {
        token: String,
        cookie_header: Option<String>,
        message: String,
    },
    CaptchaRequired {
        captcha_image_base64: String,
        message: String,
    },
    Failed {
        message: String,
    },
}

/// Core Broker Provider Interface (Design Pattern: Interface / Provider).
/// Decouples the scheduler, burst engine, storage, and UI from broker-specific HTTP protocols
/// so new brokers or panels can be added without modifying the core engine.
#[async_trait]
pub trait BrokerProvider: Send + Sync {
    fn panel(&self) -> MofidPanel;

    async fn login(
        &self,
        account: &Account,
        username: &str,
        password: &str,
        captcha_code: Option<&str>,
        dry_run: bool,
    ) -> Result<LoginOutcome, ProviderError>;

    async fn place_order(
        &self,
        account: &Account,
        token: Option<&str>,
        order: &OrderRequest,
        dry_run: bool,
        delta_ms: i64,
        dispatched_at: String,
    ) -> OrderResult;

    async fn cancel_order(
        &self,
        token: Option<&str>,
        broker_order_id: &str,
        dry_run: bool,
    ) -> Result<String, ProviderError>;

    async fn query_queue_rank(
        &self,
        token: Option<&str>,
        broker_order_id: &str,
        dry_run: bool,
    ) -> Result<(Option<u32>, Option<i64>), ProviderError>;

    async fn warmup_panel(
        &self,
        config: &PanelWarmupConfig,
        tokens: &[String],
        dry_run: bool,
    ) -> WarmupStats;

    async fn search_symbols(&self, query: &str, token: Option<&str>) -> Vec<SymbolInfo>;

    async fn fetch_symbol_full_info(&self, isin: &str, token: Option<&str>) -> Option<SymbolInfo>;
}
