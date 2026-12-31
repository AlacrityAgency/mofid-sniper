export type MofidPanel = "easy_trader" | "mofid_online" | "hamrah_plus";
export type OrderSide = "buy" | "sell";
export type OrderValidity = "day" | "good_till_cancel" | "fill_and_kill";
export type TokenHealth = "missing" | "valid" | "expiring_soon" | "expired";
export type WarmupMethod = "OPTIONS" | "HEAD" | "GET";
export type DispatchOrder = "priority" | "randomize";

export interface AccountOrderOverride {
  symbol_isin: string;
  symbol_name: string;
  side: OrderSide;
  price: number;
  quantity: number;
}

export interface Account {
  id: string;
  title: string;
  owner_group: string;
  panel: MofidPanel;
  username: string;
  has_password: boolean;
  priority: number;
  active_today: boolean;
  active_tomorrow: boolean;
  has_token: boolean;
  token_updated_at: string | null;
  token_remaining_secs: number;
  token_health: TokenHealth;
  buying_power: number;
  order_override: AccountOrderOverride | null;
  created_at: string;
}

export type LoginOutcome =
  | { status: "authenticated"; token: string; cookie_header: string | null; message: string }
  | { status: "captcha_required"; captcha_image_base64: string; message: string }
  | { status: "failed"; message: string };

export interface OrderRequest {
  symbol_isin: string;
  symbol_name: string;
  side: OrderSide;
  price: number;
  quantity: number;
  validity: OrderValidity;
}

export interface SymbolInfo {
  isin: string;
  name: string;
  title: string;
  low_allowed_price: number;
  high_allowed_price: number;
  last_price: number;
  min_buy_volume: number;
  max_buy_volume: number;
  state_code: string;
  source: string;
}

export interface PanelWarmupConfig {
  panel: MofidPanel;
  enabled: boolean;
  method: WarmupMethod;
  endpoint_path: string;
  use_auth_token: boolean;
  before_ms: number;
  timeout_ms: number;
  concurrent_probes: number;
}

export interface WarmupStats {
  panel: MofidPanel;
  label_fa: string;
  endpoint: string;
  method: WarmupMethod;
  total_requests: number;
  succeeded: number;
  response_rate_pct: number;
  last_rtt_ms: number | null;
  avg_rtt_ms: number | null;
  min_rtt_ms: number | null;
  last_http_status: number | null;
  reachable: boolean;
  checked_at: string;
  detail: string;
}

export interface ScheduleConfig {
  start_time: string;
  end_time: string;
  dry_run: boolean;
  rtt_compensation_ms: number;
  burst_enabled: boolean;
  burst_interval_ms: number;
  max_waves: number;
  dispatch_order: DispatchOrder;
  stagger_ms: number;
  warmup_before_fire: boolean;
}

export interface OrderResult {
  id: string;
  account_id: string;
  account_title: string;
  panel: MofidPanel;
  symbol_isin: string;
  symbol_name: string;
  side: OrderSide;
  price: number;
  quantity: number;
  success: boolean;
  http_status: number;
  broker_order_id: string | null;
  message: string;
  delta_ms: number;
  rtt_ms: number;
  queue_rank: number | null;
  queue_volume_ahead: number | null;
  dry_run: boolean;
  dispatched_at: string;
  timestamp: string;
  cancelled: boolean;
}

export interface NtpSyncResult {
  server: string;
  offset_ms: number;
  rtt_ms: number;
  synced: boolean;
  synced_at: string;
  detail: string;
}

export interface AppSettings {
  ntp_server: string;
  hamrah_order_from: string;
  default_dry_run: boolean;
  lock_enabled: boolean;
  panel_warmups: PanelWarmupConfig[];
}

export interface BootstrapState {
  locked: boolean;
  has_password: boolean;
  armed: boolean;
  accounts: Account[];
  settings: AppSettings;
  ntp_status: NtpSyncResult | null;
  warmup_stats: WarmupStats[];
  logs: OrderResult[];
}

export interface SaveAccountPayload {
  id?: string | null;
  title: string;
  owner_group: string;
  panel: MofidPanel;
  username: string;
  raw_password?: string | null;
  priority: number;
  active_today: boolean;
  active_tomorrow: boolean;
  buying_power: number;
  raw_token?: string | null;
  order_override?: AccountOrderOverride | null;
}

export const PANEL_META: Record<
  MofidPanel,
  { label: string; host: string; badgeClass: string }
> = {
  easy_trader: {
    label: "ایزی‌تریدر",
    host: "Orbis",
    badgeClass: "bg-[var(--accent-sky-soft)] text-[var(--accent-sky)]",
  },
  mofid_online: {
    label: "مفید آنلاین",
    host: "Titan · ApiGW",
    badgeClass: "bg-[var(--accent-emerald-soft)] text-[var(--accent-emerald)]",
  },
  hamrah_plus: {
    label: "همراه پلاس",
    host: "Atlas · ApiGW",
    badgeClass: "bg-[var(--accent-amber-soft)] text-[var(--accent-amber)]",
  },
};
