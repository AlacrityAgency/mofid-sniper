import React, { useState } from "react";
import {
  Clock,
  Flame,
  Lock,
  Radio,
  ShieldCheck,
  Wifi,
} from "lucide-react";
import {
  PANEL_META,
  type AppSettings,
  type MofidPanel,
  type NtpSyncResult,
  type PanelWarmupConfig,
  type WarmupMethod,
  type WarmupStats,
} from "../types";

interface Props {
  settings: AppSettings;
  ntpStatus: NtpSyncResult | null;
  warmupStats: WarmupStats[];
  hasPassword: boolean;
  onSyncNtp: (server: string) => Promise<void>;
  onRunWarmup: (panel?: MofidPanel, config?: PanelWarmupConfig) => Promise<void>;
  onSaveSettings: (s: AppSettings) => Promise<void>;
  onSetPassword: (password: string, enableLock: boolean) => Promise<void>;
  busy: boolean;
}

export const NetworkVaultView: React.FC<Props> = ({
  settings,
  ntpStatus,
  warmupStats,
  hasPassword,
  onSyncNtp,
  onRunWarmup,
  onSaveSettings,
  onSetPassword,
  busy,
}) => {
  const [draft, setDraft] = useState<AppSettings>(settings);
  const [newPwd, setNewPwd] = useState("");
  const [lockEnabled, setLockEnabled] = useState(settings.lock_enabled);
  const [savedNotice, setSavedNotice] = useState("");

  const updatePanelWarmup = (panel: MofidPanel, patch: Partial<PanelWarmupConfig>) => {
    setDraft((prev) => ({
      ...prev,
      panel_warmups: prev.panel_warmups.map((w) =>
        w.panel === panel ? { ...w, ...patch } : w
      ),
    }));
  };

  const handleSave = async () => {
    await onSaveSettings(draft);
    setSavedNotice("تنظیمات گرم‌کن‌های اختصاصی و NTP ذخیره شد.");
    setTimeout(() => setSavedNotice(""), 2500);
  };

  const handleSaveSecurity = async () => {
    await onSetPassword(newPwd, lockEnabled);
    setNewPwd("");
    setSavedNotice("تنظیمات قفل امنیتی به‌روزرسانی شد.");
    setTimeout(() => setSavedNotice(""), 2500);
  };

  return (
    <div className="flex flex-col gap-5 pb-4">
      {/* 3 Dedicated Per-Panel Warmup Cards */}
      <section className="glass-panel rounded-3xl p-5 flex flex-col gap-4">
        <div className="flex flex-wrap items-center justify-between gap-2">
          <div>
            <h2 className="text-base font-bold flex items-center gap-2">
              <Flame className="w-4 h-4 text-[var(--accent-amber)]" />
              گرم‌کن اختصاصی هر پنل (بدون سفارش صوری) + پایش نرخ پاسخ و RTT
            </h2>
            <p className="text-xs text-[var(--text-muted)] mt-0.5">
              ایزی‌تریدر (Orbis) روی متد OPTIONS /core/api/v2/order و مفید آنلاین/همراه پلاس با هدر اختصاصی titan/atlas گرم می‌شوند
            </p>
          </div>
          <div className="flex gap-2">
            <button
              type="button"
              disabled={busy}
              onClick={() => onRunWarmup()}
              className="px-3.5 py-2 rounded-xl text-xs font-bold bg-[var(--accent-amber-soft)] text-[var(--accent-amber)]"
            >
              اجرای گرم‌کن همه پنل‌ها
            </button>
            <button
              type="button"
              disabled={busy}
              onClick={handleSave}
              className="px-4 py-2 rounded-xl text-xs font-bold text-white bg-gradient-to-l from-emerald-500 to-teal-500"
            >
              ذخیره تنظیمات
            </button>
          </div>
        </div>

        <div className="grid grid-cols-1 lg:grid-cols-3 gap-4">
          {draft.panel_warmups.map((wcfg) => {
            const stat = warmupStats.find((s) => s.panel === wcfg.panel);
            const meta = PANEL_META[wcfg.panel];
            return (
              <div key={wcfg.panel} className="glass-tile rounded-2xl p-4 flex flex-col gap-3">
                <div className="flex items-center justify-between">
                  <span className={`px-2.5 py-1 rounded-full text-xs font-bold ${meta.badgeClass}`}>
                    {meta.label} · {meta.host}
                  </span>
                  <label className="flex items-center gap-1.5 text-xs">
                    <input
                      type="checkbox"
                      checked={wcfg.enabled}
                      onChange={(e) => updatePanelWarmup(wcfg.panel, { enabled: e.target.checked })}
                    />
                    فعال
                  </label>
                </div>

                {/* Live Telemetry Readout */}
                <div className="rounded-xl bg-[var(--input-bg)] border border-[var(--glass-border)] p-3 text-xs">
                  {stat ? (
                    <div className="flex flex-col gap-1.5">
                      <div className="flex items-center justify-between">
                        <span className="text-[var(--text-muted)]">نرخ پاسخ‌دهی شبکه:</span>
                        <strong
                          className={`tabular ${
                            stat.response_rate_pct >= 80
                              ? "text-[var(--accent-emerald)]"
                              : "text-[var(--accent-rose)]"
                          }`}
                        >
                          {stat.response_rate_pct.toFixed(1)}% ({stat.succeeded}/{stat.total_requests})
                        </strong>
                      </div>
                      <div className="flex items-center justify-between">
                        <span className="text-[var(--text-muted)]">میانگین / کمترین RTT:</span>
                        <strong className="tabular">
                          {stat.avg_rtt_ms ?? "--"}ms / {stat.min_rtt_ms ?? "--"}ms
                        </strong>
                      </div>
                      <div className="text-[11px] text-[var(--text-muted)] truncate">{stat.detail}</div>
                    </div>
                  ) : (
                    <div className="text-[11px] text-[var(--text-muted)]">
                      برای سنجش نرخ پاسخ و گرم‌کردن سوکت این پنل دکمه تست را بزنید.
                    </div>
                  )}
                </div>

                <div className="grid grid-cols-2 gap-2">
                  <div>
                    <label className="block text-[11px] text-[var(--text-muted)] mb-1">متد HTTP</label>
                    <select
                      value={wcfg.method}
                      onChange={(e) =>
                        updatePanelWarmup(wcfg.panel, { method: e.target.value as WarmupMethod })
                      }
                      className="glass-input w-full text-xs tabular !py-1.5"
                    >
                      <option value="OPTIONS">OPTIONS (پیشنهادی)</option>
                      <option value="HEAD">HEAD</option>
                      <option value="GET">GET</option>
                    </select>
                  </div>
                  <div>
                    <label className="block text-[11px] text-[var(--text-muted)] mb-1">تعداد سوکت موازی</label>
                    <input
                      type="number"
                      min={1}
                      max={20}
                      value={wcfg.concurrent_probes}
                      onChange={(e) =>
                        updatePanelWarmup(wcfg.panel, { concurrent_probes: Number(e.target.value) })
                      }
                      className="glass-input w-full text-xs tabular !py-1.5"
                    />
                  </div>
                </div>

                <div>
                  <label className="block text-[11px] text-[var(--text-muted)] mb-1">مسیر اختصاصی Endpoint</label>
                  <input
                    value={wcfg.endpoint_path}
                    onChange={(e) => updatePanelWarmup(wcfg.panel, { endpoint_path: e.target.value })}
                    className="glass-input w-full text-xs tabular !py-1.5"
                  />
                </div>

                <div className="flex items-center justify-between pt-1">
                  <label className="flex items-center gap-1.5 text-[11px] text-[var(--text-secondary)]">
                    <input
                      type="checkbox"
                      checked={wcfg.use_auth_token}
                      onChange={(e) =>
                        updatePanelWarmup(wcfg.panel, { use_auth_token: e.target.checked })
                      }
                    />
                    ارسال با توکن اکانت
                  </label>
                  <button
                    type="button"
                    disabled={busy}
                    onClick={() => onRunWarmup(wcfg.panel, wcfg)}
                    className="px-3 py-1.5 rounded-xl text-[11px] font-bold bg-[var(--accent-sky-soft)] text-[var(--accent-sky)] flex items-center gap-1"
                  >
                    <Wifi className="w-3.5 h-3.5" />
                    تست این پنل
                  </button>
                </div>
              </div>
            );
          })}
        </div>
      </section>

      {/* NTP + Security */}
      <div className="grid grid-cols-1 lg:grid-cols-2 gap-5">
        <section className="glass-panel rounded-3xl p-5 flex flex-col gap-3">
          <div className="flex items-center justify-between">
            <h2 className="text-sm font-bold flex items-center gap-2">
              <Clock className="w-4 h-4 text-[var(--accent-emerald)]" />
              همگام‌سازی ساعت اتمی (NTP دستی و خودکار)
            </h2>
            <button
              type="button"
              disabled={busy}
              onClick={() => onSyncNtp(draft.ntp_server)}
              className="px-3 py-1.5 rounded-xl text-xs font-bold bg-[var(--accent-emerald-soft)] text-[var(--accent-emerald)]"
            >
              همگام‌سازی الان
            </button>
          </div>
          <div className="grid grid-cols-2 gap-3">
            <div>
              <label className="block text-xs text-[var(--text-secondary)] mb-1">آدرس سرور NTP</label>
              <input
                value={draft.ntp_server}
                onChange={(e) => setDraft({ ...draft, ntp_server: e.target.value })}
                className="glass-input w-full text-xs tabular"
                placeholder="ir.pool.ntp.org"
              />
            </div>
            <div>
              <label className="block text-xs text-[var(--text-secondary)] mb-1">orderFrom همراه پلاس</label>
              <select
                value={draft.hamrah_order_from}
                onChange={(e) => setDraft({ ...draft, hamrah_order_from: e.target.value })}
                className="glass-input w-full text-xs tabular"
              >
                <option value="Atlas">Atlas</option>
                <option value="Titan">Titan</option>
              </select>
            </div>
          </div>
          {ntpStatus && (
            <div className="glass-tile rounded-xl px-3 py-2 text-xs flex items-center gap-2">
              <Radio className="w-3.5 h-3.5 text-[var(--accent-emerald)] shrink-0" />
              <span>{ntpStatus.detail}</span>
            </div>
          )}
        </section>

        <section className="glass-panel rounded-3xl p-5 flex flex-col gap-3">
          <h2 className="text-sm font-bold flex items-center gap-2">
            <ShieldCheck className="w-4 h-4 text-[var(--accent-emerald)]" />
            قفل امنیتی و رمز عبور اختصاصی
          </h2>
          <label className="flex items-center gap-2 text-xs font-semibold">
            <input
              type="checkbox"
              checked={lockEnabled}
              onChange={(e) => setLockEnabled(e.target.checked)}
            />
            درخواست رمز عبور برای باز کردن ربات و تغییر تنظیمات
          </label>
          <div className="flex gap-2">
            <input
              type="password"
              value={newPwd}
              onChange={(e) => setNewPwd(e.target.value)}
              placeholder={hasPassword ? "رمز جدید..." : "تعیین رمز عبور..."}
              className="glass-input flex-1 text-xs"
            />
            <button
              type="button"
              disabled={busy}
              onClick={handleSaveSecurity}
              className="px-4 py-2 rounded-xl text-xs font-bold glass-tile hover:border-[var(--accent-emerald)] flex items-center gap-1.5"
            >
              <Lock className="w-3.5 h-3.5" />
              اعمال قفل
            </button>
          </div>
          {savedNotice && (
            <div className="text-xs font-semibold text-[var(--accent-emerald)]">{savedNotice}</div>
          )}
        </section>
      </div>
    </div>
  );
};
