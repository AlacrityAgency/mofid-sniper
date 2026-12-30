import { invoke } from "@tauri-apps/api/core";
import { listen, type UnlistenFn } from "@tauri-apps/api/event";
import type {
  Account,
  AppSettings,
  BootstrapState,
  HostRttStatus,
  NtpSyncResult,
  OrderRequest,
  OrderResult,
  SaveAccountPayload,
  ScheduleConfig,
  SymbolInfo,
  WarmupMethod,
} from "./types";

export const isTauri = (): boolean =>
  typeof window !== "undefined" && "__TAURI_INTERNALS__" in window;

export async function getBootstrapState(): Promise<BootstrapState> {
  return invoke<BootstrapState>("get_bootstrap_state");
}

export async function unlockApp(password: string): Promise<boolean> {
  return invoke<boolean>("unlock_app", { password });
}

export async function lockApp(): Promise<void> {
  return invoke("lock_app");
}

export async function setAppPassword(
  newPassword: string,
  enableLock: boolean
): Promise<void> {
  return invoke("set_app_password", { newPassword, enableLock });
}

export async function saveAccount(payload: SaveAccountPayload): Promise<Account[]> {
  return invoke<Account[]>("save_account", { payload });
}

export async function updateAccountToken(
  accountId: string,
  rawToken: string
): Promise<Account[]> {
  return invoke<Account[]>("update_account_token", { accountId, rawToken });
}

export async function setAccountDailyQueue(
  accountId: string,
  activeToday: boolean,
  activeTomorrow: boolean
): Promise<Account[]> {
  return invoke<Account[]>("set_account_daily_queue", {
    accountId,
    activeToday,
    activeTomorrow,
  });
}

export async function rolloverTomorrowQueue(): Promise<Account[]> {
  return invoke<Account[]>("rollover_tomorrow_queue");
}

export async function deleteAccount(accountId: string): Promise<Account[]> {
  return invoke<Account[]>("delete_account", { accountId });
}

export async function seedDemoAccounts(): Promise<Account[]> {
  return invoke<Account[]>("seed_demo_accounts");
}

export async function searchSymbols(query: string): Promise<SymbolInfo[]> {
  return invoke<SymbolInfo[]>("search_symbols", { query });
}

export async function getSymbolInfo(isin: string): Promise<SymbolInfo | null> {
  return invoke<SymbolInfo | null>("get_symbol_info", { isin });
}

export async function syncNtp(server?: string): Promise<NtpSyncResult> {
  return invoke<NtpSyncResult>("sync_ntp", { server: server ?? null });
}

export async function probeHostsRtt(
  method?: WarmupMethod,
  timeoutMs?: number
): Promise<HostRttStatus[]> {
  return invoke<HostRttStatus[]>("probe_hosts_rtt", {
    method: method ?? null,
    timeoutMs: timeoutMs ?? null,
  });
}

export async function fireNow(
  order: OrderRequest,
  dryRun: boolean,
  staggerMs: number
): Promise<OrderResult[]> {
  return invoke<OrderResult[]>("fire_now", { order, dryRun, staggerMs });
}

export async function startSchedule(
  order: OrderRequest,
  config: ScheduleConfig
): Promise<void> {
  return invoke("start_schedule", { order, config });
}

export async function stopSchedule(): Promise<void> {
  return invoke("stop_schedule");
}

export async function cancelOrder(logId: string): Promise<string> {
  return invoke<string>("cancel_order", { logId });
}

export async function cancelAllOrders(): Promise<number> {
  return invoke<number>("cancel_all_orders");
}

export async function refreshQueueRanks(): Promise<OrderResult[]> {
  return invoke<OrderResult[]>("refresh_queue_ranks");
}

export async function listOrderLogs(): Promise<OrderResult[]> {
  return invoke<OrderResult[]>("list_order_logs");
}

export async function clearOrderLogs(): Promise<void> {
  return invoke("clear_order_logs");
}

export async function saveSettings(settings: AppSettings): Promise<AppSettings> {
  return invoke<AppSettings>("save_settings", { settings });
}

export async function subscribeEvents(handlers: {
  onOrderLog: (log: OrderResult) => void;
  onHostRtt: (hosts: HostRttStatus[]) => void;
  onScheduleEvent: (ev: Record<string, unknown>) => void;
}): Promise<UnlistenFn[]> {
  if (!isTauri()) return [];
  const u1 = await listen<OrderResult>("order-log", (e) => handlers.onOrderLog(e.payload));
  const u2 = await listen<HostRttStatus[]>("host-rtt", (e) => handlers.onHostRtt(e.payload));
  const u3 = await listen<Record<string, unknown>>("schedule-event", (e) =>
    handlers.onScheduleEvent(e.payload)
  );
  return [u1, u2, u3];
}
