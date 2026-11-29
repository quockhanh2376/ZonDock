# ZonDock

Widget desktop gom trạng thái các coding agent (Claude Code, Codex CLI, Kiro CLI) vào một chỗ. Đặc tả và lộ trình: [ZonDock-Spec-va-Lo-trinh.md](ZonDock-Spec-va-Lo-trinh.md).

## Hiện có

| Crate | Vai trò |
|---|---|
| `crates/hub-core` | Schema sự kiện v1, reducer phiên, SQLite (chống trùng, revision, change log), config theo user |
| `crates/hub-api` | API loopback `127.0.0.1:4789`: `POST /v1/events`, `GET /v1/sessions`, `GET /v1/stream` (SSE), `GET /v1/health`. Binary `zondock-hub` chạy headless |
| `crates/zondock-ctl` | `zondock-ctl hook --agent claude-code`: đọc payload hook từ stdin, gửi sự kiện tới hub. Hub tắt thì vẫn thoát 0 |
| `src-tauri/` + `src/` | Widget Tauri 2 + React 19: nhúng hub trong cùng tiến trình, mỗi phiên agent là một thẻ, sắp theo chờ duyệt → xong chưa xem → xong → chạy → rảnh |

## Cài đặt (Windows)

Mỗi lần CI chạy trên `main` tạo bộ cài `ZonDock-setup` trong mục **Artifacts** của lượt chạy (tab Actions trên GitHub). Giải nén, chạy file `ZonDock_*_x64-setup.exe`. Bộ cài cho người dùng hiện tại, không cần quyền Administrator, cài vào `%LOCALAPPDATA%\ZonDock` cùng `zondock-ctl.exe`. Bộ cài chưa được ký nên Windows SmartScreen có thể cảnh báo ("More info" → "Run anyway").

Sau khi cài, nối Claude Code bằng bản `zondock-ctl` đã cài (thay hook cũ nếu trước đó cài từ `target\debug`):

```bash
& "$env:LOCALAPPDATA\ZonDock\zondock-ctl.exe" hooks install --agent claude-code
```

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

Đóng cửa sổ widget chỉ ẩn nó xuống khay hệ thống (tray); hub vẫn chạy để hook không mất sự kiện. Bấm icon ở tray để hiện/ẩn, chuột phải → **Thoát ZonDock** để tắt hẳn. Vị trí và kích thước cửa sổ được nhớ giữa các lần mở. Muốn ZonDock mở cùng Windows: chuột phải icon ở tray → tích **Khởi động cùng Windows** (mặc định tắt; nên bật từ bản đã cài, vì Windows sẽ chạy đúng file exe đang chạy lúc bật).

Hub chạy riêng, không giao diện (đừng chạy cùng lúc với widget vì cùng cổng 4789):

```bash
cargo run --bin zondock-hub
```

Lần chạy đầu, hub tạo `config.json` (cổng, token, hostId) trong `%APPDATA%\ZonDock` trên Windows hoặc `~/.config/zondock` trên Linux. Đổi thư mục bằng biến `ZONDOCK_HOME`.

**Bấm vào thẻ** để mở lại cửa sổ terminal/editor nơi bạn đã gửi prompt (Windows; mức cửa sổ, chưa chọn được tab) và tắt nhãn "Mới". Hook chụp cửa sổ lúc bạn gửi prompt, nên cần cài lại hook sau khi nâng cấp từ bản cũ.

## Nối agent

Cách dễ nhất: mở widget → bấm biểu tượng bánh răng → **Integrations** → **Cài** cho từng agent. Widget dùng `zondock-ctl.exe` nằm cạnh app. Hoặc dùng dòng lệnh:

```bash
zondock-ctl hooks install --agent claude-code
zondock-ctl hooks install --agent codex
zondock-ctl hooks install --agent kiro
zondock-ctl hooks install --agent antigravity
zondock-ctl doctor
```

| Agent | File được sửa | Trạng thái gửi lên widget |
|---|---|---|
| Claude Code | `~/.claude/settings.json` (thêm entry, giữ hook sẵn có, backup `settings.json.zondock-bak`) | chạy, chờ duyệt, xong, lỗi, rảnh |
| Codex CLI | `~/.codex/hooks.json` (cùng quy tắc). Codex chỉ chạy hook sau khi bạn duyệt (trust) trong Codex | chạy, chờ duyệt, xong, rảnh; có turn ID |
| Kiro CLI V3 | `~/.kiro/hooks/zondock.json` (file riêng của ZonDock). Chờ duyệt cần Kiro CLI 3.4+ | chạy, chờ duyệt, xong, rảnh |
| Antigravity CLI | `~/.gemini/config/hooks.json` (một mục tên `zondock`, giữ các hook khác, backup). Không có hook chờ duyệt | chạy, xong, lỗi, rảnh |

`hooks uninstall --agent <a>` chỉ gỡ entry của ZonDock. Hub tắt thì sự kiện được giữ trong `spool.jsonl` và gửi lại (tối đa 24 giờ, 1000 sự kiện) ở lần hook kế tiếp.
