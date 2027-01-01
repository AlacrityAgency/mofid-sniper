use chrono::{DateTime, Utc};
use mofid_core::{
    decrypt_secret, encrypt_secret, hash_password, verify_password, Account, AccountOrderOverride,
    AppSettings, MofidPanel, OrderResult, OrderSide, PanelWarmupConfig, SymbolInfo,
};
use rusqlite::{params, Connection, OptionalExtension};
use std::path::Path;
use std::sync::{Arc, Mutex};
use thiserror::Error;

#[derive(Debug, Error)]
pub enum StorageError {
    #[error("خطای پایگاه داده: {0}")]
    Sql(#[from] rusqlite::Error),
    #[error("خطای رمزنگاری: {0}")]
    Crypto(#[from] mofid_core::CryptoError),
    #[error("خطای سریال‌سازی: {0}")]
    Json(#[from] serde_json::Error),
    #[error("اکانت مورد نظر یافت نشد")]
    NotFound,
}

#[derive(Clone)]
pub struct VaultDb {
    conn: Arc<Mutex<Connection>>,
    key_seed: String,
}

impl VaultDb {
    pub fn open<P: AsRef<Path>>(path: P, key_seed: String) -> Result<Self, StorageError> {
        if let Some(parent) = path.as_ref().parent() {
            let _ = std::fs::create_dir_all(parent);
        }
        let conn = Connection::open(path)?;
        conn.pragma_update(None, "journal_mode", "WAL")?;
        conn.pragma_update(None, "synchronous", "NORMAL")?;
        conn.execute_batch(
            r#"
            CREATE TABLE IF NOT EXISTS accounts (
                id TEXT PRIMARY KEY,
                title TEXT NOT NULL,
                owner_group TEXT NOT NULL DEFAULT 'عمومی',
                panel TEXT NOT NULL,
                username TEXT NOT NULL DEFAULT '',
                password_enc TEXT NOT NULL DEFAULT '',
                priority INTEGER NOT NULL DEFAULT 10,
                active_today INTEGER NOT NULL DEFAULT 1,
                active_tomorrow INTEGER NOT NULL DEFAULT 1,
                token_enc TEXT NOT NULL DEFAULT '',
                token_updated_at TEXT,
                buying_power INTEGER NOT NULL DEFAULT 0,
                order_override_json TEXT,
                created_at TEXT NOT NULL
            );

            CREATE TABLE IF NOT EXISTS order_logs (
                id TEXT PRIMARY KEY,
                account_id TEXT NOT NULL,
                account_title TEXT NOT NULL,
                panel TEXT NOT NULL,
                symbol_isin TEXT NOT NULL,
                symbol_name TEXT NOT NULL,
                side TEXT NOT NULL,
                price INTEGER NOT NULL,
                quantity INTEGER NOT NULL,
                success INTEGER NOT NULL,
                http_status INTEGER NOT NULL,
                broker_order_id TEXT,
                message TEXT NOT NULL,
                delta_ms INTEGER NOT NULL,
                rtt_ms INTEGER NOT NULL,
                queue_rank INTEGER,
                queue_volume_ahead INTEGER,
                dry_run INTEGER NOT NULL,
                dispatched_at TEXT NOT NULL,
                timestamp TEXT NOT NULL,
                cancelled INTEGER NOT NULL DEFAULT 0
            );

            CREATE TABLE IF NOT EXISTS kv_store (
                k TEXT PRIMARY KEY,
                v TEXT NOT NULL
            );

            CREATE TABLE IF NOT EXISTS symbols_cache (
                isin TEXT PRIMARY KEY,
                ins_code TEXT,
                name TEXT NOT NULL,
                title TEXT NOT NULL,
                low_allowed_price INTEGER NOT NULL DEFAULT 0,
                high_allowed_price INTEGER NOT NULL DEFAULT 0,
                last_price INTEGER NOT NULL DEFAULT 0,
                min_buy_volume INTEGER NOT NULL DEFAULT 1,
                max_buy_volume INTEGER NOT NULL DEFAULT 100000,
                state_code TEXT NOT NULL DEFAULT 'مجاز',
                source TEXT NOT NULL DEFAULT 'cache',
                updated_at TEXT NOT NULL
            );
            "#,
        )?;

        // Safe migrations for existing v1 databases
        let _ = conn.execute("ALTER TABLE accounts ADD COLUMN username TEXT NOT NULL DEFAULT ''", []);
        let _ = conn.execute("ALTER TABLE accounts ADD COLUMN password_enc TEXT NOT NULL DEFAULT ''", []);
        let _ = conn.execute("ALTER TABLE accounts ADD COLUMN priority INTEGER NOT NULL DEFAULT 10", []);

        Ok(Self {
            conn: Arc::new(Mutex::new(conn)),
            key_seed,
        })
    }

    pub fn list_accounts(&self) -> Result<Vec<Account>, StorageError> {
        let guard = self.conn.lock().unwrap();
        let mut stmt = guard.prepare(
            "SELECT id, title, owner_group, panel, username, password_enc, priority,
                    active_today, active_tomorrow, token_enc, token_updated_at,
                    buying_power, order_override_json, created_at
             FROM accounts
             ORDER BY priority ASC, created_at ASC",
        )?;
        let now = Utc::now();
        let rows = stmt.query_map([], |row| {
            let panel_str: String = row.get(3)?;
            let panel = parse_panel(&panel_str);
            let username: String = row.get(4)?;
            let password_enc: String = row.get(5)?;
            let priority: i32 = row.get(6)?;
            let token_enc: String = row.get(9)?;
            let token_updated_str: Option<String> = row.get(10)?;
            let token_updated_at = token_updated_str
                .as_deref()
                .and_then(|s| DateTime::parse_from_rfc3339(s).ok())
                .map(|dt| dt.with_timezone(&Utc));
            let has_token = !token_enc.trim().is_empty();
            let (token_remaining_secs, token_health) =
                Account::compute_token_health(has_token, token_updated_at, now);
            let override_json: Option<String> = row.get(12)?;
            let order_override = override_json
                .as_deref()
                .and_then(|s| serde_json::from_str::<AccountOrderOverride>(s).ok());
            let created_str: String = row.get(13)?;
            let created_at = DateTime::parse_from_rfc3339(&created_str)
                .map(|d| d.with_timezone(&Utc))
                .unwrap_or_else(|_| Utc::now());

            Ok(Account {
                id: row.get(0)?,
                title: row.get(1)?,
                owner_group: row.get(2)?,
                panel,
                username,
                has_password: !password_enc.trim().is_empty(),
                priority,
                active_today: row.get::<_, i64>(7)? != 0,
                active_tomorrow: row.get::<_, i64>(8)? != 0,
                has_token,
                token_updated_at,
                token_remaining_secs,
                token_health,
                buying_power: row.get(11)?,
                order_override,
                created_at,
            })
        })?;

        let mut out = Vec::new();
        for item in rows {
            out.push(item?);
        }
        Ok(out)
    }

    pub fn upsert_account(
        &self,
        account: &Account,
        raw_password: Option<&str>,
        raw_token: Option<&str>,
    ) -> Result<(), StorageError> {
        let guard = self.conn.lock().unwrap();
        let existing: Option<(String, String, Option<String>)> = guard
            .query_row(
                "SELECT password_enc, token_enc, token_updated_at FROM accounts WHERE id = ?1",
                params![&account.id],
                |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)),
            )
            .optional()?;

        let (prev_pwd, prev_tok, prev_tok_ts) =
            existing.unwrap_or((String::new(), String::new(), None));

        let password_enc = match raw_password {
            Some(p) if !p.trim().is_empty() => encrypt_secret(&self.key_seed, p.trim())?,
            _ => prev_pwd,
        };

        let (token_enc, token_updated_at) = match raw_token {
            Some(tok) if !tok.trim().is_empty() => {
                let clean = tok.trim().strip_prefix("Bearer ").unwrap_or(tok.trim());
                let enc = encrypt_secret(&self.key_seed, clean)?;
                (enc, Some(Utc::now().to_rfc3339()))
            }
            Some(_) => (String::new(), None),
            None => (prev_tok, prev_tok_ts),
        };

        let override_json = account
            .order_override
            .as_ref()
            .map(serde_json::to_string)
            .transpose()?;

        guard.execute(
            "INSERT INTO accounts (
                id, title, owner_group, panel, username, password_enc, priority,
                active_today, active_tomorrow, token_enc, token_updated_at,
                buying_power, order_override_json, created_at
             ) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13, ?14)
             ON CONFLICT(id) DO UPDATE SET
                title = excluded.title,
                owner_group = excluded.owner_group,
                panel = excluded.panel,
                username = excluded.username,
                password_enc = excluded.password_enc,
                priority = excluded.priority,
                active_today = excluded.active_today,
                active_tomorrow = excluded.active_tomorrow,
                token_enc = excluded.token_enc,
                token_updated_at = excluded.token_updated_at,
                buying_power = excluded.buying_power,
                order_override_json = excluded.order_override_json",
            params![
                account.id,
                account.title,
                account.owner_group,
                account.panel.id(),
                account.username,
                password_enc,
                account.priority,
                i64::from(account.active_today),
                i64::from(account.active_tomorrow),
                token_enc,
                token_updated_at,
                account.buying_power,
                override_json,
                account.created_at.to_rfc3339(),
            ],
        )?;
        Ok(())
    }

    pub fn update_account_order_override(
        &self,
        account_id: &str,
        order_override: Option<&AccountOrderOverride>,
    ) -> Result<(), StorageError> {
        let json = order_override.map(serde_json::to_string).transpose()?;
        let guard = self.conn.lock().unwrap();
        let affected = guard.execute(
            "UPDATE accounts SET order_override_json = ?1 WHERE id = ?2",
            params![json, account_id],
        )?;
        if affected == 0 {
            return Err(StorageError::NotFound);
        }
        Ok(())
    }

    pub fn update_account_token(&self, account_id: &str, raw_token: &str) -> Result<(), StorageError> {
        let clean = raw_token
            .trim()
            .strip_prefix("Bearer ")
            .unwrap_or(raw_token.trim());
        let enc = if clean.is_empty() {
            String::new()
        } else {
            encrypt_secret(&self.key_seed, clean)?
        };
        let ts = if clean.is_empty() {
            None
        } else {
            Some(Utc::now().to_rfc3339())
        };
        let guard = self.conn.lock().unwrap();
        let affected = guard.execute(
            "UPDATE accounts SET token_enc = ?1, token_updated_at = ?2 WHERE id = ?3",
            params![enc, ts, account_id],
        )?;
        if affected == 0 {
            return Err(StorageError::NotFound);
        }
        Ok(())
    }

    pub fn get_decrypted_credentials(
        &self,
        account_id: &str,
    ) -> Result<(String, String), StorageError> {
        let guard = self.conn.lock().unwrap();
        let row: Option<(String, String)> = guard
            .query_row(
                "SELECT username, password_enc FROM accounts WHERE id = ?1",
                params![account_id],
                |r| Ok((r.get(0)?, r.get(1)?)),
            )
            .optional()?;
        let Some((user, pwd_enc)) = row else {
            return Err(StorageError::NotFound);
        };
        let pwd = if pwd_enc.trim().is_empty() {
            String::new()
        } else {
            decrypt_secret(&self.key_seed, &pwd_enc)?
        };
        Ok((user, pwd))
    }

    pub fn get_decrypted_token(&self, account_id: &str) -> Result<Option<String>, StorageError> {
        let guard = self.conn.lock().unwrap();
        let enc_opt: Option<String> = guard
            .query_row(
                "SELECT token_enc FROM accounts WHERE id = ?1",
                params![account_id],
                |r| r.get(0),
            )
            .optional()?;
        let Some(enc) = enc_opt else {
            return Ok(None);
        };
        if enc.trim().is_empty() {
            return Ok(None);
        }
        Ok(Some(decrypt_secret(&self.key_seed, &enc)?))
    }

    pub fn set_daily_queue(
        &self,
        account_id: &str,
        active_today: bool,
        active_tomorrow: bool,
    ) -> Result<(), StorageError> {
        let guard = self.conn.lock().unwrap();
        let affected = guard.execute(
            "UPDATE accounts SET active_today = ?1, active_tomorrow = ?2 WHERE id = ?3",
            params![i64::from(active_today), i64::from(active_tomorrow), account_id],
        )?;
        if affected == 0 {
            return Err(StorageError::NotFound);
        }
        Ok(())
    }

    pub fn rollover_tomorrow_to_today(&self) -> Result<usize, StorageError> {
        let guard = self.conn.lock().unwrap();
        let count = guard.execute("UPDATE accounts SET active_today = active_tomorrow", [])?;
        Ok(count)
    }

    pub fn delete_account(&self, account_id: &str) -> Result<(), StorageError> {
        let guard = self.conn.lock().unwrap();
        guard.execute("DELETE FROM accounts WHERE id = ?1", params![account_id])?;
        Ok(())
    }

    pub fn insert_order_log(&self, res: &OrderResult) -> Result<(), StorageError> {
        let guard = self.conn.lock().unwrap();
        guard.execute(
            "INSERT OR REPLACE INTO order_logs (
                id, account_id, account_title, panel, symbol_isin, symbol_name,
                side, price, quantity, success, http_status, broker_order_id,
                message, delta_ms, rtt_ms, queue_rank, queue_volume_ahead,
                dry_run, dispatched_at, timestamp, cancelled
             ) VALUES (
                ?1, ?2, ?3, ?4, ?5, ?6,
                ?7, ?8, ?9, ?10, ?11, ?12,
                ?13, ?14, ?15, ?16, ?17,
                ?18, ?19, ?20, ?21
             )",
            params![
                res.id,
                res.account_id,
                res.account_title,
                res.panel.id(),
                res.symbol_isin,
                res.symbol_name,
                match res.side {
                    OrderSide::Buy => "buy",
                    OrderSide::Sell => "sell",
                },
                res.price,
                res.quantity,
                i64::from(res.success),
                res.http_status as i64,
                res.broker_order_id,
                res.message,
                res.delta_ms,
                res.rtt_ms as i64,
                res.queue_rank.map(|r| r as i64),
                res.queue_volume_ahead,
                i64::from(res.dry_run),
                res.dispatched_at,
                res.timestamp.to_rfc3339(),
                i64::from(res.cancelled),
            ],
        )?;
        Ok(())
    }

    pub fn mark_log_cancelled(&self, log_id: &str) -> Result<(), StorageError> {
        let guard = self.conn.lock().unwrap();
        guard.execute("UPDATE order_logs SET cancelled = 1 WHERE id = ?1", params![log_id])?;
        Ok(())
    }

    pub fn update_log_queue_rank(
        &self,
        log_id: &str,
        queue_rank: Option<u32>,
        queue_volume_ahead: Option<i64>,
    ) -> Result<(), StorageError> {
        let guard = self.conn.lock().unwrap();
        guard.execute(
            "UPDATE order_logs SET queue_rank = ?1, queue_volume_ahead = ?2 WHERE id = ?3",
            params![queue_rank.map(|r| r as i64), queue_volume_ahead, log_id],
        )?;
        Ok(())
    }

    pub fn list_order_logs(&self, limit: usize) -> Result<Vec<OrderResult>, StorageError> {
        let guard = self.conn.lock().unwrap();
        let mut stmt = guard.prepare(
            "SELECT id, account_id, account_title, panel, symbol_isin, symbol_name,
                    side, price, quantity, success, http_status, broker_order_id,
                    message, delta_ms, rtt_ms, queue_rank, queue_volume_ahead,
                    dry_run, dispatched_at, timestamp, cancelled
             FROM order_logs
             ORDER BY timestamp DESC
             LIMIT ?1",
        )?;
        let rows = stmt.query_map(params![limit as i64], |row| {
            let panel_str: String = row.get(3)?;
            let side_str: String = row.get(6)?;
            let ts_str: String = row.get(19)?;
            let timestamp = DateTime::parse_from_rfc3339(&ts_str)
                .map(|d| d.with_timezone(&Utc))
                .unwrap_or_else(|_| Utc::now());
            Ok(OrderResult {
                id: row.get(0)?,
                account_id: row.get(1)?,
                account_title: row.get(2)?,
                panel: parse_panel(&panel_str),
                symbol_isin: row.get(4)?,
                symbol_name: row.get(5)?,
                side: if side_str == "sell" {
                    OrderSide::Sell
                } else {
                    OrderSide::Buy
                },
                price: row.get(7)?,
                quantity: row.get(8)?,
                success: row.get::<_, i64>(9)? != 0,
                http_status: row.get::<_, i64>(10)? as u16,
                broker_order_id: row.get(11)?,
                message: row.get(12)?,
                delta_ms: row.get(13)?,
                rtt_ms: row.get::<_, i64>(14)?.max(0) as u64,
                queue_rank: row.get::<_, Option<i64>>(15)?.map(|v| v as u32),
                queue_volume_ahead: row.get(16)?,
                dry_run: row.get::<_, i64>(17)? != 0,
                dispatched_at: row.get(18)?,
                timestamp,
                cancelled: row.get::<_, i64>(20)? != 0,
            })
        })?;
        let mut out = Vec::new();
        for r in rows {
            out.push(r?);
        }
        Ok(out)
    }

    pub fn clear_order_logs(&self) -> Result<(), StorageError> {
        let guard = self.conn.lock().unwrap();
        guard.execute("DELETE FROM order_logs", [])?;
        Ok(())
    }

    pub fn get_settings(&self) -> Result<AppSettings, StorageError> {
        let guard = self.conn.lock().unwrap();
        let val: Option<String> = guard
            .query_row("SELECT v FROM kv_store WHERE k = 'settings'", [], |r| {
                r.get(0)
            })
            .optional()?;
        let mut settings: AppSettings = val
            .and_then(|s| serde_json::from_str(&s).ok())
            .unwrap_or_default();
        // Ensure all 3 dedicated panel warmup configs always exist
        for panel in MofidPanel::ALL {
            if !settings.panel_warmups.iter().any(|w| w.panel == panel) {
                settings.panel_warmups.push(PanelWarmupConfig::default_for(panel));
            }
        }
        Ok(settings)
    }

    pub fn save_settings(&self, settings: &AppSettings) -> Result<(), StorageError> {
        let guard = self.conn.lock().unwrap();
        let s = serde_json::to_string(settings)?;
        guard.execute(
            "INSERT INTO kv_store (k, v) VALUES ('settings', ?1)
             ON CONFLICT(k) DO UPDATE SET v = excluded.v",
            params![s],
        )?;
        Ok(())
    }

    pub fn has_password(&self) -> Result<bool, StorageError> {
        let guard = self.conn.lock().unwrap();
        let val: Option<String> = guard
            .query_row("SELECT v FROM kv_store WHERE k = 'lock_pwd'", [], |r| {
                r.get(0)
            })
            .optional()?;
        Ok(val.is_some_and(|v| !v.is_empty()))
    }

    pub fn set_password(&self, password: &str) -> Result<(), StorageError> {
        let guard = self.conn.lock().unwrap();
        if password.trim().is_empty() {
            guard.execute("DELETE FROM kv_store WHERE k = 'lock_pwd'", [])?;
        } else {
            let hashed = hash_password(password.trim());
            guard.execute(
                "INSERT INTO kv_store (k, v) VALUES ('lock_pwd', ?1)
                 ON CONFLICT(k) DO UPDATE SET v = excluded.v",
                params![hashed],
            )?;
        }
        Ok(())
    }

    pub fn check_password(&self, password: &str) -> Result<bool, StorageError> {
        let guard = self.conn.lock().unwrap();
        let val: Option<String> = guard
            .query_row("SELECT v FROM kv_store WHERE k = 'lock_pwd'", [], |r| {
                r.get(0)
            })
            .optional()?;
        match val {
            Some(stored) => Ok(verify_password(password.trim(), &stored)),
            None => Ok(true),
        }
    }

    pub fn upsert_symbols_cache(&self, list: &[SymbolInfo]) -> Result<usize, StorageError> {
        if list.is_empty() {
            return Ok(0);
        }
        let mut guard = self.conn.lock().unwrap();
        let tx = guard.transaction()?;
        let now = Utc::now().to_rfc3339();
        let mut count = 0usize;
        {
            let mut stmt = tx.prepare(
                "INSERT INTO symbols_cache (
                    isin, ins_code, name, title, low_allowed_price, high_allowed_price,
                    last_price, min_buy_volume, max_buy_volume, state_code, source, updated_at
                 ) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12)
                 ON CONFLICT(isin) DO UPDATE SET
                    ins_code = COALESCE(excluded.ins_code, symbols_cache.ins_code),
                    name = excluded.name,
                    title = CASE WHEN excluded.title != '' THEN excluded.title ELSE symbols_cache.title END,
                    low_allowed_price = CASE WHEN excluded.low_allowed_price > 0 THEN excluded.low_allowed_price ELSE symbols_cache.low_allowed_price END,
                    high_allowed_price = CASE WHEN excluded.high_allowed_price > 0 THEN excluded.high_allowed_price ELSE symbols_cache.high_allowed_price END,
                    last_price = CASE WHEN excluded.last_price > 0 THEN excluded.last_price ELSE symbols_cache.last_price END,
                    min_buy_volume = CASE WHEN excluded.min_buy_volume > 0 THEN excluded.min_buy_volume ELSE symbols_cache.min_buy_volume END,
                    max_buy_volume = CASE WHEN excluded.max_buy_volume > 0 THEN excluded.max_buy_volume ELSE symbols_cache.max_buy_volume END,
                    state_code = excluded.state_code,
                    source = excluded.source,
                    updated_at = excluded.updated_at",
            )?;
            for s in list {
                stmt.execute(params![
                    s.isin,
                    s.ins_code,
                    s.name,
                    s.title,
                    s.low_allowed_price,
                    s.high_allowed_price,
                    s.last_price,
                    s.min_buy_volume,
                    s.max_buy_volume,
                    s.state_code,
                    s.source,
                    &now,
                ])?;
                count += 1;
            }
        }
        tx.commit()?;
        Ok(count)
    }

    pub fn search_symbols_cache(&self, query: &str, limit: usize) -> Result<Vec<SymbolInfo>, StorageError> {
        let guard = self.conn.lock().unwrap();
        let norm = query.replace('ي', "ی").replace('ك', "ک").trim().to_string();
        let pattern = format!("%{norm}%");
        let mut stmt = guard.prepare(
            "SELECT isin, ins_code, name, title, low_allowed_price, high_allowed_price,
                    last_price, min_buy_volume, max_buy_volume, state_code, source
             FROM symbols_cache
             WHERE (?1 = '' OR name LIKE ?2 OR title LIKE ?2 OR isin LIKE ?2)
             ORDER BY CASE WHEN name = ?1 THEN 0 WHEN name LIKE ?3 THEN 1 ELSE 2 END, last_price DESC
             LIMIT ?4",
        )?;
        let prefix = format!("{norm}%");
        let rows = stmt.query_map(params![norm, pattern, prefix, limit as i64], |r| {
            Ok(SymbolInfo {
                isin: r.get(0)?,
                ins_code: r.get(1)?,
                name: r.get(2)?,
                title: r.get(3)?,
                low_allowed_price: r.get(4)?,
                high_allowed_price: r.get(5)?,
                last_price: r.get(6)?,
                min_buy_volume: r.get(7)?,
                max_buy_volume: r.get(8)?,
                state_code: r.get(9)?,
                source: r.get(10)?,
            })
        })?;
        let mut out = Vec::new();
        for item in rows {
            out.push(item?);
        }
        Ok(out)
    }

    pub fn get_symbol_cache(&self, isin: &str) -> Result<Option<SymbolInfo>, StorageError> {
        let guard = self.conn.lock().unwrap();
        guard
            .query_row(
                "SELECT isin, ins_code, name, title, low_allowed_price, high_allowed_price,
                        last_price, min_buy_volume, max_buy_volume, state_code, source
                 FROM symbols_cache WHERE isin = ?1 OR ins_code = ?1 LIMIT 1",
                params![isin],
                |r| {
                    Ok(SymbolInfo {
                        isin: r.get(0)?,
                        ins_code: r.get(1)?,
                        name: r.get(2)?,
                        title: r.get(3)?,
                        low_allowed_price: r.get(4)?,
                        high_allowed_price: r.get(5)?,
                        last_price: r.get(6)?,
                        min_buy_volume: r.get(7)?,
                        max_buy_volume: r.get(8)?,
                        state_code: r.get(9)?,
                        source: r.get(10)?,
                    })
                },
            )
            .optional()
            .map_err(StorageError::from)
    }

    pub fn count_symbols_cache(&self) -> usize {
        let guard = self.conn.lock().unwrap();
        guard
            .query_row("SELECT COUNT(*) FROM symbols_cache", [], |r| r.get::<_, i64>(0))
            .unwrap_or(0) as usize
    }
}

fn parse_panel(s: &str) -> MofidPanel {
    match s {
        "easy_trader" => MofidPanel::EasyTrader,
        "hamrah_plus" => MofidPanel::HamrahPlus,
        _ => MofidPanel::MofidOnline,
    }
}
