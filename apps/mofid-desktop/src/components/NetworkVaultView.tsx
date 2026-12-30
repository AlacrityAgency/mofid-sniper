import React, { useState } from "react";
import {
  Clock,
  Flame,
  Lock,
  Radio,
  ShieldCheck,
  Wifi,
} from "lucide-react";
import type {
  AppSettings,
  HostRttStatus,
  NtpSyncResult,
  WarmupMethod,
} from "../types";

interface Props {
  settings: AppSettings;
  ntpStatus: NtpSyncResult | null;
  hostRtt: HostRttStatus[];
  hasPassword: boolean;
  onSyncNtp: (server: string) => Promise<void>;
  onProbeHosts: (method: WarmupMethod, timeoutMs: number) => Promise<void>;
  onSaveSettings: (s: AppSettings) => Promise<void>;
  onSetPassword: (password: string, enableLock: boolean) => Promise<void>;
  busy: boolean;
}

export const NetworkVaultView: React.FC<Props> = ({
  settings,
  ntpStatus,
  hostRtt,
  hasPassword,
  onSyncNtp,
  onProbeHosts,
  onSaveSettings,
  onSetPassword,
  busy,
}) => {
  const [draft, setDraft] = useState<AppSettings>(settings);
  const [newPwd, setNewPwd] = useState("");
  const [lockEnabled, setLockEnabled] = useState(settings.lock_enabled);
  const [savedNotice, setSavedNotice] = useState("");

  const handleSave = async () => {
    await onSaveSettings(draft);
    setSavedNotice("تنظیمات با موفقیت ذخیره شد.");
    setTimeout(() => setSavedNotice(""), 2500);
  };

  const handleSaveSecurity = async () => {
    await onSetPassword(newPwd, lockEnabled);
    setNewPwd("");
    setSavedNotice("تنظیمات قفل امنیتی به‌روزرسانی شد.");
    setTimeout(() => setSavedNotice(""), 2500);
  };

  return (
    <div className="grid grid-cols-1 lg:grid-cols-2 gap-5 pb-4">
      {/* Live Host RTT & Warmup */}
      <section className="glass-panel rounded-3xl p-6 flex flex-col gap-4">
        <div className="flex items-center justify-between">
          <div>
            <h2 className="text-base font-bold flex items-center gap-2">
              <Wifi className="w-4 h-4 text-[var(--accent-sky)]" />
              سنجش شبکه و استخرهای ایزوله مفید
            </h2>
            <p className="text-xs text-[var(--text-muted)] mt-0.5">
              جداسازی کامل هسته Orbis (ایزی‌تریدر) از ApiGateway (مفید آنلاین و همراه پلاس)
            </p>
          </div>
          <button
            type="button"
            disabled={busy}
            onClick={() => onProbeHosts(draft.warmup.method, draft.warmup.timeout_ms)}
            className="px-3.5 py-2 rounded-xl text-xs font-bold bg-[var(--accent-sky-soft)] text-[var(--accent-sky)] hover:brightness-110"
          >
            تست RTT و گرم‌کردن
          </button>
        </div>

        <div className="grid grid-cols-1 gap-3">
          {hostRtt.length === 0 ? (
            <div className="glass-tile rounded-2xl p-4 text-xs text-[var(--text-muted)]">
              برای مشاهده پینگ زنده سرورهای Orbis و ApiGateway روی «تست RTT و گرم‌کردن» کلیک کنید.
            </div>
          ) : (
            hostRtt.map((h) => (
              <div
                key={h.host_group}
                className="glass-tile rounded-2xl p-4 flex items-center justify-between gap-3"
              >
                <div>
                  <div className="font-bold text-sm">{h.label_fa}</div>
                  <div className="text-[11px] text-[var(--text-muted)] mt-0.5">{h.detail}</div>
                </div>
                <span
                  className={`px-3 py-1.5 rounded-xl font-bold tabular text-xs ${
                    h.reachable
                      ? "bg-[var(--accent-emerald-soft)] text-[var(--accent-emerald)]"
                      : "bg-[var(--accent-rose-soft)] text-[var(--accent-rose)]"
                  }`}
                >
                  {h.rtt_ms !== null ? `${h.rtt_ms}ms` : "قطع"}
                </span>
              </div>
            ))
          )}
        </div>

        {/* Non-Order Warmup Config */}
        <div className="glass-tile rounded-2xl p-4 flex flex-col gap-3 mt-1">
          <div className="flex items-center justify-between">
            <span className="text-xs font-bold flex items-center gap-1.5">
              <Flame className="w-4 h-4 text-[var(--accent-amber)]" />
              تنظیمات گرم‌کن غیرسفارشی (بدون سفارش صوری)
            </span>
            <label className="flex items-center gap-2 text-xs">
              <input
                type="checkbox"
                checked={draft.warmup.enabled}
                onChange={(e) =>
                  setDraft({
                    ...draft,
                    warmup: { ...draft.warmup, enabled: e.target.checked },
                  })
                }
              />
              فعال
            </label>
          </div>

          <div className="grid grid-cols-3 gap-2.5">
            <div>
              <label className="block text-[11px] text-[var(--text-muted)] mb-1">متد HTTP</label>
              <select
                value={draft.warmup.method}
                onChange={(e) =>
                  setDraft({
                    ...draft,
                    warmup: { ...draft.warmup, method: e.target.value as WarmupMethod },
                  })
                }
                className="glass-input w-full text-xs tabular"
              >
                <option value="HEAD">HEAD</option>
                <option value="GET">GET</option>
                <option value="OPTIONS">OPTIONS</option>
              </select>
            </div>
            <div>
              <label className="block text-[11px] text-[var(--text-muted)] mb-1">فاصله قبل شلیک (ms)</label>
              <input
                type="number"
                value={draft.warmup.before_ms}
                onChange={(e) =>
                  setDraft({
                    ...draft,
                    warmup: { ...draft.warmup, before_ms: Number(e.target.value) },
                  })
                }
                className="glass-input w-full text-xs tabular"
              />
            </div>
            <div>
              <label className="block text-[11px] text-[var(--text-muted)] mb-1">تایم‌اوت (ms)</label>
              <input
                type="number"
                value={draft.warmup.timeout_ms}
                onChange={(e) =>
                  setDraft({
                    ...draft,
                    warmup: { ...draft.warmup, timeout_ms: Number(e.target.value) },
                  })
                }
                className="glass-input w-full text-xs tabular"
              />
            </div>
          </div>
        </div>
      </section>

      {/* NTP, Hamrah Protocol & Vault Security */}
      <section className="glass-panel rounded-3xl p-6 flex flex-col gap-5">
        {/* NTP Sync */}
        <div className="flex flex-col gap-3">
          <div className="flex items-center justify-between">
            <h2 className="text-base font-bold flex items-center gap-2">
              <Clock className="w-4 h-4 text-[var(--accent-emerald)]" />
              همگام‌سازی ساعت اتمی (NTP)
            </h2>
            <button
              type="button"
              disabled={busy}
              onClick={() => onSyncNtp(draft.ntp_server)}
              className="px-3.5 py-1.5 rounded-xl text-xs font-bold bg-[var(--accent-emerald-soft)] text-[var(--accent-emerald)]"
            >
              همگام‌سازی الان
            </button>
          </div>
          <div className="grid grid-cols-1 sm:grid-cols-2 gap-3">
            <div>
              <label className="block text-xs text-[var(--text-secondary)] mb-1">سرور NTP</label>
              <input
                value={draft.ntp_server}
                onChange={(e) => setDraft({ ...draft, ntp_server: e.target.value })}
                className="glass-input w-full text-xs tabular"
                placeholder="ir.pool.ntp.org"
              />
            </div>
            <div>
              <label className="block text-xs text-[var(--text-secondary)] mb-1">
                مقدار orderFrom همراه پلاس
              </label>
              <select
                value={draft.hamrah_order_from}
                onChange={(e) => setDraft({ ...draft, hamrah_order_from: e.target.value })}
                className="glass-input w-full text-xs tabular"
              >
                <option value="Atlas">Atlas (پیش‌فرض همراه پلاس)</option>
                <option value="Titan">Titan (در صورت نیاز سرور)</option>
              </select>
            </div>
          </div>
          {ntpStatus && (
            <div className="glass-tile rounded-xl px-3.5 py-2.5 text-xs flex items-center gap-2">
              <Radio className="w-3.5 h-3.5 text-[var(--accent-emerald)] shrink-0" />
              <span>{ntpStatus.detail}</span>
            </div>
          )}
          <div className="flex justify-end">
            <button
              type="button"
              disabled={busy}
              onClick={handleSave}
              className="px-4 py-2 rounded-xl text-xs font-bold text-white bg-gradient-to-l from-emerald-500 to-teal-500"
            >
              ذخیره تنظیمات شبکه و گرم‌کن
            </button>
          </div>
        </div>

        <hr className="border-[var(--glass-border)]" />

        {/* App Lock Security */}
        <div className="flex flex-col gap-3">
          <h3 className="text-sm font-bold flex items-center gap-2">
            <ShieldCheck className="w-4 h-4 text-[var(--accent-emerald)]" />
            قفل امنیتی نرم‌افزار و گاوصندوق توکن
          </h3>
          <p className="text-xs text-[var(--text-muted)]">
            تمام توکن‌های شما در دیتابیس محلی SQLite با الگوریتم AES-256-GCM رمزنگاری می‌شوند و هدر Bearer در تمام لاگ‌ها سانسور می‌گردد.
          </p>
          <label className="flex items-center gap-2 text-xs font-semibold">
            <input
              type="checkbox"
              checked={lockEnabled}
              onChange={(e) => setLockEnabled(e.target.checked)}
            />
            درخواست رمز عبور هنگام باز کردن نرم‌افزار
          </label>
          <div className="flex gap-2">
            <input
              type="password"
              value={newPwd}
              onChange={(e) => setNewPwd(e.target.value)}
              placeholder={hasPassword ? "رمز جدید (برای تغییر)" : "تعیین رمز عبور اختصاصی..."}
              className="glass-input flex-1 text-xs"
            />
            <button
              type="button"
              disabled={busy}
              onClick={handleSaveSecurity}
              className="px-4 py-2 rounded-xl text-xs font-bold glass-tile hover:border-[var(--accent-emerald)] flex items-center gap-1.5"
            >
              <Lock className="w-3.5 h-3.5" />
              اعمال امنیت
            </button>
          </div>
          {savedNotice && (
            <div className="text-xs font-semibold text-[var(--accent-emerald)]">{savedNotice}</div>
          )}
        </div>
      </section>
    </div>
  );
};
