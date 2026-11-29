import { useEffect, useState } from "react";
import { BellOff, CircleCheck, CircleX, LoaderCircle, Moon, ShieldAlert, type LucideIcon } from "lucide-react";
import { needsLook, type Session, type Status } from "./sessions.ts";
import type { AgentActions } from "./useAgents.ts";

const STATUS: Record<Status, { label: string; icon: LucideIcon; tone: string }> = {
  "waiting-permission": { label: "Chờ duyệt", icon: ShieldAlert, tone: "text-amber-600 dark:text-amber-400" },
  completed: { label: "Xong", icon: CircleCheck, tone: "text-emerald-600 dark:text-emerald-400" },
  error: { label: "Lỗi", icon: CircleX, tone: "text-red-600 dark:text-red-400" },
  running: { label: "Đang chạy", icon: LoaderCircle, tone: "text-sky-600 dark:text-sky-400" },
  idle: { label: "Rảnh", icon: Moon, tone: "text-zinc-500 dark:text-zinc-400" },
};

const SNOOZE_MINUTES = 15;

export const AGENT_NAMES: Record<string, string> = {
  "claude-code": "Claude Code",
  codex: "Codex CLI",
  kiro: "Kiro CLI",
  "claude-desktop": "Claude Desktop",
  antigravity: "Antigravity CLI",
};

const FOCUS_FAILED: Record<string, string> = {
  unavailable: "Cửa sổ đã đóng",
  denied: "Windows chặn đưa cửa sổ lên",
  unsupported: "Chưa hỗ trợ trên hệ điều hành này",
};

const clock = (iso: string) => new Date(iso).toLocaleTimeString([], { hour: "2-digit", minute: "2-digit" });

export function AgentCard({ session, now, actions }: { session: Session; now: Date; actions: AgentActions }) {
  const { label, icon: Icon, tone } = STATUS[session.status];
  const due = needsLook(session, now);
  const snoozed = session.unseen && !due;
  const app = session.windowHint?.windowId ? session.windowHint.app.replace(/\.exe$/i, "") : null;
  const [notice, setNotice] = useState<string | null>(null);
  useEffect(() => {
    if (!notice) return;
    const timer = setTimeout(() => setNotice(null), 4000);
    return () => clearTimeout(timer);
  }, [notice]);

  // Clicking a card opens the agent's window (spec §3 focus, user click only) and clears "Mới".
  const open = async () => {
    if (session.unseen) actions.markSeen(session);
    if (app) {
      const result = await actions.focus(session);
      if (result !== "window") setNotice(FOCUS_FAILED[result] ?? FOCUS_FAILED.unavailable);
    }
  };
  const hint = [app && `Mở cửa sổ ${app}`, session.unseen && "đánh dấu đã xem"].filter(Boolean).join(", ");
  return (
    <li className="flex items-center gap-2 rounded-lg border border-zinc-200 bg-white pr-2 dark:border-zinc-700 dark:bg-zinc-800">
      <button
        type="button"
        disabled={!hint}
        onClick={() => void open()}
        title={hint || undefined}
        className="flex min-w-0 flex-1 items-center gap-3 rounded-lg px-3 py-2 text-left enabled:cursor-pointer enabled:hover:bg-zinc-50 focus-visible:outline-2 focus-visible:outline-sky-500 dark:enabled:hover:bg-zinc-700/50"
      >
      <Icon
        aria-hidden
        className={`size-5 shrink-0 ${tone} ${session.status === "running" ? "motion-safe:animate-spin" : ""}`}
      />
      <div className="min-w-0 flex-1">
        <p className="truncate text-sm font-medium">
          {session.projectName ?? session.sessionId}
          {due && <span className="ml-2 text-xs font-semibold text-emerald-600 dark:text-emerald-400">Mới</span>}
        </p>
        <p className="truncate text-xs text-zinc-500 dark:text-zinc-400">
          {AGENT_NAMES[session.agentType] ?? session.agentType} · lượt {session.turnCount}
          {session.needsVerify && " · chưa xác minh"}
          {snoozed && session.snoozedUntil && ` · nhắc lúc ${clock(session.snoozedUntil)}`}
        </p>
        {notice && (
          <p role="status" className="truncate text-xs text-amber-600 dark:text-amber-400">
            {notice}
          </p>
        )}
      </div>
      <div className="text-right text-xs">
        <p className={`font-medium ${tone}`}>{label}</p>
        <time dateTime={session.updatedAt} className="text-zinc-500 dark:text-zinc-400">
          {clock(session.updatedAt)}
        </time>
      </div>
      </button>
      {due && (
        <button
          type="button"
          onClick={() => actions.snooze(session, SNOOZE_MINUTES)}
          aria-label={`Nhắc lại sau ${SNOOZE_MINUTES} phút`}
          title={`Nhắc lại sau ${SNOOZE_MINUTES} phút`}
          className="rounded p-1 text-zinc-500 hover:bg-zinc-100 hover:text-zinc-800 focus-visible:outline-2 focus-visible:outline-sky-500 dark:text-zinc-400 dark:hover:bg-zinc-700 dark:hover:text-zinc-100"
        >
          <BellOff aria-hidden className="size-4" />
        </button>
      )}
    </li>
  );
}
