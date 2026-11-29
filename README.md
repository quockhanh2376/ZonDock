# ZonDock

Widget desktop gom trạng thái các coding agent (Claude Code, Codex CLI, Kiro CLI) vào một chỗ. Đặc tả và lộ trình: [ZonDock-Spec-va-Lo-trinh.md](ZonDock-Spec-va-Lo-trinh.md).

## Hiện có

| Crate | Vai trò |
|---|---|
| `crates/hub-core` | Schema sự kiện v1, reducer phiên, SQLite (chống trùng, revision, change log), config theo user |
| `crates/hub-api` | API loopback `127.0.0.1:4789`: `POST /v1/events`, `GET /v1/sessions`, `GET /v1/stream` (SSE), `GET /v1/health`. Binary `zondock-hub` chạy headless |
| `crates/zondock-ctl` | `zondock-ctl hook --agent claude-code`: đọc payload hook từ stdin, gửi sự kiện tới hub. Hub tắt thì vẫn thoát 0 |
| `src-tauri/` + `src/` | Widget Tauri 2 + React 19: nhúng hub trong cùng tiến trình, mỗi phiên agent là một thẻ, sắp theo chờ duyệt → xong chưa xem → xong → chạy → rảnh |

## Chạy thử

```bash
cargo test
npm install
npm test
```

Widget (cần Rust, Node 22 và WebView2 trên Windows):

```bash
npm run tauri dev
```

Đóng cửa sổ widget chỉ ẩn nó xuống khay hệ thống (tray); hub vẫn chạy để hook không mất sự kiện. Bấm icon ở tray để hiện/ẩn, chuột phải → **Thoát ZonDock** để tắt hẳn. Vị trí và kích thước cửa sổ được nhớ giữa các lần mở.

Hub chạy riêng, không giao diện (đừng chạy cùng lúc với widget vì cùng cổng 4789):

```bash
cargo run --bin zondock-hub
```

Lần chạy đầu, hub tạo `config.json` (cổng, token, hostId) trong `%APPDATA%\ZonDock` trên Windows hoặc `~/.config/zondock` trên Linux. Đổi thư mục bằng biến `ZONDOCK_HOME`.

## Nối agent

```bash
zondock-ctl hooks install --agent claude-code
zondock-ctl hooks install --agent codex
zondock-ctl hooks install --agent kiro
zondock-ctl doctor
```

| Agent | File được sửa | Trạng thái gửi lên widget |
|---|---|---|
| Claude Code | `~/.claude/settings.json` (thêm entry, giữ hook sẵn có, backup `settings.json.zondock-bak`) | chạy, chờ duyệt, xong, lỗi, rảnh |
| Codex CLI | `~/.codex/hooks.json` (cùng quy tắc). Codex chỉ chạy hook sau khi bạn duyệt (trust) trong Codex | chạy, chờ duyệt, xong, rảnh; có turn ID |
| Kiro CLI V3 | `~/.kiro/hooks/zondock.json` (file riêng của ZonDock). Chờ duyệt cần Kiro CLI 3.4+ | chạy, chờ duyệt, xong, rảnh |

`hooks uninstall --agent <a>` chỉ gỡ entry của ZonDock. Hub tắt thì sự kiện được giữ trong `spool.jsonl` và gửi lại (tối đa 24 giờ, 1000 sự kiện) ở lần hook kế tiếp.
