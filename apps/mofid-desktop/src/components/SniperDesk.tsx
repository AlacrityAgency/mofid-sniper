import React, { useEffect, useState } from "react";
import {
  Crosshair,
  Flame,
  Play,
  Search,
  Square,
  Zap,
  ArrowUpRight,
  ArrowDownRight,
  Clock,
} from "lucide-react";
import * as api from "../api";
import {
  PANEL_META,
  type Account,
  type AppSettings,
  type OrderRequest,
  type OrderSide,
  type ScheduleConfig,
  type SymbolInfo,
} from "../types";

interface Props {
  accounts: Account[];
  settings: AppSettings;
  dryRun: boolean;
  armed: boolean;
  ntpOffsetMs: number;
  onFireNow: (order: OrderRequest, staggerMs: number) => Promise<void>;
  onStartSchedule: (order: OrderRequest, config: ScheduleConfig) => Promise<void>;
  onStopSchedule: () => Promise<void>;
  onWarmupNow: () => Promise<void>;
  busy: boolean;
}

function formatNum(n: number): string {
  return new Intl.NumberFormat("fa-IR").format(Math.round(n));
}

function futureTimeString(secondsAhead: number, offsetMs: number): string {
  const d = new Date(Date.now() + offsetMs + secondsAhead * 1000);
  const hh = String(d.getHours()).padStart(2, "0");
  const mm = String(d.getMinutes()).padStart(2, "0");
  const ss = String(d.getSeconds()).padStart(2, "0");
  const ms = String(d.getMilliseconds()).padStart(3, "0");
  return `${hh}:${mm}:${ss}.${ms}`;
}

export const SniperDesk: React.FC<Props> = ({
  accounts,
  settings,
  dryRun,
  armed,
  ntpOffsetMs,
  onFireNow,
  onStartSchedule,
  onStopSchedule,
  onWarmupNow,
  busy,
}) => {
  const [query, setQuery] = useState("فولاد");
  const [results, setResults] = useState<SymbolInfo[]>([]);
  const [dropdownOpen, setDropdownOpen] = useState(false);
  const [selectedSymbol, setSelectedSymbol] = useState<SymbolInfo>({
    isin: "IRO1FOLD0001",
    name: "فولاد",
    title: "فولاد مبارکه اصفهان",
    low_allowed_price: 4820,
    high_allowed_price: 5120,
    last_price: 4970,
    min_buy_volume: 1,
    max_buy_volume: 200000,
    state_code: "مجاز",
    source: "catalog",
  });

  const [side, setSide] = useState<OrderSide>("buy");
  const [price, setPrice] = useState<number>(5120);
  const [quantity, setQuantity] = useState<number>(10000);
  const [targetTime, setTargetTime] = useState<string>("08:44:59.950");
  const [rttComp, setRttComp] = useState<number>(0);
  const [burstCount, setBurstCount] = useState<number>(1);
  const [burstInterval, setBurstInterval] = useState<number>(60);
  const [staggerMs, setStaggerMs] = useState<number>(0);

  useEffect(() => {
    let active = true;
    const timer = setTimeout(async () => {
      try {
        const list = await api.searchSymbols(query);
        if (active) setResults(list);
      } catch {
        // Ignore transient search error
      }
    }, 180);
    return () => {
      active = false;
      clearTimeout(timer);
    };
  }, [query]);

  const handleSelectSymbol = async (sym: SymbolInfo) => {
    setSelectedSymbol(sym);
    setQuery(sym.name);
    setDropdownOpen(false);
    const preferred = side === "buy" ? sym.high_allowed_price : sym.low_allowed_price;
    if (preferred > 0) setPrice(preferred);
    try {
      const full = await api.getSymbolInfo(sym.isin);
      if (full) {
        setSelectedSymbol(full);
        const p = side === "buy" ? full.high_allowed_price : full.low_allowed_price;
        if (p > 0) setPrice(p);
      }
    } catch {
      // keep initial
    }
  };

  const activeToday = accounts.filter((a) => a.active_today);
  const byPanel = {
    easy_trader: activeToday.filter((a) => a.panel === "easy_trader").length,
    mofid_online: activeToday.filter((a) => a.panel === "mofid_online").length,
    hamrah_plus: activeToday.filter((a) => a.panel === "hamrah_plus").length,
  };
  const customOverrideCount = activeToday.filter((a) => a.order_override).length;

  const totalValue = price * quantity;

  const currentOrder: OrderRequest = {
    symbol_isin: selectedSymbol.isin,
    symbol_name: selectedSymbol.name,
    side,
    price,
    quantity,
    validity: "day",
  };

  const handleArm = async () => {
    await onStartSchedule(currentOrder, {
      target_time: targetTime,
      dry_run: dryRun,
      rtt_compensation_ms: rttComp,
      burst_count: burstCount,
      burst_interval_ms: burstInterval,
      stagger_ms: staggerMs,
      warmup: settings.warmup,
    });
  };

  return (
    <div className="grid grid-cols-1 lg:grid-cols-12 gap-5 pb-4">
      {/* Main Order Ticket */}
      <section className="lg:col-span-7 glass-panel rounded-3xl p-6 flex flex-col gap-5">
        <div className="flex items-center justify-between gap-3">
          <div>
            <h2 className="text-lg font-bold tracking-tight">میز ارسال سفارش</h2>
            <p className="text-xs text-[var(--text-muted)] mt-0.5">
              تنظیم نماد، قیمت، حجم و ارسال هم‌زمان روی ۳ پنل کارگزاری مفید
            </p>
          </div>
          <div className="segmented-track" role="tablist" aria-label="جهت سفارش">
            <button
              type="button"
              role="tab"
              aria-selected={side === "buy"}
              onClick={() => {
                setSide("buy");
                if (selectedSymbol.high_allowed_price > 0) {
                  setPrice(selectedSymbol.high_allowed_price);
                }
              }}
              className={`segmented-item flex items-center gap-1.5 ${
                side === "buy"
                  ? "active !text-[var(--accent-emerald)]"
                  : ""
              }`}
            >
              <ArrowUpRight className="w-4 h-4" />
              خرید
            </button>
            <button
              type="button"
              role="tab"
              aria-selected={side === "sell"}
              onClick={() => {
                setSide("sell");
                if (selectedSymbol.low_allowed_price > 0) {
                  setPrice(selectedSymbol.low_allowed_price);
                }
              }}
              className={`segmented-item flex items-center gap-1.5 ${
                side === "sell"
                  ? "active !text-[var(--accent-rose)]"
                  : ""
              }`}
            >
              <ArrowDownRight className="w-4 h-4" />
              فروش
            </button>
          </div>
        </div>

        {/* Symbol Search */}
        <div className="relative">
          <label htmlFor="symbol-search" className="block text-xs font-medium text-[var(--text-secondary)] mb-1.5">
            جستجوی نماد (نام یا کد ISIN)
          </label>
          <div className="relative">
            <Search className="w-4 h-4 text-[var(--text-muted)] absolute right-3.5 top-1/2 -translate-y-1/2 pointer-events-none" />
            <input
              id="symbol-search"
              type="text"
              value={query}
              onFocus={() => setDropdownOpen(true)}
              onBlur={() => setTimeout(() => setDropdownOpen(false), 180)}
              onChange={(e) => {
                setQuery(e.target.value);
                setDropdownOpen(true);
              }}
              placeholder="مثلاً: فولاد، فملی، خودرو..."
              className="glass-input w-full !pr-10"
            />
          </div>

          {dropdownOpen && results.length > 0 && (
            <div className="absolute z-30 mt-2 w-full glass-strong rounded-2xl p-1.5 max-h-60 overflow-y-auto">
              {results.map((sym) => (
                <button
                  key={sym.isin}
                  type="button"
                  onMouseDown={() => handleSelectSymbol(sym)}
                  className="w-full text-right px-3 py-2 rounded-xl hover:bg-[var(--glass-bg-subtle)] flex items-center justify-between gap-2 transition"
                >
                  <div>
                    <span className="font-bold text-sm">{sym.name}</span>
                    <span className="text-xs text-[var(--text-muted)] mr-2">{sym.title}</span>
                  </div>
                  <span className="text-xs tabular text-[var(--text-muted)]">{sym.isin}</span>
                </button>
              ))}
            </div>
          )}

          {/* Selected Symbol Quick Limits */}
          <div className="mt-3 grid grid-cols-3 gap-2.5">
            <button
              type="button"
              onClick={() => setPrice(selectedSymbol.low_allowed_price)}
              className="glass-tile rounded-2xl px-3 py-2 text-right hover:border-[var(--accent-rose)]"
            >
              <div className="text-[11px] text-[var(--text-muted)]">کف مجاز (کلیک)</div>
              <div className="text-sm font-bold tabular text-[var(--accent-rose)] mt-0.5">
                {formatNum(selectedSymbol.low_allowed_price)}
              </div>
            </button>
            <div className="glass-tile rounded-2xl px-3 py-2 text-right">
              <div className="text-[11px] text-[var(--text-muted)]">آخرین قیمت · وضعیت</div>
              <div className="text-sm font-bold mt-0.5 flex items-center justify-between">
                <span className="tabular">{formatNum(selectedSymbol.last_price)}</span>
                <span className="text-[11px] font-medium px-2 py-0.5 rounded-full bg-[var(--accent-emerald-soft)] text-[var(--accent-emerald)]">
                  {selectedSymbol.state_code}
                </span>
              </div>
            </div>
            <button
              type="button"
              onClick={() => setPrice(selectedSymbol.high_allowed_price)}
              className="glass-tile rounded-2xl px-3 py-2 text-right hover:border-[var(--accent-emerald)]"
            >
              <div className="text-[11px] text-[var(--text-muted)]">سقف مجاز (کلیک)</div>
              <div className="text-sm font-bold tabular text-[var(--accent-emerald)] mt-0.5">
                {formatNum(selectedSymbol.high_allowed_price)}
              </div>
            </button>
          </div>
        </div>

        {/* Price & Volume */}
        <div className="grid grid-cols-1 sm:grid-cols-2 gap-4">
          <div>
            <label htmlFor="order-price" className="block text-xs font-medium text-[var(--text-secondary)] mb-1.5">
              قیمت سفارش (ریال)
            </label>
            <input
              id="order-price"
              type="number"
              min={1}
              value={price}
              onChange={(e) => setPrice(Math.max(0, Number(e.target.value)))}
              className="glass-input w-full tabular font-semibold"
            />
          </div>
          <div>
            <label htmlFor="order-qty" className="block text-xs font-medium text-[var(--text-secondary)] mb-1.5">
              تعداد سهم (حداکثر: {formatNum(selectedSymbol.max_buy_volume)})
            </label>
            <input
              id="order-qty"
              type="number"
              min={1}
              value={quantity}
              onChange={(e) => setQuantity(Math.max(0, Number(e.target.value)))}
              className="glass-input w-full tabular font-semibold"
            />
          </div>
        </div>

        {/* Quick Value Presets */}
        <div className="flex flex-wrap items-center justify-between gap-2 glass-tile rounded-2xl px-4 py-3">
          <div>
            <span className="text-xs text-[var(--text-muted)]">ارزش کل سفارش:</span>
            <span className="font-bold text-sm mr-2 tabular">
              {formatNum(totalValue)} ریال
            </span>
          </div>
          <div className="flex items-center gap-1.5">
            {[
              { label: "۱۰ میلیون", val: 100_000_000 },
              { label: "۵۰ میلیون", val: 500_000_000 },
              { label: "۱۰۰ میلیون", val: 1_000_000_000 },
            ].map((p) => (
              <button
                key={p.label}
                type="button"
                onClick={() => {
                  if (price > 0) setQuantity(Math.max(1, Math.floor(p.val / price)));
                }}
                className="text-xs px-2.5 py-1 rounded-lg bg-[var(--glass-bg-subtle)] border border-[var(--glass-border)] hover:border-[var(--accent-emerald)] transition"
              >
                {p.label}
              </button>
            ))}
          </div>
        </div>

        {/* Active Accounts Distribution */}
        <div className="glass-tile rounded-2xl p-4">
          <div className="flex items-center justify-between mb-2.5">
            <span className="text-xs font-semibold text-[var(--text-secondary)]">
              اکانت‌های آماده شلیک امروز ({formatNum(activeToday.length)} اکانت)
            </span>
            {customOverrideCount > 0 && (
              <span className="text-[11px] px-2.5 py-0.5 rounded-full bg-[var(--accent-sky-soft)] text-[var(--accent-sky)]">
                {formatNum(customOverrideCount)} اکانت با نماد اختصاصی
              </span>
            )}
          </div>
          <div className="grid grid-cols-3 gap-2">
            {(["easy_trader", "mofid_online", "hamrah_plus"] as const).map((p) => (
              <div
                key={p}
                className="rounded-xl px-3 py-2 bg-[var(--glass-bg-subtle)] border border-[var(--glass-border)] flex items-center justify-between"
              >
                <span className="text-xs text-[var(--text-secondary)]">{PANEL_META[p].label}</span>
                <span className={`text-xs font-bold px-2 py-0.5 rounded-full tabular ${PANEL_META[p].badgeClass}`}>
                  {formatNum(byPanel[p])}
                </span>
              </div>
            ))}
          </div>
        </div>
      </section>

      {/* Precision Scheduler & Trigger Column */}
      <section className="lg:col-span-5 glass-panel rounded-3xl p-6 flex flex-col justify-between gap-5">
        <div className="flex flex-col gap-4">
          <div className="flex items-center justify-between">
            <div>
              <h2 className="text-lg font-bold tracking-tight flex items-center gap-2">
                <Clock className="w-5 h-5 text-[var(--accent-emerald)]" />
                زمان‌بند میلی‌ثانیه‌ای
              </h2>
              <p className="text-xs text-[var(--text-muted)] mt-0.5">
                دقت تایمر ۱ms ویندوز + همگام‌سازی NTP + جبران تاخیر
              </p>
            </div>
            <span
              className={`text-xs font-bold px-3 py-1 rounded-full ${
                dryRun
                  ? "bg-[var(--accent-amber-soft)] text-[var(--accent-amber)]"
                  : "bg-[var(--accent-emerald-soft)] text-[var(--accent-emerald)]"
              }`}
            >
              {dryRun ? "حالت شبیه‌ساز" : "حالت زنده"}
            </span>
          </div>

          <div>
            <div className="flex items-center justify-between mb-1.5">
              <label htmlFor="target-time" className="text-xs font-medium text-[var(--text-secondary)]">
                زمان هدف دقیق (HH:MM:SS.mmm)
              </label>
              <div className="flex gap-1.5">
                <button
                  type="button"
                  onClick={() => setTargetTime("08:44:59.950")}
                  className="text-[11px] px-2 py-0.5 rounded-md bg-[var(--glass-bg-subtle)] border border-[var(--glass-border)] hover:border-[var(--accent-emerald)]"
                >
                  سرخطی ۰۸:۴۵
                </button>
                <button
                  type="button"
                  onClick={() => setTargetTime(futureTimeString(5, ntpOffsetMs))}
                  className="text-[11px] px-2 py-0.5 rounded-md bg-[var(--glass-bg-subtle)] border border-[var(--glass-border)] hover:border-[var(--accent-sky)]"
                >
                  +۵ ثانیه (تست)
                </button>
              </div>
            </div>
            <input
              id="target-time"
              type="text"
              value={targetTime}
              onChange={(e) => setTargetTime(e.target.value)}
              className="glass-input w-full tabular text-center text-xl font-bold tracking-wider py-3"
              placeholder="08:44:59.950"
            />
          </div>

          <div className="grid grid-cols-2 gap-3">
            <div>
              <label htmlFor="rtt-comp" className="block text-xs font-medium text-[var(--text-secondary)] mb-1">
                جبران RTT (میلی‌ثانیه)
              </label>
              <input
                id="rtt-comp"
                type="number"
                min={0}
                max={500}
                value={rttComp}
                onChange={(e) => setRttComp(Math.max(0, Number(e.target.value)))}
                className="glass-input w-full tabular"
              />
            </div>
            <div>
              <label htmlFor="stagger-ms" className="block text-xs font-medium text-[var(--text-secondary)] mb-1">
                فاصله بین اکانت‌ها (ms)
              </label>
              <input
                id="stagger-ms"
                type="number"
                min={0}
                max={200}
                value={staggerMs}
                onChange={(e) => setStaggerMs(Math.max(0, Number(e.target.value)))}
                className="glass-input w-full tabular"
              />
            </div>
            <div>
              <label htmlFor="burst-count" className="block text-xs font-medium text-[var(--text-secondary)] mb-1">
                تعداد موج ارسال
              </label>
              <input
                id="burst-count"
                type="number"
                min={1}
                max={20}
                value={burstCount}
                onChange={(e) => setBurstCount(Math.max(1, Math.min(20, Number(e.target.value))))}
                className="glass-input w-full tabular"
              />
            </div>
            <div>
              <label htmlFor="burst-int" className="block text-xs font-medium text-[var(--text-secondary)] mb-1">
                فاصله موج‌ها (ms)
              </label>
              <input
                id="burst-int"
                type="number"
                min={10}
                max={2000}
                value={burstInterval}
                onChange={(e) => setBurstInterval(Math.max(10, Number(e.target.value)))}
                className="glass-input w-full tabular"
              />
            </div>
          </div>

          {/* Non-Order Warmup Quick Bar */}
          <div className="glass-tile rounded-2xl p-3.5 flex items-center justify-between gap-2">
            <div>
              <div className="text-xs font-semibold flex items-center gap-1.5">
                <Flame className="w-4 h-4 text-[var(--accent-amber)]" />
                گرم‌کن غیرسفارشی ({settings.warmup.method})
              </div>
              <div className="text-[11px] text-[var(--text-muted)] mt-0.5">
                {settings.warmup.enabled
                  ? `خودکار ${formatNum(settings.warmup.before_ms)}ms قبل از شلیک`
                  : "غیرفعال (قابل تنظیم در بخش شبکه)"}
              </div>
            </div>
            <button
              type="button"
              disabled={busy}
              onClick={onWarmupNow}
              className="px-3 py-1.5 rounded-xl text-xs font-semibold bg-[var(--accent-amber-soft)] text-[var(--accent-amber)] hover:brightness-110 transition"
            >
              گرم‌کردن دستی
            </button>
          </div>
        </div>

        {/* Action Triggers */}
        <div className="flex flex-col gap-2.5 pt-2">
          {!armed ? (
            <button
              type="button"
              disabled={busy || activeToday.length === 0}
              onClick={handleArm}
              className="w-full py-3.5 px-5 rounded-2xl font-bold text-sm text-white bg-gradient-to-l from-emerald-500 to-teal-500 shadow-lg shadow-emerald-500/20 hover:brightness-105 active:scale-[0.99] transition flex items-center justify-center gap-2"
            >
              <Crosshair className="w-4 h-4" />
              آماده‌باش زمان‌بندی‌شده ({formatNum(activeToday.length)} اکانت)
            </button>
          ) : (
            <button
              type="button"
              onClick={onStopSchedule}
              className="w-full py-3.5 px-5 rounded-2xl font-bold text-sm text-white bg-gradient-to-l from-rose-500 to-red-600 shadow-lg shadow-rose-500/25 hover:brightness-105 active:scale-[0.99] transition flex items-center justify-center gap-2"
            >
              <Square className="w-4 h-4 fill-current" />
              توقف اضطراری زمان‌بند
            </button>
          )}

          <button
            type="button"
            disabled={busy || activeToday.length === 0}
            onClick={() => onFireNow(currentOrder, staggerMs)}
            className="w-full py-3 px-4 rounded-2xl font-semibold text-sm glass-tile hover:border-[var(--accent-emerald)] transition flex items-center justify-center gap-2"
          >
            {dryRun ? <Play className="w-4 h-4 text-[var(--accent-amber)]" /> : <Zap className="w-4 h-4 text-[var(--accent-emerald)]" />}
            {dryRun ? "اجرای شبیه‌سازی فوری (Dry-Run)" : "شلیک فوری روی تمام اکانت‌های فعال"}
          </button>
        </div>
      </section>
    </div>
  );
};
