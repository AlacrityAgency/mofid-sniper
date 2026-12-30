import React, { useState } from "react";
import {
  KeyRound,
  Plus,
  RefreshCw,
  Trash2,
  Users,
  CalendarClock,
  CheckCircle2,
  AlertTriangle,
  X,
} from "lucide-react";
import {
  PANEL_META,
  type Account,
  type MofidPanel,
  type OrderSide,
  type SaveAccountPayload,
} from "../types";

interface Props {
  accounts: Account[];
  onSaveAccount: (payload: SaveAccountPayload) => Promise<void>;
  onUpdateToken: (accountId: string, token: string) => Promise<void>;
  onToggleQueue: (accountId: string, today: boolean, tomorrow: boolean) => Promise<void>;
  onRollover: () => Promise<void>;
  onDeleteAccount: (accountId: string) => Promise<void>;
  onSeedDemo: () => Promise<void>;
  busy: boolean;
}

function formatTtl(secs: number): string {
  if (secs <= 0) return "۰ دقیقه";
  const h = Math.floor(secs / 3600);
  const m = Math.floor((secs % 3600) / 60);
  if (h > 0) return `${h} ساعت و ${m} دقیقه`;
  return `${m} دقیقه`;
}

export const AccountsView: React.FC<Props> = ({
  accounts,
  onSaveAccount,
  onUpdateToken,
  onToggleQueue,
  onRollover,
  onDeleteAccount,
  onSeedDemo,
  busy,
}) => {
  const [filterPanel, setFilterPanel] = useState<MofidPanel | "all">("all");
  const [search, setSearch] = useState("");
  const [modalOpen, setModalOpen] = useState(false);
  const [tokenModalAcc, setTokenModalAcc] = useState<Account | null>(null);
  const [tokenInput, setTokenInput] = useState("");

  // Add/Edit form state
  const [editId, setEditId] = useState<string | null>(null);
  const [title, setTitle] = useState("");
  const [ownerGroup, setOwnerGroup] = useState("سبد اصلی");
  const [panel, setPanel] = useState<MofidPanel>("easy_trader");
  const [activeToday, setActiveToday] = useState(true);
  const [activeTomorrow, setActiveTomorrow] = useState(true);
  const [rawToken, setRawToken] = useState("");
  const [useOverride, setUseOverride] = useState(false);
  const [ovSymbol, setOvSymbol] = useState("فولاد");
  const [ovIsin, setOvIsin] = useState("IRO1FOLD0001");
  const [ovSide, setOvSide] = useState<OrderSide>("buy");
  const [ovPrice, setOvPrice] = useState(5120);
  const [ovQty, setOvQty] = useState(5000);

  const openCreate = () => {
    setEditId(null);
    setTitle("");
    setOwnerGroup("سبد اصلی");
    setPanel("easy_trader");
    setActiveToday(true);
    setActiveTomorrow(true);
    setRawToken("");
    setUseOverride(false);
    setModalOpen(true);
  };

  const openEdit = (acc: Account) => {
    setEditId(acc.id);
    setTitle(acc.title);
    setOwnerGroup(acc.owner_group);
    setPanel(acc.panel);
    setActiveToday(acc.active_today);
    setActiveTomorrow(acc.active_tomorrow);
    setRawToken("");
    if (acc.order_override) {
      setUseOverride(true);
      setOvSymbol(acc.order_override.symbol_name);
      setOvIsin(acc.order_override.symbol_isin);
      setOvSide(acc.order_override.side);
      setOvPrice(acc.order_override.price);
      setOvQty(acc.order_override.quantity);
    } else {
      setUseOverride(false);
    }
    setModalOpen(true);
  };

  const handleSubmitAccount = async (e: React.FormEvent) => {
    e.preventDefault();
    if (!title.trim()) return;
    await onSaveAccount({
      id: editId,
      title: title.trim(),
      owner_group: ownerGroup.trim() || "عمومی",
      panel,
      active_today: activeToday,
      active_tomorrow: activeTomorrow,
      buying_power: 0,
      raw_token: rawToken.trim() ? rawToken.trim() : null,
      order_override: useOverride
        ? {
            symbol_isin: ovIsin.trim(),
            symbol_name: ovSymbol.trim(),
            side: ovSide,
            price: ovPrice,
            quantity: ovQty,
          }
        : null,
    });
    setModalOpen(false);
  };

  const filtered = accounts.filter((a) => {
    if (filterPanel !== "all" && a.panel !== filterPanel) return false;
    if (search.trim()) {
      const q = search.trim().toLowerCase();
      return (
        a.title.toLowerCase().includes(q) ||
        a.owner_group.toLowerCase().includes(q) ||
        PANEL_META[a.panel].label.includes(q)
      );
    }
    return true;
  });

  return (
    <div className="flex flex-col gap-4 pb-4">
      {/* Toolbar */}
      <div className="glass-panel rounded-3xl p-4 flex flex-wrap items-center justify-between gap-3">
        <div className="flex flex-wrap items-center gap-2">
          <div className="segmented-track">
            {(["all", "easy_trader", "mofid_online", "hamrah_plus"] as const).map((p) => (
              <button
                key={p}
                type="button"
                onClick={() => setFilterPanel(p)}
                className={`segmented-item text-xs ${filterPanel === p ? "active" : ""}`}
              >
                {p === "all" ? `همه (${accounts.length})` : PANEL_META[p].label}
              </button>
            ))}
          </div>
          <input
            type="text"
            value={search}
            onChange={(e) => setSearch(e.target.value)}
            placeholder="جستجوی اکانت یا سبد..."
            className="glass-input text-xs w-48"
          />
        </div>

        <div className="flex flex-wrap items-center gap-2">
          <button
            type="button"
            disabled={busy || accounts.length === 0}
            onClick={onRollover}
            className="px-3.5 py-2 rounded-xl text-xs font-semibold glass-tile hover:border-[var(--accent-sky)] flex items-center gap-1.5"
            title="وضعیت صف فردای تمام اکانت‌ها را به صف امروز اعمال می‌کند"
          >
            <CalendarClock className="w-4 h-4 text-[var(--accent-sky)]" />
            اعمال صف فردا به امروز
          </button>
          <button
            type="button"
            disabled={busy}
            onClick={onSeedDemo}
            className="px-3.5 py-2 rounded-xl text-xs font-semibold glass-tile hover:border-[var(--accent-amber)] flex items-center gap-1.5"
          >
            <Users className="w-4 h-4 text-[var(--accent-amber)]" />
            ساخت ۲۰ اکانت نمونه تست
          </button>
          <button
            type="button"
            onClick={openCreate}
            className="px-4 py-2 rounded-xl text-xs font-bold text-white bg-gradient-to-l from-emerald-500 to-teal-500 hover:brightness-105 flex items-center gap-1.5"
          >
            <Plus className="w-4 h-4" />
            افزودن اکانت
          </button>
        </div>
      </div>

      {/* Accounts Table */}
      <div className="glass-panel rounded-3xl overflow-hidden">
        {filtered.length === 0 ? (
          <div className="py-16 px-6 text-center">
            <Users className="w-10 h-10 text-[var(--text-muted)] mx-auto mb-3 opacity-60" />
            <div className="font-bold text-sm">هنوز اکانتی در این بخش ثبت نشده است</div>
            <p className="text-xs text-[var(--text-muted)] mt-1 max-w-md mx-auto">
              می‌توانید با دکمه «افزودن اکانت» اکانت‌های واقعی کارگزاری مفید را تعریف کنید یا برای تست سریع مرحله ۱، ۲۰ اکانت نمونه بسازید.
            </p>
          </div>
        ) : (
          <div className="overflow-x-auto">
            <table className="w-full text-right text-xs">
              <thead>
                <tr className="border-b border-[var(--glass-border)] text-[var(--text-muted)]">
                  <th className="py-3.5 px-4 font-semibold">نام اکانت و سبد</th>
                  <th className="py-3.5 px-3 font-semibold">پنل مفید</th>
                  <th className="py-3.5 px-3 font-semibold">وضعیت توکن (اعتبار ۶ ساعته)</th>
                  <th className="py-3.5 px-3 font-semibold text-center">صف امروز</th>
                  <th className="py-3.5 px-3 font-semibold text-center">صف فردا</th>
                  <th className="py-3.5 px-3 font-semibold">سفارش اختصاصی</th>
                  <th className="py-3.5 px-4 font-semibold text-left">عملیات</th>
                </tr>
              </thead>
              <tbody className="divide-y divide-[var(--glass-border)]">
                {filtered.map((acc) => {
                  const pct = Math.min(100, Math.round((acc.token_remaining_secs / 21600) * 100));
                  const barColor =
                    acc.token_health === "valid"
                      ? "bg-emerald-500"
                      : acc.token_health === "expiring_soon"
                        ? "bg-amber-500"
                        : "bg-rose-500";
                  return (
                    <tr key={acc.id} className="hover:bg-[var(--glass-bg-subtle)] transition">
                      <td className="py-3 px-4">
                        <div className="font-bold text-sm">{acc.title}</div>
                        <div className="text-[11px] text-[var(--text-muted)]">{acc.owner_group}</div>
                      </td>
                      <td className="py-3 px-3">
                        <span className={`px-2.5 py-1 rounded-full font-semibold ${PANEL_META[acc.panel].badgeClass}`}>
                          {PANEL_META[acc.panel].label}
                        </span>
                      </td>
                      <td className="py-3 px-3 min-w-[180px]">
                        <div className="flex items-center justify-between text-[11px] mb-1">
                          <span className="flex items-center gap-1 font-medium">
                            {acc.token_health === "valid" ? (
                              <CheckCircle2 className="w-3.5 h-3.5 text-emerald-500" />
                            ) : (
                              <AlertTriangle className="w-3.5 h-3.5 text-amber-500" />
                            )}
                            {acc.token_health === "missing"
                              ? "بدون توکن"
                              : acc.token_health === "expired"
                                ? "منقضی شده"
                                : formatTtl(acc.token_remaining_secs)}
                          </span>
                          <span className="tabular text-[var(--text-muted)]">{pct}%</span>
                        </div>
                        <div className="h-1.5 w-full rounded-full bg-[var(--glass-bg-subtle)] overflow-hidden">
                          <div className={`h-full rounded-full ${barColor}`} style={{ width: `${pct}%` }} />
                        </div>
                      </td>
                      <td className="py-3 px-3 text-center">
                        <button
                          type="button"
                          role="switch"
                          aria-checked={acc.active_today}
                          onClick={() => onToggleQueue(acc.id, !acc.active_today, acc.active_tomorrow)}
                          className={`w-11 h-6 rounded-full p-0.5 transition inline-flex items-center ${
                            acc.active_today
                              ? "bg-emerald-500 justify-start"
                              : "bg-[var(--glass-bg-subtle)] border border-[var(--glass-border)] justify-end"
                          }`}
                        >
                          <span className="w-5 h-5 rounded-full bg-white shadow-sm block" />
                        </button>
                      </td>
                      <td className="py-3 px-3 text-center">
                        <button
                          type="button"
                          role="switch"
                          aria-checked={acc.active_tomorrow}
                          onClick={() => onToggleQueue(acc.id, acc.active_today, !acc.active_tomorrow)}
                          className={`w-11 h-6 rounded-full p-0.5 transition inline-flex items-center ${
                            acc.active_tomorrow
                              ? "bg-sky-500 justify-start"
                              : "bg-[var(--glass-bg-subtle)] border border-[var(--glass-border)] justify-end"
                          }`}
                        >
                          <span className="w-5 h-5 rounded-full bg-white shadow-sm block" />
                        </button>
                      </td>
                      <td className="py-3 px-3">
                        {acc.order_override ? (
                          <span className="text-[11px] px-2.5 py-1 rounded-lg bg-[var(--accent-sky-soft)] text-[var(--accent-sky)] font-medium">
                            {acc.order_override.symbol_name} ·{" "}
                            {acc.order_override.side === "buy" ? "خرید" : "فروش"}
                          </span>
                        ) : (
                          <span className="text-[11px] text-[var(--text-muted)]">تابع فرم اصلی</span>
                        )}
                      </td>
                      <td className="py-3 px-4">
                        <div className="flex items-center justify-end gap-1.5">
                          <button
                            type="button"
                            onClick={() => {
                              setTokenModalAcc(acc);
                              setTokenInput("");
                            }}
                            className="p-2 rounded-xl glass-tile hover:border-[var(--accent-emerald)]"
                            title="ثبت یا تمدید توکن Bearer"
                            aria-label="ثبت یا تمدید توکن"
                          >
                            <KeyRound className="w-3.5 h-3.5 text-[var(--accent-emerald)]" />
                          </button>
                          <button
                            type="button"
                            onClick={() => openEdit(acc)}
                            className="p-2 rounded-xl glass-tile hover:border-[var(--accent-sky)]"
                            title="ویرایش اکانت"
                            aria-label="ویرایش اکانت"
                          >
                            <RefreshCw className="w-3.5 h-3.5 text-[var(--accent-sky)]" />
                          </button>
                          <button
                            type="button"
                            onClick={() => onDeleteAccount(acc.id)}
                            className="p-2 rounded-xl glass-tile hover:border-[var(--accent-rose)]"
                            title="حذف اکانت"
                            aria-label="حذف اکانت"
                          >
                            <Trash2 className="w-3.5 h-3.5 text-[var(--accent-rose)]" />
                          </button>
                        </div>
                      </td>
                    </tr>
                  );
                })}
              </tbody>
            </table>
          </div>
        )}
      </div>

      {/* Add/Edit Account Modal */}
      {modalOpen && (
        <div
          className="fixed inset-0 z-50 bg-black/55 backdrop-blur-sm flex items-center justify-center p-4"
          onKeyDown={(e) => e.key === "Escape" && setModalOpen(false)}
        >
          <form
            onSubmit={handleSubmitAccount}
            className="glass-strong rounded-3xl p-6 w-full max-w-lg flex flex-col gap-4"
          >
            <div className="flex items-center justify-between">
              <h3 className="text-base font-bold">
                {editId ? "ویرایش اکانت مفید" : "افزودن اکانت جدید مفید"}
              </h3>
              <button
                type="button"
                onClick={() => setModalOpen(false)}
                className="p-1.5 rounded-xl hover:bg-[var(--glass-bg-subtle)]"
                aria-label="بستن"
              >
                <X className="w-4 h-4" />
              </button>
            </div>

            <div className="grid grid-cols-2 gap-3">
              <div>
                <label className="block text-xs text-[var(--text-secondary)] mb-1">نام نمایشی اکانت</label>
                <input
                  required
                  value={title}
                  onChange={(e) => setTitle(e.target.value)}
                  className="glass-input w-full"
                  placeholder="مثلاً: اکانت ۱ - ایزی‌تریدر"
                />
              </div>
              <div>
                <label className="block text-xs text-[var(--text-secondary)] mb-1">گروه / نام کاربر</label>
                <input
                  value={ownerGroup}
                  onChange={(e) => setOwnerGroup(e.target.value)}
                  className="glass-input w-full"
                  placeholder="مثلاً: سبد اصلی"
                />
              </div>
            </div>

            <div>
              <label className="block text-xs text-[var(--text-secondary)] mb-1.5">انتخاب پنل کارگزاری مفید</label>
              <div className="grid grid-cols-3 gap-2">
                {(["easy_trader", "mofid_online", "hamrah_plus"] as const).map((p) => (
                  <button
                    key={p}
                    type="button"
                    onClick={() => setPanel(p)}
                    className={`py-2.5 px-3 rounded-xl text-xs font-bold border transition ${
                      panel === p
                        ? "border-[var(--accent-emerald)] bg-[var(--accent-emerald-soft)] text-[var(--accent-emerald)]"
                        : "border-[var(--glass-border)] bg-[var(--glass-bg-subtle)]"
                    }`}
                  >
                    {PANEL_META[p].label}
                  </button>
                ))}
              </div>
            </div>

            <div>
              <label className="block text-xs text-[var(--text-secondary)] mb-1">
                توکن Bearer (اختیاری؛ با AES-256-GCM رمزنگاری می‌شود)
              </label>
              <input
                type="password"
                value={rawToken}
                onChange={(e) => setRawToken(e.target.value)}
                className="glass-input w-full tabular"
                placeholder={editId ? "برای حفظ توکن قبلی خالی بگذارید" : "Bearer eyJhbGci..."}
              />
            </div>

            <div className="flex items-center gap-6 text-xs">
              <label className="flex items-center gap-2">
                <input
                  type="checkbox"
                  checked={activeToday}
                  onChange={(e) => setActiveToday(e.target.checked)}
                />
                فعال در صف امروز
              </label>
              <label className="flex items-center gap-2">
                <input
                  type="checkbox"
                  checked={activeTomorrow}
                  onChange={(e) => setActiveTomorrow(e.target.checked)}
                />
                فعال برای صف فردا
              </label>
            </div>

            {/* Per-account multi-symbol override */}
            <div className="glass-tile rounded-2xl p-3.5">
              <label className="flex items-center gap-2 text-xs font-semibold">
                <input
                  type="checkbox"
                  checked={useOverride}
                  onChange={(e) => setUseOverride(e.target.checked)}
                />
                ارسال نماد اختصاصی برای این اکانت (اجرای هم‌زمان چندنمادی)
              </label>
              {useOverride && (
                <div className="grid grid-cols-2 gap-2.5 mt-3">
                  <input
                    value={ovSymbol}
                    onChange={(e) => setOvSymbol(e.target.value)}
                    placeholder="نام نماد (فولاد)"
                    className="glass-input text-xs"
                  />
                  <input
                    value={ovIsin}
                    onChange={(e) => setOvIsin(e.target.value)}
                    placeholder="کد ISIN (IRO1FOLD0001)"
                    className="glass-input text-xs tabular"
                  />
                  <input
                    type="number"
                    value={ovPrice}
                    onChange={(e) => setOvPrice(Number(e.target.value))}
                    placeholder="قیمت"
                    className="glass-input text-xs tabular"
                  />
                  <input
                    type="number"
                    value={ovQty}
                    onChange={(e) => setOvQty(Number(e.target.value))}
                    placeholder="حجم"
                    className="glass-input text-xs tabular"
                  />
                </div>
              )}
            </div>

            <div className="flex justify-end gap-2 pt-2">
              <button
                type="button"
                onClick={() => setModalOpen(false)}
                className="px-4 py-2 rounded-xl text-xs font-semibold glass-tile"
              >
                انصراف
              </button>
              <button
                type="submit"
                className="px-5 py-2 rounded-xl text-xs font-bold text-white bg-gradient-to-l from-emerald-500 to-teal-500"
              >
                ذخیره اکانت
              </button>
            </div>
          </form>
        </div>
      )}

      {/* Quick Token Paste Modal */}
      {tokenModalAcc && (
        <div
          className="fixed inset-0 z-50 bg-black/55 backdrop-blur-sm flex items-center justify-center p-4"
          onKeyDown={(e) => e.key === "Escape" && setTokenModalAcc(null)}
        >
          <div className="glass-strong rounded-3xl p-6 w-full max-w-md flex flex-col gap-4">
            <div className="flex items-center justify-between">
              <h3 className="text-base font-bold">ثبت توکن امن · {tokenModalAcc.title}</h3>
              <button
                type="button"
                onClick={() => setTokenModalAcc(null)}
                className="p-1.5 rounded-xl hover:bg-[var(--glass-bg-subtle)]"
                aria-label="بستن"
              >
                <X className="w-4 h-4" />
              </button>
            </div>
            <p className="text-xs text-[var(--text-muted)]">
              توکن Bearer این پنل را وارد کنید. توکن به‌صورت رمزنگاری‌شده (AES-256-GCM) ذخیره شده و تایمر اعتبار ۶ ساعته (21600 ثانیه) آن فعال می‌شود.
            </p>
            <textarea
              rows={3}
              value={tokenInput}
              onChange={(e) => setTokenInput(e.target.value)}
              placeholder="eyJhbGciOiJSUzI1NiIs..."
              className="glass-input w-full tabular text-xs"
            />
            <div className="flex justify-end gap-2">
              <button
                type="button"
                onClick={() => setTokenModalAcc(null)}
                className="px-4 py-2 rounded-xl text-xs glass-tile"
              >
                انصراف
              </button>
              <button
                type="button"
                onClick={async () => {
                  await onUpdateToken(tokenModalAcc.id, tokenInput);
                  setTokenModalAcc(null);
                }}
                className="px-5 py-2 rounded-xl text-xs font-bold text-white bg-gradient-to-l from-emerald-500 to-teal-500"
              >
                ذخیره و شروع شمارش ۶ ساعته
              </button>
            </div>
          </div>
        </div>
      )}
    </div>
  );
};
