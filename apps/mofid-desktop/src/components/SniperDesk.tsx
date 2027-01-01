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
  Trash2,
  RefreshCw,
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
  onNotify: (kind: "ok" | "err", text: string) => void;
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
  onNotify,
  busy,
}) => {
  const [query, setQuery] = useState("");
  const [results, setResults] = useState<SymbolInfo[]>([]);
  const [dropdownOpen, setDropdownOpen] = useState(false);
  const [loadingSymbol, setLoadingSymbol] = useState(false);
  const [syncingSymbols, setSyncingSymbols] = useState(false);
  const [selectedSymbol, setSelectedSymbol] = useState<SymbolInfo | null>(null);

  const [side, setSide] = useState<OrderSide>("buy");
  const [price, setPrice] = useState<number>(0);
  const [quantity, setQuantity] = useState<number>(0);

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

  // Per-account side & amount (Million Toman) inputs — all rows start clean & empty until saved!
  const [rowSides, setRowSides] = useState<Record<string, OrderSide>>({});
  const [rowAmountsMt, setRowAmountsMt] = useState<Record<string, string>>({});

  useEffect(() => {
    let active = true;
    const timer = setTimeout(async () => {
      try {
        const list = await api.searchSymbols(query);
        if (active) setResults(list);
      } catch {
        // ignore transient network glitch
      }
    }, 180);
    return () => {
      active = false;
      clearTimeout(timer);
    };
  }, [query]);

  const handleSyncAllSymbols = async () => {
    setSyncingSymbols(true);
    try {
      const res = await api.syncSymbols();
      onNotify(
        "ok",
        `لیست نمادهای بورس از TSETMC به‌روزرسانی شد (${formatNum(res.total_cached)} نماد ذخیره محلی).`
      );
      const refreshed = await api.searchSymbols(query);
      setResults(refreshed);
    } catch (err) {
      onNotify("err", String(err));
    } finally {
      setSyncingSymbols(false);
    }
  };

  const handleSelectSymbol = async (sym: SymbolInfo) => {
    setSelectedSymbol(sym);
    setQuery(sym.name);
    setDropdownOpen(false);
    setLoadingSymbol(true);
    try {
      const full = await api.getSymbolInfo(sym.isin);
      const target = full ?? sym;
      setSelectedSymbol(target);
      const p =
        side === "buy"
          ? target.high_allowed_price || target.last_price
          : target.low_allowed_price || target.last_price;
      if (p > 0) setPrice(p);
      if (target.max_buy_volume > 0) setQuantity(target.max_buy_volume);
    } catch {
      const p =
        side === "buy"
          ? sym.high_allowed_price || sym.last_price
          : sym.low_allowed_price || sym.last_price;
      if (p > 0) setPrice(p);
    } finally {
      setLoadingSymbol(false);
    }
  };

  const activeToday = accounts.filter((a) => a.active_today);

  const currentOrder: OrderRequest = {
    symbol_isin: selectedSymbol?.isin ?? "",
    symbol_name: selectedSymbol?.name ?? "",
    side,
    price,
    quantity,
    validity: "day",
  };

  const handleSaveRow = async (acc: Account) => {
    if (!selectedSymbol) {
      onNotify("err", "ابتدا در کادر بالا یک نماد را جستجو و انتخاب کنید.");
      return;
    }
    const chosenSide: OrderSide = rowSides[acc.id] ?? acc.order_override?.side ?? side;
    const targetPrice =
      chosenSide === "buy"
        ? selectedSymbol.high_allowed_price || price || selectedSymbol.last_price
        : selectedSymbol.low_allowed_price || price || selectedSymbol.last_price;

    if (!targetPrice || targetPrice <= 0) {
      onNotify("err", "قیمت مجاز برای این نماد دریافت نشده است؛ لطفاً قیمت را در کادر بالا بررسی کنید.");
      return;
    }

    const rawAmt = (rowAmountsMt[acc.id] ?? "").trim();
    const parsedAmtMt = Number(rawAmt);
    let computedQty: number;
    if (rawAmt !== "" && Number.isFinite(parsedAmtMt) && parsedAmtMt > 0) {
      // Million Toman -> Rial: 1 Million Toman = 10,000,000 Rial
      const rials = parsedAmtMt * 10_000_000;
      computedQty = Math.max(1, Math.floor(rials / targetPrice));
    } else {
      // Empty amount -> Maximum allowed order quantity for this symbol
      computedQty =
        selectedSymbol.max_buy_volume > 0 ? selectedSymbol.max_buy_volume : Math.max(1, quantity);
    }

    await onSaveAccountOverride(acc.id, {
      symbol_isin: selectedSymbol.isin,
      symbol_name: selectedSymbol.name,
      side: chosenSide,
      price: targetPrice,
      quantity: computedQty,
    });
    // Clear the amount input after saving cleanly
    setRowAmountsMt((prev) => ({ ...prev, [acc.id]: "" }));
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
        {/* Live Symbol Search & Reference Panel */}
        <section className="lg:col-span-6 glass-panel rounded-3xl p-5 flex flex-col gap-4">
          <div className="flex items-center justify-between gap-2">
            <div>
              <h2 className="text-base font-bold">انتخاب نماد و قیمت زنده (TSETMC)</h2>
              <p className="text-xs text-[var(--text-muted)]">
                جستجو از کل نمادهای بورس و فرابورس با ذخیره خودکار آفلاین
              </p>
            </div>
            <button
              type="button"
              disabled={syncingSymbols}
              onClick={handleSyncAllSymbols}
              className="px-3 py-1.5 rounded-xl text-[11px] font-semibold glass-tile hover:border-[var(--accent-sky)] flex items-center gap-1.5"
              title="دریافت کل لیست نمادهای بورس از TSETMC و ذخیره در حافظه محلی"
            >
              <RefreshCw className={`w-3.5 h-3.5 text-[var(--accent-sky)] ${syncingSymbols ? "animate-spin" : ""}`} />
              بروزرسانی کل نمادها
            </button>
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
                placeholder="نام نماد را تایپ کنید (مثلاً: فولاد، شستا، فملی، اهرم...)"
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

            {/* Live Price Limits Strip */}
            <div className="mt-3 grid grid-cols-3 gap-2">
              <button
                type="button"
                disabled={!selectedSymbol}
                onClick={() => selectedSymbol && setPrice(selectedSymbol.low_allowed_price)}
                className="glass-tile rounded-2xl px-3 py-2 text-right hover:border-[var(--accent-rose)]"
              >
                <div className="text-[11px] text-[var(--text-muted)]">کف مجاز روز (فروش)</div>
                <div className="text-sm font-bold tabular text-[var(--accent-rose)]">
                  {loadingSymbol
                    ? "..."
                    : selectedSymbol
                      ? formatNum(selectedSymbol.low_allowed_price)
                      : "-"}
                </div>
              </button>
              <div className="glass-tile rounded-2xl px-3 py-2 text-right">
                <div className="text-[11px] text-[var(--text-muted)]">آخرین قیمت · حداکثر حجم</div>
                <div className="text-sm font-bold tabular">
                  {loadingSymbol
                    ? "..."
                    : selectedSymbol
                      ? `${formatNum(selectedSymbol.last_price)}`
                      : "-"}
                </div>
                {selectedSymbol && (
                  <div className="text-[10px] text-[var(--text-muted)] tabular">
                    حداکثر مجاز: {formatNum(selectedSymbol.max_buy_volume)}
                  </div>
                )}
              </div>
              <button
                type="button"
                disabled={!selectedSymbol}
                onClick={() => selectedSymbol && setPrice(selectedSymbol.high_allowed_price)}
                className="glass-tile rounded-2xl px-3 py-2 text-right hover:border-[var(--accent-emerald)]"
              >
                <div className="text-[11px] text-[var(--text-muted)]">سقف مجاز روز (خرید)</div>
                <div className="text-sm font-bold tabular text-[var(--accent-emerald)]">
                  {loadingSymbol
                    ? "..."
                    : selectedSymbol
                      ? formatNum(selectedSymbol.high_allowed_price)
                      : "-"}
                </div>
              </button>
            </div>
          </div>

          <div className="grid grid-cols-3 gap-2.5 items-end">
            <div>
              <label className="block text-[11px] text-[var(--text-secondary)] mb-1">جهت پیش‌فرض</label>
              <div className="segmented-track w-full grid grid-cols-2">
                <button
                  type="button"
                  onClick={() => {
                    setSide("buy");
                    if (selectedSymbol?.high_allowed_price) setPrice(selectedSymbol.high_allowed_price);
                  }}
                  className={`segmented-item text-xs !px-2 flex items-center justify-center gap-1 ${
                    side === "buy" ? "active !text-[var(--accent-emerald)]" : ""
                  }`}
                >
                  <ArrowUpRight className="w-3.5 h-3.5" />
                  خرید
                </button>
                <button
                  type="button"
                  onClick={() => {
                    setSide("sell");
                    if (selectedSymbol?.low_allowed_price) setPrice(selectedSymbol.low_allowed_price);
                  }}
                  className={`segmented-item text-xs !px-2 flex items-center justify-center gap-1 ${
                    side === "sell" ? "active !text-[var(--accent-rose)]" : ""
                  }`}
                >
                  <ArrowDownRight className="w-3.5 h-3.5" />
                  فروش
                </button>
              </div>
            </div>
            <div>
              <label className="block text-[11px] text-[var(--text-secondary)] mb-1">قیمت (ریال)</label>
              <input
                type="number"
                value={price || ""}
                onChange={(e) => setPrice(Math.max(0, Number(e.target.value)))}
                placeholder="قیمت روز"
                className="glass-input w-full tabular font-semibold text-xs"
              />
            </div>
            <div>
              <label className="block text-[11px] text-[var(--text-secondary)] mb-1">تعداد سهم</label>
              <input
                type="number"
                value={quantity || ""}
                onChange={(e) => setQuantity(Math.max(0, Number(e.target.value)))}
                placeholder="تعداد"
                className="glass-input w-full tabular font-semibold text-xs"
              />
            </div>
          </div>
        </section>

        {/* Precision Burst Scheduler */}
        <section className="lg:col-span-6 glass-panel rounded-3xl p-5 flex flex-col justify-between gap-4">
          <div className="flex flex-col gap-3.5">
            <div className="flex items-center justify-between">
              <h2 className="text-base font-bold flex items-center gap-2">
                <Clock className="w-4 h-4 text-[var(--accent-emerald)]" />
                زمان‌بند و ارسال رگباری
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
              <div title="فاصله بین هر موج ارسال رگباری (۱ تا ۱۰۰۰ میلی‌ثانیه)">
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
              <div title="حداکثر تعداد موج ارسال در بازه شروع تا پایان">
                <label className="block text-[11px] text-[var(--text-muted)] mb-1">تعداد موج</label>
                <input
                  type="number"
                  min={1}
                  max={200}
                  value={maxWaves}
                  onChange={(e) => setMaxWaves(Math.max(1, Number(e.target.value)))}
                  className="glass-input w-full tabular text-xs"
                />
              </div>
              <div title="جبران تاخیر شبکه؛ ربات این مقدار زودتر شلیک می‌کند تا دقیقاً سر ساعت به هسته برسد">
                <label className="block text-[11px] text-[var(--text-muted)] mb-1">جبران RTT (ms)</label>
                <input
                  type="number"
                  min={0}
                  max={500}
                  value={rttComp}
                  onChange={(e) => setRttComp(Math.max(0, Number(e.target.value)))}
                  className="glass-input w-full tabular text-xs"
                />
              </div>
              <div title="فاصله زمانی کوتاه بین ارسال اکانت‌های مختلف در یک موج (برای ارسال کاملاً هم‌زمان ۰ بگذارید)">
                <label className="block text-[11px] text-[var(--text-muted)] mb-1">فاصله اکانت‌ها (ms)</label>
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

      {/* Per-Account Clean Empty-Until-Saved Order Table (Exact Client Mockup Workflow) */}
      <section className="glass-panel rounded-3xl overflow-hidden">
        <div className="p-4 border-b border-[var(--glass-border)] flex flex-wrap items-center justify-between gap-2">
          <div>
            <h3 className="text-sm font-bold">
              سفارش اختصاصی هر کاربر در صف امروز ({activeToday.length} اکانت)
            </h3>
            <p className="text-[11px] text-[var(--text-muted)]">
              نماد را در کادر بالا انتخاب کنید ← برای هر کاربر دلخواه «مبلغ به میلیون تومان» را بزنید (یا خالی بگذارید برای حداکثر تعداد مجاز) ← روی «ذخیره» بزنید تا قیمت و تعداد خودکار محاسبه و ثبت شود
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
                  <th className="py-2.5 px-2">مبلغ (میلیون تومان)</th>
                  <th className="py-2.5 px-4 text-left">ذخیره اختصاصی</th>
                </tr>
              </thead>
              <tbody className="divide-y divide-[var(--glass-border)]">
                {activeToday.map((acc) => {
                  const ov = acc.order_override;
                  const currentSide: OrderSide = rowSides[acc.id] ?? ov?.side ?? "buy";
                  return (
                    <tr key={acc.id} className="hover:bg-[var(--glass-bg-subtle)]">
                      <td className="py-2.5 px-4">
                        <div className="font-bold">{acc.title}</div>
                        <span
                          className={`inline-block mt-0.5 text-[10px] px-2 py-0.5 rounded-full font-semibold ${PANEL_META[acc.panel].badgeClass}`}
                        >
                          {PANEL_META[acc.panel].label}
                        </span>
                      </td>
                      <td className="py-2.5 px-2">
                        <div className="glass-input !py-1.5 !px-2.5 text-xs w-24 min-h-[30px] font-bold">
                          {ov ? ov.symbol_name : ""}
                        </div>
                      </td>
                      <td className="py-2.5 px-2">
                        <div className="glass-input !py-1.5 !px-2.5 text-xs tabular w-32 min-h-[30px] text-[var(--text-secondary)]">
                          {ov ? ov.symbol_isin : ""}
                        </div>
                      </td>
                      <td className="py-2.5 px-2">
                        <select
                          value={currentSide}
                          onChange={(e) =>
                            setRowSides((prev) => ({
                              ...prev,
                              [acc.id]: e.target.value as OrderSide,
                            }))
                          }
                          className="glass-input !py-1.5 !px-2 text-xs"
                        >
                          <option value="buy">خرید</option>
                          <option value="sell">فروش</option>
                        </select>
                      </td>
                      <td className="py-2.5 px-2">
                        <div className="glass-input !py-1.5 !px-2.5 text-xs tabular w-24 min-h-[30px] font-semibold">
                          {ov ? formatNum(ov.price) : ""}
                        </div>
                      </td>
                      <td className="py-2.5 px-2">
                        <div className="glass-input !py-1.5 !px-2.5 text-xs tabular w-24 min-h-[30px] font-semibold">
                          {ov ? formatNum(ov.quantity) : ""}
                        </div>
                      </td>
                      <td className="py-2.5 px-2">
                        <input
                          type="number"
                          min={0}
                          step="any"
                          value={rowAmountsMt[acc.id] ?? ""}
                          onChange={(e) =>
                            setRowAmountsMt((prev) => ({ ...prev, [acc.id]: e.target.value }))
                          }
                          placeholder="مثلاً 50"
                          className="glass-input !py-1.5 !px-2.5 text-xs tabular w-28 font-bold border-[var(--accent-emerald)]/40"
                        />
                      </td>
                      <td className="py-2.5 px-4">
                        <div className="flex items-center justify-end gap-1.5">
                          <button
                            type="button"
                            disabled={busy}
                            onClick={() => handleSaveRow(acc)}
                            className="px-3 py-1.5 rounded-xl text-[11px] font-bold bg-[var(--accent-emerald-soft)] text-[var(--accent-emerald)] hover:brightness-110 flex items-center gap-1"
                            title="محاسبه خودکار قیمت مجاز و تعداد سهم از روی مبلغ (یا حداکثر مجاز در صورت خالی بودن)"
                          >
                            <Save className="w-3.5 h-3.5" />
                            ذخیره
                          </button>
                          {ov && (
                            <button
                              type="button"
                              disabled={busy}
                              onClick={() => onSaveAccountOverride(acc.id, null)}
                              className="p-1.5 rounded-xl glass-tile hover:border-[var(--accent-rose)]"
                              title="پاک کردن سفارش این کاربر"
                            >
                              <Trash2 className="w-3.5 h-3.5 text-[var(--accent-rose)]" />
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
