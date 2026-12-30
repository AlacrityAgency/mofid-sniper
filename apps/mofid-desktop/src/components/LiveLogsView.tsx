import React, { useState } from "react";
import {
  Ban,
  CheckCircle2,
  RefreshCw,
  Trash2,
  XCircle,
  Activity,
} from "lucide-react";
import { PANEL_META, type OrderResult } from "../types";

interface Props {
  logs: OrderResult[];
  onCancelOrder: (logId: string) => Promise<void>;
  onCancelAll: () => Promise<void>;
  onRefreshRanks: () => Promise<void>;
  onClearLogs: () => Promise<void>;
  busy: boolean;
}

function formatNum(n: number): string {
  return new Intl.NumberFormat("fa-IR").format(n);
}

export const LiveLogsView: React.FC<Props> = ({
  logs,
  onCancelOrder,
  onCancelAll,
  onRefreshRanks,
  onClearLogs,
  busy,
}) => {
  const [filter, setFilter] = useState<"all" | "success" | "failed">("all");

  const filtered = logs.filter((l) => {
    if (filter === "success") return l.success;
    if (filter === "failed") return !l.success;
    return true;
  });

  const okCount = logs.filter((l) => l.success).length;
  const openCancellable = logs.filter((l) => l.success && !l.cancelled && l.broker_order_id).length;
  const avgRtt =
    logs.length > 0
      ? Math.round(logs.reduce((acc, l) => acc + l.rtt_ms, 0) / logs.length)
      : 0;

  return (
    <div className="flex flex-col gap-4 pb-4">
      {/* Header & Bulk Actions */}
      <div className="glass-panel rounded-3xl p-4 flex flex-wrap items-center justify-between gap-3">
        <div className="flex flex-wrap items-center gap-3">
          <div className="segmented-track">
            <button
              type="button"
              onClick={() => setFilter("all")}
              className={`segmented-item text-xs ${filter === "all" ? "active" : ""}`}
            >
              همه ({logs.length})
            </button>
            <button
              type="button"
              onClick={() => setFilter("success")}
              className={`segmented-item text-xs ${filter === "success" ? "active" : ""}`}
            >
              موفق ({okCount})
            </button>
            <button
              type="button"
              onClick={() => setFilter("failed")}
              className={`segmented-item text-xs ${filter === "failed" ? "active" : ""}`}
            >
              ردشده ({logs.length - okCount})
            </button>
          </div>
          {logs.length > 0 && (
            <span className="text-xs text-[var(--text-muted)]">
              میانگین RTT: <strong className="tabular text-[var(--text-primary)]">{avgRtt}ms</strong>
            </span>
          )}
        </div>

        <div className="flex flex-wrap items-center gap-2">
          <button
            type="button"
            disabled={busy || openCancellable === 0}
            onClick={onRefreshRanks}
            className="px-3.5 py-2 rounded-xl text-xs font-semibold glass-tile hover:border-[var(--accent-sky)] flex items-center gap-1.5"
          >
            <RefreshCw className="w-3.5 h-3.5 text-[var(--accent-sky)]" />
            استعلام رتبه صف
          </button>
          <button
            type="button"
            disabled={busy || openCancellable === 0}
            onClick={onCancelAll}
            className="px-3.5 py-2 rounded-xl text-xs font-bold bg-[var(--accent-rose-soft)] text-[var(--accent-rose)] hover:brightness-110 flex items-center gap-1.5"
          >
            <Ban className="w-3.5 h-3.5" />
            لغو همه سفارش‌های باز ({openCancellable})
          </button>
          <button
            type="button"
            disabled={busy || logs.length === 0}
            onClick={onClearLogs}
            className="p-2 rounded-xl glass-tile hover:border-[var(--accent-rose)]"
            title="پاک‌سازی جدول گزارش"
            aria-label="پاک‌سازی جدول گزارش"
          >
            <Trash2 className="w-4 h-4 text-[var(--text-muted)]" />
          </button>
        </div>
      </div>

      {/* Live Telemetry Table */}
      <div className="glass-panel rounded-3xl overflow-hidden">
        {filtered.length === 0 ? (
          <div className="py-16 px-6 text-center">
            <Activity className="w-10 h-10 text-[var(--text-muted)] mx-auto mb-3 opacity-60" />
            <div className="font-bold text-sm">گزارشی برای نمایش وجود ندارد</div>
            <p className="text-xs text-[var(--text-muted)] mt-1">
              پس از اجرای شبیه‌ساز یا ارسال واقعی، زمان دقیق ارسال، انحراف میلی‌ثانیه‌ای، RTT، رتبه صف و پاسخ واقعی سرور اینجا ثبت می‌شود.
            </p>
          </div>
        ) : (
          <div className="overflow-x-auto">
            <table className="w-full text-right text-xs">
              <thead>
                <tr className="border-b border-[var(--glass-border)] text-[var(--text-muted)]">
                  <th className="py-3 px-4 font-semibold">زمان ارسال</th>
                  <th className="py-3 px-3 font-semibold">انحراف / RTT</th>
                  <th className="py-3 px-3 font-semibold">اکانت و پنل</th>
                  <th className="py-3 px-3 font-semibold">سفارش</th>
                  <th className="py-3 px-3 font-semibold">رتبه صف</th>
                  <th className="py-3 px-3 font-semibold">وضعیت و پاسخ سرور</th>
                  <th className="py-3 px-4 font-semibold text-left">لغو</th>
                </tr>
              </thead>
              <tbody className="divide-y divide-[var(--glass-border)]">
                {filtered.map((item) => (
                  <tr key={item.id} className="hover:bg-[var(--glass-bg-subtle)] transition">
                    <td className="py-3 px-4">
                      <div className="font-bold tabular">{item.dispatched_at}</div>
                      {item.dry_run && (
                        <span className="text-[10px] text-[var(--accent-amber)] font-semibold">
                          شبیه‌ساز
                        </span>
                      )}
                    </td>
                    <td className="py-3 px-3">
                      <div className="tabular font-semibold">
                        Δ {item.delta_ms >= 0 ? `+${item.delta_ms}` : item.delta_ms}ms
                      </div>
                      <div className="tabular text-[11px] text-[var(--text-muted)]">
                        RTT: {item.rtt_ms}ms
                      </div>
                    </td>
                    <td className="py-3 px-3">
                      <div className="font-semibold">{item.account_title}</div>
                      <span
                        className={`inline-block mt-0.5 text-[10px] px-2 py-0.5 rounded-full font-semibold ${PANEL_META[item.panel].badgeClass}`}
                      >
                        {PANEL_META[item.panel].label}
                      </span>
                    </td>
                    <td className="py-3 px-3">
                      <div className="font-bold">
                        {item.symbol_name}{" "}
                        <span
                          className={
                            item.side === "buy"
                              ? "text-[var(--accent-emerald)]"
                              : "text-[var(--accent-rose)]"
                          }
                        >
                          ({item.side === "buy" ? "خرید" : "فروش"})
                        </span>
                      </div>
                      <div className="text-[11px] text-[var(--text-muted)] tabular">
                        {formatNum(item.quantity)} × {formatNum(item.price)}
                      </div>
                    </td>
                    <td className="py-3 px-3">
                      {item.queue_rank ? (
                        <div>
                          <span className="font-bold text-[var(--accent-sky)]">
                            نفر {formatNum(item.queue_rank)}
                          </span>
                          {item.queue_volume_ahead !== null && (
                            <div className="text-[11px] text-[var(--text-muted)]">
                              حجم جلو: {formatNum(item.queue_volume_ahead)}
                            </div>
                          )}
                        </div>
                      ) : (
                        <span className="text-[var(--text-muted)]">-</span>
                      )}
                    </td>
                    <td className="py-3 px-3 max-w-xs">
                      <div className="flex items-start gap-1.5">
                        {item.cancelled ? (
                          <Ban className="w-4 h-4 text-[var(--accent-amber)] shrink-0 mt-0.5" />
                        ) : item.success ? (
                          <CheckCircle2 className="w-4 h-4 text-[var(--accent-emerald)] shrink-0 mt-0.5" />
                        ) : (
                          <XCircle className="w-4 h-4 text-[var(--accent-rose)] shrink-0 mt-0.5" />
                        )}
                        <div>
                          <div className="font-medium leading-relaxed">
                            {item.cancelled ? "سفارش لغو شد" : item.message}
                          </div>
                          <div className="text-[10px] text-[var(--text-muted)] tabular">
                            HTTP {item.http_status}
                            {item.broker_order_id ? ` · ID: ${item.broker_order_id}` : ""}
                          </div>
                        </div>
                      </div>
                    </td>
                    <td className="py-3 px-4 text-left">
                      {item.success && !item.cancelled && item.broker_order_id ? (
                        <button
                          type="button"
                          disabled={busy}
                          onClick={() => onCancelOrder(item.id)}
                          className="px-2.5 py-1.5 rounded-lg text-[11px] font-bold bg-[var(--accent-rose-soft)] text-[var(--accent-rose)] hover:brightness-110"
                        >
                          لغو
                        </button>
                      ) : (
                        <span className="text-[11px] text-[var(--text-muted)]">-</span>
                      )}
                    </td>
                  </tr>
                ))}
              </tbody>
            </table>
          </div>
        )}
      </div>
    </div>
  );
};
