# ZonDock

Widget desktop gom trạng thái các coding agent (Claude Code, Codex CLI, Kiro CLI) vào một chỗ. Đặc tả và lộ trình: [ZonDock-Spec-va-Lo-trinh.md](ZonDock-Spec-va-Lo-trinh.md).

## Hiện có

| Crate | Vai trò |
|---|---|
| `crates/hub-core` | Schema sự kiện v1, reducer phiên, SQLite (chống trùng, revision, change log), config theo user |
| `crates/hub-api` | API loopback `127.0.0.1:4789`: `POST /v1/events`, `GET /v1/sessions`, `GET /v1/stream` (SSE), `GET /v1/health`. Binary `zondock-hub` chạy headless |
| `crates/zondock-ctl` | `zondock-ctl hook --agent claude-code`: đọc payload hook từ stdin, gửi sự kiện tới hub. Hub tắt thì vẫn thoát 0 |

## Chạy thử

```bash
cargo test
cargo run --bin zondock-hub
```

Lần chạy đầu, hub tạo `config.json` (cổng, token, hostId) trong `%APPDATA%\ZonDock` trên Windows hoặc `~/.config/zondock` trên Linux. Đổi thư mục bằng biến `ZONDOCK_HOME`.

Nối Claude Code bằng tay (lệnh `hooks install` sẽ có ở W4): trong `~/.claude/settings.json`, thêm cùng một lệnh cho các sự kiện `SessionStart`, `UserPromptSubmit`, `PermissionRequest`, `Notification`, `PostToolUse`, `Stop`, `StopFailure`, `SessionEnd`:

```json
{ "type": "command", "command": "zondock-ctl hook --agent claude-code" }
```
