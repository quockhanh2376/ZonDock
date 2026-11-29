import { CircleCheck, CircleX, LoaderCircle, Moon, ShieldAlert, type LucideIcon } from "lucide-react";
import type { Session, Status } from "./sessions.ts";

const STATUS: Record<Status, { label: string; icon: LucideIcon; tone: string }> = {
  "waiting-permission": { label: "Chờ duyệt", icon: ShieldAlert, tone: "text-amber-600 dark:text-amber-400" },
  completed: { label: "Xong", icon: CircleCheck, tone: "text-emerald-600 dark:text-emerald-400" },
  error: { label: "Lỗi", icon: CircleX, tone: "text-red-600 dark:text-red-400" },
  running: { label: "Đang chạy", icon: LoaderCircle, tone: "text-sky-600 dark:text-sky-400" },
  idle: { label: "Rảnh", icon: Moon, tone: "text-zinc-500 dark:text-zinc-400" },
};

const AGENT_NAMES: Record<string, string> = {
  "claude-code": "Claude Code",
  codex: "Codex CLI",
  kiro: "Kiro CLI",
  "claude-desktop": "Claude Desktop",
};

export function AgentCard({ session }: { session: Session }) {
  const { label, icon: Icon, tone } = STATUS[session.status];
  const time = new Date(session.updatedAt).toLocaleTimeString([], { hour: "2-digit", minute: "2-digit" });
  return (
    <li className="flex items-center gap-3 rounded-lg border border-zinc-200 bg-white px-3 py-2 dark:border-zinc-700 dark:bg-zinc-800">
      <Icon
        aria-hidden
        className={`size-5 shrink-0 ${tone} ${session.status === "running" ? "motion-safe:animate-spin" : ""}`}
      />
      <div className="min-w-0 flex-1">
        <p className="truncate text-sm font-medium">
          {session.projectName ?? session.sessionId}
          {session.unseen && <span className="ml-2 text-xs font-semibold text-emerald-600 dark:text-emerald-400">Mới</span>}
        </p>
        <p className="truncate text-xs text-zinc-500 dark:text-zinc-400">
          {AGENT_NAMES[session.agentType] ?? session.agentType} · lượt {session.turnCount}
          {session.needsVerify && " · chưa xác minh"}
        </p>
      </div>
      <div className="text-right text-xs">
        <p className={`font-medium ${tone}`}>{label}</p>
        <time dateTime={session.updatedAt} className="text-zinc-500 dark:text-zinc-400">
          {time}
        </time>
      </div>
    </li>
  );
}
