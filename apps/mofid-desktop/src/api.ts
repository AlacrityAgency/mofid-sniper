import type {
  Account,
  AccountOrderOverride,
  AppSettings,
  BootstrapState,
  DispatchOrder,
  LoginOutcome,
  MofidPanel,
  NtpSyncResult,
  OrderRequest,
  OrderResult,
  PanelWarmupConfig,
  SaveAccountPayload,
  ScheduleConfig,
  SymbolInfo,
  WarmupStats,
} from "./types";

async function req<T>(url: string, init?: RequestInit): Promise<T> {
  const resp = await fetch(url, {
    headers: { "Content-Type": "application/json" },
    ...init,
  });
  if (!resp.ok) {
    const text = await resp.text();
    try {
      const parsed = JSON.parse(text);
      throw new Error(parsed.error || `HTTP ${resp.status}`);
    } catch {
      throw new Error(text || `HTTP ${resp.status}`);
    }
  }
  const ct = resp.headers.get("content-type") || "";
  if (ct.includes("application/json")) {
    return (await resp.json()) as T;
  }
  return undefined as T;
}

export const getBootstrapState = () => req<BootstrapState>("/api/bootstrap");
export const unlockApp = (password: string) =>
  req<boolean>("/api/unlock", { method: "POST", body: JSON.stringify({ password }) });
export const lockApp = () => req<void>("/api/lock", { method: "POST" });
export const setAppPassword = (newPassword: string, enableLock: boolean) =>
  req<void>("/api/password", {
    method: "POST",
    body: JSON.stringify({ new_password: newPassword, enable_lock: enableLock }),
  });

export const listAccounts = () => req<Account[]>("/api/accounts");
export const saveAccount = (payload: SaveAccountPayload) =>
  req<Account[]>("/api/accounts", { method: "POST", body: JSON.stringify(payload) });
export const updateAccountToken = (accountId: string, rawToken: string) =>
  req<Account[]>(`/api/accounts/${encodeURIComponent(accountId)}/token`, {
    method: "POST",
    body: JSON.stringify({ raw_token: rawToken }),
  });
export const loginAccount = (accountId: string, dryRun: boolean, captchaCode?: string) =>
  req<LoginOutcome>(`/api/accounts/${encodeURIComponent(accountId)}/login`, {
    method: "POST",
    body: JSON.stringify({ dry_run: dryRun, captcha_code: captchaCode ?? null }),
  });
export const loginAllAccounts = (dryRun: boolean) =>
  req<{ succeeded: number; failed: number; captcha_needed: number; accounts: Account[] }>(
    "/api/accounts/login-all",
    { method: "POST", body: JSON.stringify({ dry_run: dryRun }) }
  );
export const setAccountDailyQueue = (
  accountId: string,
  activeToday: boolean,
  activeTomorrow: boolean
) =>
  req<Account[]>(`/api/accounts/${encodeURIComponent(accountId)}/queue`, {
    method: "POST",
    body: JSON.stringify({ active_today: activeToday, active_tomorrow: activeTomorrow }),
  });
export const setAccountOverride = (
  accountId: string,
  orderOverride: AccountOrderOverride | null
) =>
  req<Account[]>(`/api/accounts/${encodeURIComponent(accountId)}/override`, {
    method: "POST",
    body: JSON.stringify({ order_override: orderOverride }),
  });
export const rolloverTomorrowQueue = () =>
  req<Account[]>("/api/accounts/rollover", { method: "POST" });
export const deleteAccount = (accountId: string) =>
  req<Account[]>(`/api/accounts/${encodeURIComponent(accountId)}`, { method: "DELETE" });
export const seedDemoAccounts = () =>
  req<Account[]>("/api/accounts/seed-demo", { method: "POST" });

export const searchSymbols = (query: string) =>
  req<SymbolInfo[]>(`/api/symbols/search?q=${encodeURIComponent(query)}`);
export const getSymbolInfo = (isin: string) =>
  req<SymbolInfo | null>(`/api/symbols/${encodeURIComponent(isin)}`);
export const syncSymbols = () =>
  req<{ synced: number; total_cached: number }>("/api/symbols/sync", { method: "POST" });

export const syncNtp = (server?: string) =>
  req<NtpSyncResult>("/api/ntp/sync", {
    method: "POST",
    body: JSON.stringify({ server: server ?? null }),
  });

export const runWarmup = (
  dryRun: boolean,
  panel?: MofidPanel,
  config?: PanelWarmupConfig
) =>
  req<WarmupStats[]>("/api/warmup/run", {
    method: "POST",
    body: JSON.stringify({ dry_run: dryRun, panel: panel ?? null, config: config ?? null }),
  });

export const fireNow = (
  order: OrderRequest,
  dryRun: boolean,
  dispatchOrder: DispatchOrder,
  staggerMs: number
) =>
  req<OrderResult[]>("/api/fire-now", {
    method: "POST",
    body: JSON.stringify({
      order,
      dry_run: dryRun,
      dispatch_order: dispatchOrder,
      stagger_ms: staggerMs,
    }),
  });

export const startSchedule = (order: OrderRequest, config: ScheduleConfig) =>
  req<void>("/api/schedule/start", {
    method: "POST",
    body: JSON.stringify({ order, config }),
  });

export const stopSchedule = () => req<void>("/api/schedule/stop", { method: "POST" });

export const cancelOrder = (logId: string) =>
  req<string>(`/api/logs/${encodeURIComponent(logId)}/cancel`, { method: "POST" });
export const cancelAllOrders = () =>
  req<number>("/api/logs/cancel-all", { method: "POST" });
export const refreshQueueRanks = () =>
  req<OrderResult[]>("/api/logs/refresh-ranks", { method: "POST" });
export const listOrderLogs = () => req<OrderResult[]>("/api/logs");
export const clearOrderLogs = () => req<void>("/api/logs", { method: "DELETE" });
export const saveSettings = (settings: AppSettings) =>
  req<AppSettings>("/api/settings", { method: "POST", body: JSON.stringify(settings) });

export function subscribeEvents(handlers: {
  onOrderLog: (log: OrderResult) => void;
  onWarmupStats: (stats: WarmupStats[]) => void;
  onScheduleEvent: (ev: Record<string, unknown>) => void;
}): () => void {
  const es = new EventSource("/api/events");
  es.onmessage = (e) => {
    try {
      const msg = JSON.parse(e.data);
      if (msg.event === "order-log") handlers.onOrderLog(msg.data);
      else if (msg.event === "warmup-stats") handlers.onWarmupStats(msg.data);
      else if (msg.event === "schedule-event") handlers.onScheduleEvent(msg.data);
    } catch {
      // ignore parse error
    }
  };
  return () => es.close();
}
