import React, { useEffect, useState } from "react";
import {
  Activity,
  Crosshair,
  Lock,
  Moon,
  Radio,
  Shield,
  Sun,
  Users,
  Wifi,
} from "lucide-react";
import * as api from "./api";
import { AccountsView } from "./components/AccountsView";
import { LiveLogsView } from "./components/LiveLogsView";
import { NetworkVaultView } from "./components/NetworkVaultView";
import { SniperDesk } from "./components/SniperDesk";
import type {
  Account,
  AppSettings,
  HostRttStatus,
  NtpSyncResult,
  OrderRequest,
  OrderResult,
  SaveAccountPayload,
  ScheduleConfig,
  WarmupMethod,
} from "./types";

type TabId = "sniper" | "accounts" | "logs" | "network";

const DEFAULT_SETTINGS: AppSettings = {
  ntp_server: "ir.pool.ntp.org",
  hamrah_order_from: "Atlas",
  default_dry_run: true,
  lock_enabled: false,
  warmup: {
    enabled: true,
    method: "HEAD",
    before_ms: 1500,
    timeout_ms: 900,
  },
};

function formatClock(offsetMs: number): string {
  const d = new Date(Date.now() + offsetMs);
  const hh = String(d.getHours()).padStart(2, "0");
  const mm = String(d.getMinutes()).padStart(2, "0");
  const ss = String(d.getSeconds()).padStart(2, "0");
  const ms = String(d.getMilliseconds()).padStart(3, "0");
  return `${hh}:${mm}:${ss}.${ms}`;
}

export default function App() {
  const [theme, setTheme] = useState<"dark" | "light">("dark");
  const [tab, setTab] = useState<TabId>("sniper");
  const [locked, setLocked] = useState(false);
  const [hasPassword, setHasPassword] = useState(false);
  const [pwdInput, setPwdInput] = useState("");
  const [pwdError, setPwdError] = useState("");

  const [accounts, setAccounts] = useState<Account[]>([]);
  const [logs, setLogs] = useState<OrderResult[]>([]);
  const [settings, setSettings] = useState<AppSettings>(DEFAULT_SETTINGS);
  const [ntpStatus, setNtpStatus] = useState<NtpSyncResult | null>(null);
  const [hostRtt, setHostRtt] = useState<HostRttStatus[]>([]);
  const [dryRun, setDryRun] = useState(true);
  const [armed, setArmed] = useState(false);
  const [busy, setBusy] = useState(false);
  const [banner, setBanner] = useState<{ kind: "ok" | "err"; text: string } | null>(null);
  const [clockText, setClockText] = useState("00:00:00.000");

  const showBanner = (kind: "ok" | "err", text: string) => {
    setBanner({ kind, text });
    setTimeout(() => setBanner(null), 4200);
  };

  useEffect(() => {
    document.documentElement.setAttribute("data-theme", theme);
  }, [theme]);

  // Smooth live millisecond clock
  useEffect(() => {
    const offset = ntpStatus?.offset_ms ?? 0;
    const id = setInterval(() => {
      setClockText(formatClock(offset));
    }, 45);
    return () => clearInterval(id);
  }, [ntpStatus?.offset_ms]);

  const loadBootstrap = async () => {
    if (!api.isTauri()) return;
    try {
      const state = await api.getBootstrapState();
      setLocked(state.locked);
      setHasPassword(state.has_password);
      setArmed(state.armed);
      setAccounts(state.accounts);
      setSettings(state.settings);
      setDryRun(state.settings.default_dry_run);
      setNtpStatus(state.ntp_status);
      setHostRtt(state.host_rtt);
      setLogs(state.logs);
    } catch (err) {
      showBanner("err", String(err));
    }
  };

  useEffect(() => {
    loadBootstrap();
    let unlisteners: Array<() => void> = [];
    api
      .subscribeEvents({
        onOrderLog: (log) => {
          setLogs((prev) => [log, ...prev].slice(0, 250));
        },
        onHostRtt: (hosts) => {
          setHostRtt(hosts);
        },
        onScheduleEvent: (ev) => {
          if (ev.type === "armed") {
            setArmed(true);
            showBanner(
              "ok",
              `زمان‌بند روی ${String(ev.target_time)} مسلح شد (${String(ev.total_accounts)} اکانت)`
            );
          } else if (ev.type === "finished") {
            setArmed(false);
            showBanner(
              "ok",
              ev.cancelled
                ? "زمان‌بند متوقف شد."
                : `ارسال پایان یافت: ${String(ev.succeeded)} موفق از ${String(ev.total_sent)} سفارش.`
            );
          }
        },
      })
      .then((list) => {
        unlisteners = list;
      });

    // Silent initial NTP sync on startup
    if (api.isTauri()) {
      api.syncNtp().then(setNtpStatus).catch(() => {});
    }

    return () => {
      unlisteners.forEach((u) => u());
    };
  }, []);

  const handleUnlock = async (e: React.FormEvent) => {
    e.preventDefault();
    try {
      const ok = await api.unlockApp(pwdInput);
      if (ok) {
        setPwdInput("");
        setPwdError("");
        await loadBootstrap();
      } else {
        setPwdError("رمز عبور اشتباه است.");
      }
    } catch (err) {
      setPwdError(String(err));
    }
  };

  const runAction = async (fn: () => Promise<void>) => {
    setBusy(true);
    try {
      await fn();
    } catch (err) {
      showBanner("err", String(err));
    } finally {
      setBusy(false);
    }
  };

  if (locked) {
    return (
      <div className="liquid-canvas flex items-center justify-center p-6">
        <form
          onSubmit={handleUnlock}
          className="glass-strong rounded-3xl p-8 w-full max-w-sm flex flex-col items-center gap-4 text-center"
        >
          <img
            src="/brand/logo.png"
            alt="لوگوی مفید اسنایپر"
            width={72}
            height={72}
            className="rounded-2xl shadow-lg"
          />
          <div>
            <h1 className="text-lg font-bold">مفید اسنایپر</h1>
            <p className="text-xs text-[var(--text-muted)] mt-1">
              برای باز کردن گاوصندوق اکانت‌ها رمز عبور را وارد کنید
            </p>
          </div>
          <input
            type="password"
            autoFocus
            value={pwdInput}
            onChange={(e) => setPwdInput(e.target.value)}
            placeholder="رمز عبور..."
            className="glass-input w-full text-center"
          />
          {pwdError && <div className="text-xs text-[var(--accent-rose)] font-semibold">{pwdError}</div>}
          <button
            type="submit"
            className="w-full py-2.5 rounded-2xl text-sm font-bold text-white bg-gradient-to-l from-emerald-500 to-teal-500"
          >
            ورود به برنامه
          </button>
        </form>
      </div>
    );
  }

  const activeTodayCount = accounts.filter((a) => a.active_today).length;
  const orbisRtt = hostRtt.find((h) => h.host_group === "orbis")?.rtt_ms;
  const gwRtt = hostRtt.find((h) => h.host_group === "apigateway")?.rtt_ms;

  const navItems: Array<{ id: TabId; label: string; icon: React.ReactNode; badge?: number }> = [
    { id: "sniper", label: "میز ارسال", icon: <Crosshair className="w-4 h-4" /> },
    { id: "accounts", label: "اکانت‌ها و صف", icon: <Users className="w-4 h-4" />, badge: accounts.length },
    { id: "logs", label: "گزارش زنده و لغو", icon: <Activity className="w-4 h-4" />, badge: logs.length },
    { id: "network", label: "شبکه و امنیت", icon: <Wifi className="w-4 h-4" /> },
  ];

  return (
    <div className="liquid-canvas flex h-full w-full p-3.5 gap-3.5">
      {/* macOS Liquid Glass Sidebar */}
      <aside className="w-60 shrink-0 glass-panel rounded-3xl p-4 flex flex-col justify-between">
        <div className="flex flex-col gap-5">
          {/* Brand Header */}
          <div className="flex items-center gap-3 px-1">
            <img
              src="/brand/logo.png"
              alt="لوگوی مفید اسنایپر"
              width={44}
              height={44}
              className="rounded-2xl shadow-md shrink-0"
            />
            <div className="min-w-0">
              <h1 className="text-sm font-bold truncate">مفید اسنایپر</h1>
              <p className="text-[11px] text-[var(--text-muted)] truncate">موتور سه‌پنله Rust</p>
            </div>
          </div>

          {/* Navigation */}
          <nav aria-label="منوی اصلی" className="flex flex-col gap-1.5">
            {navItems.map((item) => {
              const active = tab === item.id;
              return (
                <button
                  key={item.id}
                  type="button"
                  onClick={() => setTab(item.id)}
                  className={`w-full flex items-center justify-between px-3.5 py-2.5 rounded-2xl text-xs font-semibold transition ${
                    active
                      ? "bg-[var(--glass-bg-strong)] text-[var(--text-primary)] border border-[var(--glass-border)] shadow-sm"
                      : "text-[var(--text-secondary)] hover:bg-[var(--glass-bg-subtle)] border border-transparent"
                  }`}
                >
                  <span className="flex items-center gap-2.5">
                    <span className={active ? "text-[var(--accent-emerald)]" : ""}>{item.icon}</span>
                    {item.label}
                  </span>
                  {typeof item.badge === "number" && item.badge > 0 && (
                    <span className="text-[11px] tabular px-2 py-0.5 rounded-full bg-[var(--glass-bg-subtle)] text-[var(--text-muted)]">
                      {item.badge}
                    </span>
                  )}
                </button>
              );
            })}
          </nav>
        </div>

        {/* Bottom Controls: Dry-Run Switch + Theme + Lock */}
        <div className="flex flex-col gap-2.5">
          <div className="glass-tile rounded-2xl p-2.5">
            <div className="text-[11px] text-[var(--text-muted)] mb-1.5 px-1">حالت اجرای موتور</div>
            <div className="grid grid-cols-2 gap-1">
              <button
                type="button"
                onClick={() => setDryRun(true)}
                className={`py-1.5 rounded-xl text-xs font-bold transition ${
                  dryRun
                    ? "bg-[var(--accent-amber-soft)] text-[var(--accent-amber)]"
                    : "text-[var(--text-muted)]"
                }`}
              >
                شبیه‌ساز
              </button>
              <button
                type="button"
                onClick={() => setDryRun(false)}
                className={`py-1.5 rounded-xl text-xs font-bold transition ${
                  !dryRun
                    ? "bg-[var(--accent-emerald-soft)] text-[var(--accent-emerald)]"
                    : "text-[var(--text-muted)]"
                }`}
              >
                زنده (Live)
              </button>
            </div>
          </div>

          <div className="flex items-center gap-2">
            <button
              type="button"
              onClick={() => setTheme((t) => (t === "dark" ? "light" : "dark"))}
              className="flex-1 py-2 px-3 rounded-2xl glass-tile text-xs font-semibold flex items-center justify-center gap-1.5"
              aria-label="تغییر تم تیره و روشن"
            >
              {theme === "dark" ? <Sun className="w-3.5 h-3.5 text-amber-400" /> : <Moon className="w-3.5 h-3.5 text-sky-600" />}
              {theme === "dark" ? "تم روشن" : "تم تیره"}
            </button>
            {settings.lock_enabled && hasPassword && (
              <button
                type="button"
                onClick={() =>
                  runAction(async () => {
                    await api.lockApp();
                    setLocked(true);
                  })
                }
                className="p-2 rounded-2xl glass-tile"
                title="قفل کردن برنامه"
                aria-label="قفل کردن برنامه"
              >
                <Lock className="w-4 h-4 text-[var(--text-secondary)]" />
              </button>
            )}
          </div>
        </div>
      </aside>

      {/* Main Content Shell */}
      <div className="flex-1 min-w-0 flex flex-col gap-3.5 overflow-hidden">
        {/* Top Floating Telemetry Bar */}
        <header className="glass-panel rounded-3xl px-5 py-3 flex flex-wrap items-center justify-between gap-3 shrink-0">
          <div className="flex items-center gap-4">
            <div className="flex items-center gap-2">
              <span className="w-2.5 h-2.5 rounded-full bg-emerald-500 shadow-[0_0_10px_rgba(16,185,129,0.7)]" />
              <span className="text-lg font-bold tabular tracking-wide">{clockText}</span>
            </div>
            <span className="text-xs text-[var(--text-muted)] hidden sm:inline-flex items-center gap-1">
              <Radio className="w-3.5 h-3.5 text-[var(--accent-emerald)]" />
              {ntpStatus?.synced
                ? `NTP (${ntpStatus.offset_ms >= 0 ? `+${ntpStatus.offset_ms}` : ntpStatus.offset_ms}ms)`
                : "ساعت سیستم"}
            </span>
          </div>

          <div className="flex items-center gap-2.5 text-xs">
            <span className="px-3 py-1 rounded-full glass-tile font-semibold">
              صف امروز: <strong className="text-[var(--accent-emerald)]">{activeTodayCount}</strong> اکانت
            </span>
            <span className="px-3 py-1 rounded-full glass-tile hidden md:inline-flex items-center gap-1.5">
              Orbis: <strong className="tabular text-[var(--accent-sky)]">{orbisRtt ? `${orbisRtt}ms` : "--"}</strong>
            </span>
            <span className="px-3 py-1 rounded-full glass-tile hidden md:inline-flex items-center gap-1.5">
              ApiGW: <strong className="tabular text-[var(--accent-emerald)]">{gwRtt ? `${gwRtt}ms` : "--"}</strong>
            </span>
            {armed && (
              <span className="px-3 py-1 rounded-full bg-[var(--accent-rose-soft)] text-[var(--accent-rose)] font-bold flex items-center gap-1">
                <Shield className="w-3.5 h-3.5" />
                مسلح
              </span>
            )}
          </div>
        </header>

        {/* Feedback Banner */}
        {banner && (
          <div
            className={`rounded-2xl px-4 py-2.5 text-xs font-semibold border shrink-0 ${
              banner.kind === "ok"
                ? "bg-[var(--accent-emerald-soft)] border-[var(--accent-emerald)] text-[var(--accent-emerald)]"
                : "bg-[var(--accent-rose-soft)] border-[var(--accent-rose)] text-[var(--accent-rose)]"
            }`}
          >
            {banner.text}
          </div>
        )}

        {/* Active View */}
        <main className="flex-1 overflow-y-auto pl-1">
          {tab === "sniper" && (
            <SniperDesk
              accounts={accounts}
              settings={settings}
              dryRun={dryRun}
              armed={armed}
              ntpOffsetMs={ntpStatus?.offset_ms ?? 0}
              busy={busy}
              onFireNow={(order: OrderRequest, staggerMs: number) =>
                runAction(async () => {
                  const res = await api.fireNow(order, dryRun, staggerMs);
                  const ok = res.filter((r) => r.success).length;
                  showBanner("ok", `${ok} سفارش موفق از ${res.length} اکانت ثبت شد.`);
                  setTab("logs");
                })
              }
              onStartSchedule={(order: OrderRequest, config: ScheduleConfig) =>
                runAction(async () => {
                  await api.startSchedule(order, config);
                })
              }
              onStopSchedule={() =>
                runAction(async () => {
                  await api.stopSchedule();
                  setArmed(false);
                })
              }
              onWarmupNow={() =>
                runAction(async () => {
                  const hosts = await api.probeHostsRtt(
                    settings.warmup.method,
                    settings.warmup.timeout_ms
                  );
                  setHostRtt(hosts);
                  showBanner("ok", "گرم‌کردن غیرسفارشی هر دو سرور مفید انجام شد.");
                })
              }
            />
          )}

          {tab === "accounts" && (
            <AccountsView
              accounts={accounts}
              busy={busy}
              onSaveAccount={(payload: SaveAccountPayload) =>
                runAction(async () => {
                  const list = await api.saveAccount(payload);
                  setAccounts(list);
                  showBanner("ok", "اکانت با موفقیت ذخیره شد.");
                })
              }
              onUpdateToken={(accountId: string, token: string) =>
                runAction(async () => {
                  const list = await api.updateAccountToken(accountId, token);
                  setAccounts(list);
                  showBanner("ok", "توکن رمزنگاری و تایمر ۶ ساعته فعال شد.");
                })
              }
              onToggleQueue={(accountId: string, today: boolean, tomorrow: boolean) =>
                runAction(async () => {
                  const list = await api.setAccountDailyQueue(accountId, today, tomorrow);
                  setAccounts(list);
                })
              }
              onRollover={() =>
                runAction(async () => {
                  const list = await api.rolloverTomorrowQueue();
                  setAccounts(list);
                  showBanner("ok", "برنامه صف فردا به صف امروز منتقل شد.");
                })
              }
              onDeleteAccount={(accountId: string) =>
                runAction(async () => {
                  const list = await api.deleteAccount(accountId);
                  setAccounts(list);
                  showBanner("ok", "اکانت حذف شد.");
                })
              }
              onSeedDemo={() =>
                runAction(async () => {
                  const list = await api.seedDemoAccounts();
                  setAccounts(list);
                  showBanner("ok", "۲۰ اکانت نمونه در ۳ پنل مفید اضافه شد.");
                })
              }
            />
          )}

          {tab === "logs" && (
            <LiveLogsView
              logs={logs}
              busy={busy}
              onCancelOrder={(logId: string) =>
                runAction(async () => {
                  const msg = await api.cancelOrder(logId);
                  const fresh = await api.listOrderLogs();
                  setLogs(fresh);
                  showBanner("ok", msg);
                })
              }
              onCancelAll={() =>
                runAction(async () => {
                  const n = await api.cancelAllOrders();
                  const fresh = await api.listOrderLogs();
                  setLogs(fresh);
                  showBanner("ok", `${n} سفارش باز با موفقیت لغو شد.`);
                })
              }
              onRefreshRanks={() =>
                runAction(async () => {
                  const fresh = await api.refreshQueueRanks();
                  setLogs(fresh);
                  showBanner("ok", "رتبه صف سفارش‌های فعال به‌روزرسانی شد.");
                })
              }
              onClearLogs={() =>
                runAction(async () => {
                  await api.clearOrderLogs();
                  setLogs([]);
                })
              }
            />
          )}

          {tab === "network" && (
            <NetworkVaultView
              settings={settings}
              ntpStatus={ntpStatus}
              hostRtt={hostRtt}
              hasPassword={hasPassword}
              busy={busy}
              onSyncNtp={(server: string) =>
                runAction(async () => {
                  const res = await api.syncNtp(server);
                  setNtpStatus(res);
                  showBanner(res.synced ? "ok" : "err", res.detail);
                })
              }
              onProbeHosts={(method: WarmupMethod, timeoutMs: number) =>
                runAction(async () => {
                  const hosts = await api.probeHostsRtt(method, timeoutMs);
                  setHostRtt(hosts);
                  showBanner("ok", "تست RTT و گرم‌کردن غیرسفارشی انجام شد.");
                })
              }
              onSaveSettings={(s: AppSettings) =>
                runAction(async () => {
                  const saved = await api.saveSettings(s);
                  setSettings(saved);
                })
              }
              onSetPassword={(pwd: string, enable: boolean) =>
                runAction(async () => {
                  await api.setAppPassword(pwd, enable);
                  const fresh = await api.getBootstrapState();
                  setSettings(fresh.settings);
                  setHasPassword(fresh.has_password);
                })
              }
            />
          )}
        </main>
      </div>
    </div>
  );
}
