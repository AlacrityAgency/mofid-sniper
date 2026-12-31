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
  Shuffle,
  ListOrdered,
  Save,
  RotateCcw,
} from "lucide-react";
import * as api from "../api";
import {
  PANEL_META,
  type Account,
  type AccountOrderOverride,
  type DispatchOrder,
  type OrderRequest,
  type OrderSide,
  type ScheduleConfig,
  type SymbolInfo,
} from "../types";

interface Props {
  accounts: Account[];
  dryRun: boolean;
  armed: boolean;
  ntpOffsetMs: number;
  onFireNow: (order: OrderRequest, dispatchOrder: DispatchOrder, staggerMs: number) => Promise<void>;
  onStartSchedule: (order: OrderRequest, config: ScheduleConfig) => Promise<void>;
  onStopSchedule: () => Promise<void>;
  onWarmupAll: () => Promise<void>;
  onSaveAccountOverride: (accountId: string, ov: AccountOrderOverride | null) => Promise<void>;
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
  dryRun,
  armed,
  ntpOffsetMs,
  onFireNow,
  onStartSchedule,
  onStopSchedule,
  onWarmupAll,
  onSaveAccountOverride,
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

  // Start / End time & Async Fire-and-Forget Burst controls
  const [startTime, setStartTime] = useState<string>("08:44:59.950");
  const [endTime, setEndTime] = useState<string>("08:45:03.000");
  const [burstEnabled, setBurstEnabled] = useState<boolean>(true);
  const [burstInterval, setBurstInterval] = useState<number>(100);
  const [maxWaves, setMaxWaves] = useState<number>(20);
  const [rttComp, setRttComp] = useState<number>(0);
  const [staggerMs, setStaggerMs] = useState<number>(0);
  const [dispatchOrder, setDispatchOrder] = useState<DispatchOrder>("priority");
  const [warmupBeforeFire, setWarmupBeforeFire] = useState<boolean>(true);

  // Inline per-account order editor drafts
  const [drafts, setDrafts] = useState<Record<string, AccountOrderOverride>>({});

  useEffect(() => {
    let active = true;
    const timer = setTimeout(async () => {
      try {
        const list = await api.searchSymbols(query);
        if (active) setResults(list);
      } catch {
        // ignore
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
  const currentOrder: OrderRequest = {
    symbol_isin: selectedSymbol.isin,
    symbol_name: selectedSymbol.name,
    side,
    price,
    quantity,
    validity: "day",
  };

  const getRowDraft = (acc: Account): AccountOrderOverride => {
    if (drafts[acc.id]) return drafts[acc.id];
    if (acc.order_override) return acc.order_override;
    return {
      symbol_isin: selectedSymbol.isin,
      symbol_name: selectedSymbol.name,
      side,
      price,
      quantity,
    };
  };

  const updateRowDraft = (acc: Account, patch: Partial<AccountOrderOverride>) => {
    const cur = getRowDraft(acc);
    setDrafts((prev) => ({ ...prev, [acc.id]: { ...cur, ...patch } }));
  };

  const handleArm = async () => {
    await onStartSchedule(currentOrder, {
      start_time: startTime,
      end_time: endTime,
      dry_run: dryRun,
      rtt_compensation_ms: rttComp,
      burst_enabled: burstEnabled,
      burst_interval_ms: burstInterval,
      max_waves: maxWaves,
      dispatch_order: dispatchOrder,
      stagger_ms: staggerMs,
      warmup_before_fire: warmupBeforeFire,
    });
  };

  return (
    <div className="flex flex-col gap-5 pb-4">
      <div className="grid grid-cols-1 lg:grid-cols-12 gap-5">
        {/* Default Order Template */}
        <section className="lg:col-span-6 glass-panel rounded-3xl p-5 flex flex-col gap-4">
          <div className="flex items-center justify-between gap-2">
            <div>
              <h2 className="text-base font-bold">سفارش پیش‌فرض (قالب اصلی)</h2>
              <p className="text-xs text-[var(--text-muted)]">
                برای اکانت‌هایی که سفارش اختصاصی ندارند اعمال می‌شود
              </p>
            </div>
            <div className="segmented-track">
              <button
                type="button"
                onClick={() => {
                  setSide("buy");
                  if (selectedSymbol.high_allowed_price > 0) setPrice(selectedSymbol.high_allowed_price);
                }}
                className={`segmented-item flex items-center gap-1 ${
                  side === "buy" ? "active !text-[var(--accent-emerald)]" : ""
                }`}
              >
                <ArrowUpRight className="w-4 h-4" />
                خرید
              </button>
              <button
                type="button"
                onClick={() => {
                  setSide("sell");
                  if (selectedSymbol.low_allowed_price > 0) setPrice(selectedSymbol.low_allowed_price);
                }}
                className={`segmented-item flex items-center gap-1 ${
                  side === "sell" ? "active !text-[var(--accent-rose)]" : ""
                }`}
              >
                <ArrowDownRight className="w-4 h-4" />
                فروش
              </button>
            </div>
          </div>

          {/* Symbol Search */}
          <div className="relative">
            <div className="relative">
              <Search className="w-4 h-4 text-[var(--text-muted)] absolute right-3.5 top-1/2 -translate-y-1/2 pointer-events-none" />
              <input
                type="text"
                value={query}
                onFocus={() => setDropdownOpen(true)}
                onBlur={() => setTimeout(() => setDropdownOpen(false), 180)}
                onChange={(e) => {
                  setQuery(e.target.value);
                  setDropdownOpen(true);
                }}
                placeholder="جستجوی نماد (مثلاً: فولاد، فملی، خودرو...)"
                className="glass-input w-full !pr-10"
              />
            </div>

            {dropdownOpen && results.length > 0 && (
              <div className="absolute z-30 mt-2 w-full glass-strong rounded-2xl p-1.5 max-h-56 overflow-y-auto">
                {results.map((sym) => (
                  <button
                    key={sym.isin}
                    type="button"
                    onMouseDown={() => handleSelectSymbol(sym)}
                    className="w-full text-right px-3 py-2 rounded-xl hover:bg-[var(--glass-bg-subtle)] flex items-center justify-between gap-2"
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

            <div className="mt-2.5 grid grid-cols-3 gap-2">
              <button
                type="button"
                onClick={() => setPrice(selectedSymbol.low_allowed_price)}
                className="glass-tile rounded-2xl px-3 py-2 text-right hover:border-[var(--accent-rose)]"
              >
                <div className="text-[11px] text-[var(--text-muted)]">کف مجاز</div>
                <div className="text-sm font-bold tabular text-[var(--accent-rose)]">
                  {formatNum(selectedSymbol.low_allowed_price)}
                </div>
              </button>
              <div className="glass-tile rounded-2xl px-3 py-2 text-right">
                <div className="text-[11px] text-[var(--text-muted)]">آخرین قیمت</div>
                <div className="text-sm font-bold tabular">{formatNum(selectedSymbol.last_price)}</div>
              </div>
              <button
                type="button"
                onClick={() => setPrice(selectedSymbol.high_allowed_price)}
                className="glass-tile rounded-2xl px-3 py-2 text-right hover:border-[var(--accent-emerald)]"
              >
                <div className="text-[11px] text-[var(--text-muted)]">سقف مجاز</div>
                <div className="text-sm font-bold tabular text-[var(--accent-emerald)]">
                  {formatNum(selectedSymbol.high_allowed_price)}
                </div>
              </button>
            </div>
          </div>

          <div className="grid grid-cols-2 gap-3">
            <div>
              <label className="block text-xs text-[var(--text-secondary)] mb-1">قیمت (ریال)</label>
              <input
                type="number"
                value={price}
                onChange={(e) => setPrice(Math.max(0, Number(e.target.value)))}
                className="glass-input w-full tabular font-semibold"
              />
            </div>
            <div>
              <label className="block text-xs text-[var(--text-secondary)] mb-1">تعداد سهم</label>
              <input
                type="number"
                value={quantity}
                onChange={(e) => setQuantity(Math.max(0, Number(e.target.value)))}
                className="glass-input w-full tabular font-semibold"
              />
            </div>
          </div>

          <div className="flex flex-wrap items-center justify-between gap-2 glass-tile rounded-2xl px-3.5 py-2.5 text-xs">
            <span>
              ارزش کل: <strong className="tabular">{formatNum(price * quantity)} ریال</strong>
            </span>
            <div className="flex gap-1.5">
              {[
                { label: "۱۰M", val: 100_000_000 },
                { label: "۵۰M", val: 500_000_000 },
                { label: "۱۰۰M", val: 1_000_000_000 },
              ].map((p) => (
                <button
                  key={p.label}
                  type="button"
                  onClick={() => price > 0 && setQuantity(Math.max(1, Math.floor(p.val / price)))}
                  className="px-2 py-0.5 rounded-lg bg-[var(--glass-bg-subtle)] border border-[var(--glass-border)] hover:border-[var(--accent-emerald)]"
                >
                  {p.label}
                </button>
              ))}
            </div>
          </div>
        </section>

        {/* Precision Burst Scheduler */}
        <section className="lg:col-span-6 glass-panel rounded-3xl p-5 flex flex-col justify-between gap-4">
          <div className="flex flex-col gap-3.5">
            <div className="flex items-center justify-between">
              <h2 className="text-base font-bold flex items-center gap-2">
                <Clock className="w-4 h-4 text-[var(--accent-emerald)]" />
                زمان‌بند و رگبار Fire-and-Forget
              </h2>
              <div className="flex gap-1.5">
                <button
                  type="button"
                  onClick={() => {
                    setStartTime("08:44:59.950");
                    setEndTime("08:45:03.000");
                  }}
                  className="text-[11px] px-2.5 py-1 rounded-lg glass-tile hover:border-[var(--accent-emerald)]"
                >
                  سرخطی ۰۸:۴۵
                </button>
                <button
                  type="button"
                  onClick={() => {
                    setStartTime(futureTimeString(4, ntpOffsetMs));
                    setEndTime(futureTimeString(7, ntpOffsetMs));
                  }}
                  className="text-[11px] px-2.5 py-1 rounded-lg glass-tile hover:border-[var(--accent-sky)]"
                >
                  +۴ ثانیه (تست)
                </button>
              </div>
            </div>

            <div className="grid grid-cols-2 gap-3">
              <div>
                <label className="block text-[11px] text-[var(--text-secondary)] mb-1">زمان شروع (HH:MM:SS.mmm)</label>
                <input
                  value={startTime}
                  onChange={(e) => setStartTime(e.target.value)}
                  className="glass-input w-full tabular text-center font-bold"
                />
              </div>
              <div>
                <label className="block text-[11px] text-[var(--text-secondary)] mb-1">زمان پایان (HH:MM:SS.mmm)</label>
                <input
                  value={endTime}
                  onChange={(e) => setEndTime(e.target.value)}
                  className="glass-input w-full tabular text-center font-bold"
                />
              </div>
            </div>

            <div className="grid grid-cols-4 gap-2.5">
              <div>
                <label className="block text-[11px] text-[var(--text-muted)] mb-1">فاصله رگبار (ms)</label>
                <input
                  type="number"
                  min={1}
                  max={1000}
                  value={burstInterval}
                  onChange={(e) => setBurstInterval(Math.max(1, Math.min(1000, Number(e.target.value))))}
                  className="glass-input w-full tabular text-xs"
                />
              </div>
              <div>
                <label className="block text-[11px] text-[var(--text-muted)] mb-1">حداکثر موج</label>
                <input
                  type="number"
                  min={1}
                  max={200}
                  value={maxWaves}
                  onChange={(e) => setMaxWaves(Math.max(1, Number(e.target.value)))}
                  className="glass-input w-full tabular text-xs"
                />
              </div>
              <div>
                <label className="block text-[11px] text-[var(--text-muted)] mb-1">جبران RTT</label>
                <input
                  type="number"
                  min={0}
                  max={500}
                  value={rttComp}
                  onChange={(e) => setRttComp(Math.max(0, Number(e.target.value)))}
                  className="glass-input w-full tabular text-xs"
                />
              </div>
              <div>
                <label className="block text-[11px] text-[var(--text-muted)] mb-1">استگر (ms)</label>
                <input
                  type="number"
                  min={0}
                  max={200}
                  value={staggerMs}
                  onChange={(e) => setStaggerMs(Math.max(0, Number(e.target.value)))}
                  className="glass-input w-full tabular text-xs"
                />
              </div>
            </div>

            <div className="flex flex-wrap items-center justify-between gap-2 text-xs">
              <div className="flex items-center gap-4">
                <label className="flex items-center gap-1.5 font-semibold">
                  <input
                    type="checkbox"
                    checked={burstEnabled}
                    onChange={(e) => setBurstEnabled(e.target.checked)}
                  />
                  ارسال رگباری ناهمگام
                </label>
                <label className="flex items-center gap-1.5 font-semibold">
                  <input
                    type="checkbox"
                    checked={warmupBeforeFire}
                    onChange={(e) => setWarmupBeforeFire(e.target.checked)}
                  />
                  گرم‌کن خودکار قبل شلیک
                </label>
              </div>
              <div className="segmented-track">
                <button
                  type="button"
                  onClick={() => setDispatchOrder("priority")}
                  className={`segmented-item text-[11px] !py-1 !px-2.5 flex items-center gap-1 ${
                    dispatchOrder === "priority" ? "active" : ""
                  }`}
                >
                  <ListOrdered className="w-3.5 h-3.5" />
                  اولویت
                </button>
                <button
                  type="button"
                  onClick={() => setDispatchOrder("randomize")}
                  className={`segmented-item text-[11px] !py-1 !px-2.5 flex items-center gap-1 ${
                    dispatchOrder === "randomize" ? "active" : ""
                  }`}
                >
                  <Shuffle className="w-3.5 h-3.5" />
                  تصادفی
                </button>
              </div>
            </div>
          </div>

          <div className="grid grid-cols-1 sm:grid-cols-3 gap-2">
            {!armed ? (
              <button
                type="button"
                disabled={busy || activeToday.length === 0}
                onClick={handleArm}
                className="sm:col-span-2 py-3 px-4 rounded-2xl font-bold text-xs text-white bg-gradient-to-l from-emerald-500 to-teal-500 shadow-lg shadow-emerald-500/20 hover:brightness-105 flex items-center justify-center gap-2"
              >
                <Crosshair className="w-4 h-4" />
                آماده‌باش زمان‌بندی ({activeToday.length} اکانت)
              </button>
            ) : (
              <button
                type="button"
                onClick={onStopSchedule}
                className="sm:col-span-2 py-3 px-4 rounded-2xl font-bold text-xs text-white bg-gradient-to-l from-rose-500 to-red-600 flex items-center justify-center gap-2"
              >
                <Square className="w-4 h-4 fill-current" />
                توقف اضطراری
              </button>
            )}
            <button
              type="button"
              disabled={busy || activeToday.length === 0}
              onClick={() => onFireNow(currentOrder, dispatchOrder, staggerMs)}
              className="py-3 px-3 rounded-2xl font-semibold text-xs glass-tile hover:border-[var(--accent-emerald)] flex items-center justify-center gap-1.5"
            >
              {dryRun ? <Play className="w-4 h-4 text-[var(--accent-amber)]" /> : <Zap className="w-4 h-4 text-[var(--accent-emerald)]" />}
              شلیک فوری
            </button>
          </div>
        </section>
      </div>

      {/* Per-Account Dedicated Order Table right on Sniper Desk */}
      <section className="glass-panel rounded-3xl overflow-hidden">
        <div className="p-4 border-b border-[var(--glass-border)] flex flex-wrap items-center justify-between gap-2">
          <div>
            <h3 className="text-sm font-bold">
              سفارش اختصاصی هر کاربر در صف امروز ({activeToday.length} اکانت)
            </h3>
            <p className="text-[11px] text-[var(--text-muted)]">
              برای هر کاربر می‌توانید نماد، جهت، قیمت و حجم مختص به خودش را تنظیم و ذخیره کنید
            </p>
          </div>
          <button
            type="button"
            disabled={busy}
            onClick={onWarmupAll}
            className="px-3.5 py-1.5 rounded-xl text-xs font-bold bg-[var(--accent-amber-soft)] text-[var(--accent-amber)] flex items-center gap-1.5"
          >
            <Flame className="w-3.5 h-3.5" />
            گرم‌کردن اختصاصی هر ۳ پنل
          </button>
        </div>

        {activeToday.length === 0 ? (
          <div className="py-10 text-center text-xs text-[var(--text-muted)]">
            هیچ اکانتی در «صف امروز» فعال نیست. از تب «اکانت‌ها و ورود» کلید صف امروز را برای اکانت‌های دلخواه روشن کنید.
          </div>
        ) : (
          <div className="overflow-x-auto">
            <table className="w-full text-right text-xs">
              <thead>
                <tr className="border-b border-[var(--glass-border)] text-[var(--text-muted)]">
                  <th className="py-2.5 px-4">کاربر و پنل</th>
                  <th className="py-2.5 px-2">نماد</th>
                  <th className="py-2.5 px-2">کد ISIN</th>
                  <th className="py-2.5 px-2">جهت</th>
                  <th className="py-2.5 px-2">قیمت (ریال)</th>
                  <th className="py-2.5 px-2">تعداد</th>
                  <th className="py-2.5 px-4 text-left">ذخیره اختصاصی</th>
                </tr>
              </thead>
              <tbody className="divide-y divide-[var(--glass-border)]">
                {activeToday.map((acc) => {
                  const row = getRowDraft(acc);
                  const isCustom = Boolean(acc.order_override);
                  return (
                    <tr key={acc.id} className="hover:bg-[var(--glass-bg-subtle)]">
                      <td className="py-2.5 px-4">
                        <div className="font-bold">{acc.title}</div>
                        <span className={`inline-block mt-0.5 text-[10px] px-2 py-0.5 rounded-full font-semibold ${PANEL_META[acc.panel].badgeClass}`}>
                          {PANEL_META[acc.panel].label}
                        </span>
                      </td>
                      <td className="py-2.5 px-2">
                        <input
                          value={row.symbol_name}
                          onChange={(e) => updateRowDraft(acc, { symbol_name: e.target.value })}
                          className="glass-input !py-1.5 !px-2 text-xs w-24"
                        />
                      </td>
                      <td className="py-2.5 px-2">
                        <input
                          value={row.symbol_isin}
                          onChange={(e) => updateRowDraft(acc, { symbol_isin: e.target.value })}
                          className="glass-input !py-1.5 !px-2 text-xs tabular w-32"
                        />
                      </td>
                      <td className="py-2.5 px-2">
                        <select
                          value={row.side}
                          onChange={(e) => updateRowDraft(acc, { side: e.target.value as OrderSide })}
                          className="glass-input !py-1.5 !px-2 text-xs"
                        >
                          <option value="buy">خرید</option>
                          <option value="sell">فروش</option>
                        </select>
                      </td>
                      <td className="py-2.5 px-2">
                        <input
                          type="number"
                          value={row.price}
                          onChange={(e) => updateRowDraft(acc, { price: Number(e.target.value) })}
                          className="glass-input !py-1.5 !px-2 text-xs tabular w-24"
                        />
                      </td>
                      <td className="py-2.5 px-2">
                        <input
                          type="number"
                          value={row.quantity}
                          onChange={(e) => updateRowDraft(acc, { quantity: Number(e.target.value) })}
                          className="glass-input !py-1.5 !px-2 text-xs tabular w-24"
                        />
                      </td>
                      <td className="py-2.5 px-4">
                        <div className="flex items-center justify-end gap-1.5">
                          <button
                            type="button"
                            disabled={busy}
                            onClick={() => onSaveAccountOverride(acc.id, row)}
                            className="px-2.5 py-1.5 rounded-xl text-[11px] font-bold bg-[var(--accent-emerald-soft)] text-[var(--accent-emerald)] flex items-center gap-1"
                            title="ثبت سفارش اختصاصی برای این کاربر"
                          >
                            <Save className="w-3.5 h-3.5" />
                            ذخیره
                          </button>
                          {isCustom && (
                            <button
                              type="button"
                              disabled={busy}
                              onClick={() => {
                                setDrafts((prev) => {
                                  const next = { ...prev };
                                  delete next[acc.id];
                                  return next;
                                });
                                onSaveAccountOverride(acc.id, null);
                              }}
                              className="p-1.5 rounded-xl glass-tile hover:border-[var(--accent-amber)]"
                              title="بازگشت به قالب اصلی"
                            >
                              <RotateCcw className="w-3.5 h-3.5 text-[var(--accent-amber)]" />
                            </button>
                          )}
                        </div>
                      </td>
                    </tr>
                  );
                })}
              </tbody>
            </table>
          </div>
        )}
      </section>
    </div>
  );
};
