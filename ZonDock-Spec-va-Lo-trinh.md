# ZonDock — Đặc tả kỹ thuật và lộ trình phát triển

**Bản thiết kế 1.0 · 29/11/2026.** Phạm vi gồm ứng dụng desktop, Local API, CLI bridge và kết nối remote. Mục 1–7 xác định thứ tự giao hàng và bài thử; mục 8–12 quy định hành vi để backend, UI và adapter triển khai cùng một hợp đồng. Các giá trị cấu hình và ví dụ phản hồi là thiết kế đề xuất cho v1.

**Quyết định phát hành:** đưa widget Windows 11 chạy với agent ngay trên máy trước. Sau mốc Win11 v1, kết nối Ubuntu Server vào widget đó, làm widget Ubuntu Desktop và tiếp đến là macOS. Thứ tự Ubuntu trước macOS là đề xuất dựa trên việc đã có VM Ubuntu trên ESXi để thử remote. Có thể đổi thứ tự hai nhánh desktop sau khi API v1 ổn định.

## 1. Phạm vi, lịch và điều kiện bàn giao

Ước tính cho một dev toàn thời gian quen Rust/Tauri, có AI hỗ trợ, có quyền cài agent trên máy thử và có máy Mac khi đến nhánh macOS. Tuần tính từ khi bắt đầu dev. Các khoảng bao gồm thời gian tích hợp và thử trên OS trong phạm vi từng dòng. Không coi lịch dự kiến là kết quả đã đo.

Phạm vi agent: chỉ Claude Code, Codex CLI và Antigravity CLI. Agent khác (vd. Kiro) bổ sung sau nếu cần.

| Bản giao | Thời lượng | Mốc lũy kế nếu làm tuần tự | Người dùng làm được gì |
|---|---:|---:|---|
| Win11 prototype | 3–5 ngày | Tuần 1 | Một phiên Claude Code gửi hook, hiện trên widget. Có kết quả thử focus và toast trên máy thật. |
| Win11 MVP | Nằm trong lịch Win11 | Tuần 2–3 | Nhiều phiên Claude Code, Codex CLI, Antigravity CLI cùng lên một widget, mỗi agent được ghi rõ các trạng thái hỗ trợ. |
| Win11 v1 local | Tổng 4–5 tuần từ đầu | Tuần 4–5 | Cài, nâng cấp, gỡ, tự khởi động, tray, light/dark, snooze, khôi phục, focus theo đích đã xác minh. |
| Ubuntu Server → widget Win11 | Thêm 1–2 tuần | Tuần 5–7 | Widget Win11 đọc các phiên trên VM Ubuntu đang chạy daemon Go của MuDo qua Tailscale hoặc SSH. |
| Ubuntu Desktop | Thêm 2–3 tuần | Tuần 7–10 | Gói desktop cài được trên Ubuntu LTS đã chọn. Có kết quả riêng cho Wayland và X11 ở bản Ubuntu có hai loại phiên. |
| macOS Desktop | Thêm 2–3 tuần | Tuần 9–13 | Bản Apple silicon có widget và CLI bridge, kiểm thử Terminal.app và một editor. Phát hành công khai phụ thuộc tài khoản ký và notarization. |

Các mốc trên bao gồm ba CLI cho Win11 và kiểm thử lại từng CLI có bản phù hợp trên hai desktop sau. Cline, Gemini CLI, daemon Ubuntu thuần Rust, Accounts/cswap và iPhone có backlog riêng ở mục 6. Chỉ ước lượng các phần đó sau khi xác nhận các phiên bản, hành vi cần giữ và dữ liệu mẫu. Thời gian chờ thiết bị hoặc tài khoản ký có thể kéo dài ngày phát hành.

## 2. Chuyển phần nào từ MuDo

| Nguồn gốc | Công việc trong ZonDock | Cách xác nhận |
|---|---|---|
| MuDo server/ — daemon Go mudod, hook, HTTP/SSE và chế độ fake | Chụp fixture đã bỏ dữ liệu riêng. Dùng daemon cũ làm mốc cho logic Claude và làm nguồn remote ban đầu | Ghim commit và phiên bản. So trạng thái sau từng sự kiện trên cùng bộ fixture, bao gồm chờ quyền, tiếp tục, kết thúc và ngắt kết nối |
| MuDo app/ — widget SwiftUI | Dựng lại widget bằng Tauri 2, React 19, TypeScript, Vite, Tailwind CSS 4 và lucide-react. Giữ cách ưu tiên phiên chờ, hoàn thành chưa xem và snooze | Dùng kịch bản từ mudod fake. Ghi sai khác có chủ đích, ví dụ mặc định ẩn nội dung prompt |
| Logic thuần Go/Swift đủ điều kiện | Dùng rust-anything analyze để chọn đơn vị, record đầu vào/đầu ra, viết Rust, build, diff rồi gate trên đơn vị đó | Chỉ đánh dấu tương đương trên các ca đã so. Swift bridge có giới hạn về kiểu và hàm hỗ trợ. GUI, focus và toast cần bài thử native |

MuDo có cổng hook 7878 và cổng đọc daemon 7879. ZonDock dùng cổng local riêng để hai ứng dụng có thể chạy cùng lúc. Tài liệu đối chiếu: [MuDo server](https://github.com/mvn-bachhuynh-dn/mudo/blob/main/server/README.md), [MuDo app](https://github.com/mvn-bachhuynh-dn/mudo/blob/main/app/README.md), [rust-anything](https://github.com/erkamyaman/rust-anything), [phạm vi Swift](https://github.com/erkamyaman/rust-anything/blob/main/skills/rust-anything/languages/swift.md).

## 3. Một hợp đồng sự kiện cho mọi nền tảng

Mỗi tài khoản desktop chạy một ZonDock host. CLI gọi zondock-ctl để chuyển payload nhà cung cấp thành sự kiện v1. Collector trong cùng tiến trình và client đọc SSE remote gọi cùng hàm ingest trong Rust. Mọi nguồn đi qua cùng bước kiểm tra, chống trùng và cập nhật trạng thái. UI nhận snapshot ban đầu và các thay đổi qua Tauri. Server Ubuntu có thể chạy headless, không phụ thuộc WebView.

| Đường dẫn local trên 127.0.0.1:4789 | Hợp đồng đề xuất |
|---|---|
| POST /v1/events | JSON có phiên bản. Sự kiện mới trả 201 sau khi lưu, gửi lại cùng ID và nội dung trả 200, trùng ID khác nội dung trả 409. Payload sai trả 400, token sai trả 401. |
| GET /v1/sessions | Snapshot kèm revision hiện tại. Phân biệt phiên agent và thông báo chỉ xác định được ứng dụng. |
| GET /v1/stream | SSE có revision tăng dần sau mỗi cập nhật. Nếu cursor đã hết hạn, client tải snapshot rồi tiếp tục từ revision của snapshot. |
| GET /v1/health | Trả phiên bản API và tình trạng hub. Không trả token, tên workspace hoặc nội dung cuộc trao đổi. |

Chọn một route ghi chính thức là /v1/events. Cấu hình hook, ví dụ, test và CLI dùng đúng route này. Endpoint /event trong bản nháp chưa phát hành nên chưa cần alias.

~~~json
{
  "schemaVersion": 1,
  "eventId": "evt-1042",
  "hostId": "zon-win11",
  "agentType": "claude-code",
  "sessionId": "session-72",
  "turnId": "turn-8",
  "scope": "session",
  "source": "hook",
  "status": "waiting-permission",
  "projectName": "ZonEndpoint",
  "windowHint": {"app": "WindowsTerminal", "title": "ZonEndpoint"},
  "timestamp": "2026-11-29T01:15:20Z"
}
~~~

- **Định danh:** khóa phiên là (hostId, agentType, sessionId). Remote dùng ID cấu hình ổn định, kể cả khi đổi tên hiển thị. PID, title và tên project chỉ là dữ kiện phụ. Sự kiện cấp ứng dụng dùng scope=application và không cần sessionId. Không tạo phiên giả cho toast.
- **Trạng thái:** running, waiting-permission, completed, error, idle. Completed nghĩa là lượt agent kết thúc theo tín hiệu nguồn; kết quả test hoặc task có thể cần kiểm tra riêng. Unseen, snoozed, offline và thời điểm đồng bộ là thuộc tính độc lập. Sự kiện muộn của lượt cũ không ghi đè lượt mới. Khi thiếu turnId hoặc thứ tự đáng tin, ghi nhận thông tin chưa xác định và giữ trạng thái mới nhất đã xác nhận.
- **Lưu và đồng bộ:** đề xuất SQLite theo tài khoản. Ghi ID sự kiện, trạng thái và revision trong một transaction. UI đăng ký nhận thay đổi trước khi tải snapshot, bỏ revision đã áp dụng và tải lại khi có khoảng trống. Sau restart, đánh dấu trạng thái đã lưu là cần xác minh tới khi có sự kiện mới.
- **Quyền truy cập:** API bind loopback. Token riêng mỗi tài khoản, kiểm tra Host/Origin, giới hạn body. WebView gọi các Tauri command được cấp quyền. Hook chỉ gửi metadata theo mặc định. Tạo timeout gửi ngắn và bảo đảm hub lỗi không chặn agent. Đo p50/p95 từ lúc hook khởi chạy đến lúc hub xác nhận trên Win11 thật; chỉ tiêu dưới 10 ms của bản nháp là giả thuyết cần đo.
- **Focus:** UI gửi session key, backend tra đích và xác minh cửa sổ còn thuộc đúng ứng dụng. Kết quả có thể là đúng tab, đúng cửa sổ, nhiều ứng viên hoặc chưa hỗ trợ. UI ghi rõ hành động tương ứng. Chỉ focus khi người dùng bấm.

## 4. Workspace và tổ chức nhánh Git

| Vị trí đề xuất | Trách nhiệm |
|---|---|
| crates/hub-core | Schema Rust, reducer, revision, lưu snapshot, quy tắc sắp xếp, unseen và snooze. Sinh hoặc kiểm tra type TypeScript từ cùng schema. |
| crates/hub-api và crates/zondock-ctl | HTTP loopback, SSE, CLI đọc stdin, ánh xạ payload và báo tình trạng cài hook qua lệnh doctor. |
| crates/hub-collectors | Hook theo agent, watcher theo phiên bản, client SSE từ mudod, bộ lọc notification. Khai báo khả năng thực tế của từng adapter. |
| crates/hub-os | Adapter Windows, macOS, Linux cho focus, thông tin cửa sổ và quyền native. Dependency theo target. |
| src-tauri và src/ | Host Tauri, tray, invoke/listen, autostart, lưu vị trí. React có AgentCard, TitleBar, useAgents, theme, compact mode và danh sách phiên. |
| tests/fixtures và tests/contract | Payload có version, kịch bản replay Go/Rust, test schema, upgrade và nối lại stream. |

Giữ **một main** cho schema, core và UI. Tạo các nhánh công việc feature/windows11, feature/ubuntu-remote, feature/ubuntu-desktop và feature/macos khi đến lịch. Chia mỗi nhánh thành các PR nhỏ theo bảng bên dưới, merge vào main sau khi đạt test. Bật tính năng riêng từng OS theo build target và capability phát hiện lúc chạy. Sau Win11 v1, lỗi Win11 tiếp tục được sửa từ main; nếu phải bảo trì bản đã giao thì tách release từ tag v1 tương ứng và đưa bản sửa trở lại main. Quy ước này tránh phải sửa cùng một lỗi state ở ba bản core.

## 5. Backlog Windows 11 — thứ tự thực hiện

| PR và thời điểm | Việc cần làm | Tiêu chí merge |
|---|---|---|
| W1 · tuần 1 | Ghim MuDo và rust-anything, thu fixture, dựng Tauri và core tối thiểu. Nối một hook Claude thật qua zondock-ctl đến một card | Hai prompt liên tiếp cùng session tạo hai lượt trên cùng dòng. Đóng hub giữa lượt không làm Claude lỗi |
| W2 · tuần 1 | Thử Win32 focus trên Windows Terminal, VS Code, cửa sổ minimize và tiêu đề trùng. Thử WinRT listener với nhận dạng gói, capability và yêu cầu quyền từ UI thread trên kiểu cài dự kiến | Ghi rõ đích nào chọn được tab/cửa sổ. Thử toast thật khi bật, tắt, thu hồi quyền và khi mở hai hội thoại. Nếu chỉ xác định được app, ghi đúng mức đó |
| W3 · tuần 2 | Hoàn thiện API v1, SQLite, session reducer và replay. Thêm adapter Codex CLI, Antigravity CLI. Ghi version CLI và loại tín hiệu nhận được | Hai Claude cùng repo và một Codex có ba dòng. Stop của subagent không kết thúc lượt cha. Gửi trùng, đến muộn và restart đều cho kết quả đúng |
| W4 · tuần 2–3 | Cài/gỡ hook có backup, merge cấu hình hiện có, kiểm tra đường dẫn có khoảng trắng. Hiển thị icon, project, agent, trạng thái, thời gian. Thêm thao tác focus và lựa chọn khi đích trùng | Cài hai lần chỉ có một hook. Gỡ xong giữ hook riêng của người dùng. Test Antigravity CLI interactive |
| W5 · tuần 3–4 | Widget luôn nổi, kéo thả, compact, tray, theme, âm thanh tùy chọn, snooze, vị trí cửa sổ và màn hình thay đổi DPI. Thứ tự chờ duyệt → xong chưa xem đến hạn nhắc → xong → chạy → idle | Thử hai màn hình, scale 125%/150%, dark/light, thao tác bàn phím và tắt animation. Có nhãn chữ cho trạng thái. Widget không tự lấy focus khi nhận event |
| W6 · tuần 4–5 | Đóng gói Win11 x64 với zondock-ctl, autostart tùy chọn, xử lý WebView2, nâng cấp và gỡ. Chọn NSIS hoặc MSI sau thử nghiệm W2. Chỉ đưa listener vào bản giao nếu hoạt động với gói đã chọn | Máy Win11 sạch cài được; chạy ba CLI, restart, sleep/resume và gỡ được. Khi listener không khả dụng, mục Claude Desktop hiển thị lý do và CLI vẫn chạy |

**Điều kiện phát hành Win11:** giao được W1–W6 cho các tính năng đã bật. Không chờ Ubuntu, Mac, Cline hoặc daemon Rust. Khi toast thiếu session ID, dòng chỉ hiển thị “Claude Desktop có thông báo”. Khi Windows chỉ cho focus cửa sổ đang chứa nhiều tab, nút ghi “Mở cửa sổ Terminal”. [Tài liệu listener Windows](https://learn.microsoft.com/en-us/windows/apps/develop/notifications/app-notifications/notification-listener).

## 6. Các nhánh sau Win11

| Nhánh | Các bước triển khai | Nghiệm thu và đường quay lại |
|---|---|---|
| **U1 · Ubuntu Server trên ESXi** | Cấu hình host ID, URL và token trên Win11. Đọc snapshot/sự kiện theo giao thức thực của mudod qua một luồng SSE cho mỗi server. Dùng Tailscale hiện có hoặc SSH tunnel. Backoff có giới hạn và đồng bộ lại khi reconnect. Giữ API ghi ZonDock ở loopback | Thử mudod fake rồi chạy Claude thật trên VM. Ngắt mạng, restart daemon, dùng hai host cùng session ID. Gỡ kết nối remote chỉ ảnh hưởng dòng của host đó. Bản Win local vẫn chạy |
| **U2 · Ubuntu Desktop** | Chọn một Ubuntu LTS amd64 cụ thể làm bản hỗ trợ đầu tiên. Build Tauri với WebKitGTK, tạo .deb kèm CLI. Hoàn thiện tray, autostart và hook theo user. Thử GNOME Wayland trước, X11 ở môi trường hỗ trợ. Với X11, kiểm tra window ID/PID. Với Wayland, thử activation theo khả năng compositor và ứng dụng đích | Cài .deb trên VM desktop sạch; thử mất tray, thiếu đích focus, đổi scale và logout/login. Nếu compositor từ chối focus hoặc always-on-top, UI cung cấp cách mở widget/cửa sổ phù hợp. Kiểm tra terminal nội bộ và editor thực tế. [Wayland activation](https://wayland.app/protocols/xdg-activation-v1) |
| **M1 · macOS Desktop** | Build app Apple silicon, bundle CLI ở vị trí ổn định, làm menu bar và khôi phục widget. Dùng adapter AppKit/Automation cho Terminal.app và editor đã chọn; yêu cầu quyền đúng lúc người dùng bấm chức năng. Thử ứng dụng song song với MuDo trong profile test để tránh hook báo hai lần | Thử máy Mac thật với quyền cho phép, từ chối và thu hồi, nhiều cửa sổ cùng workspace, sleep/wake. Kiểm tra .app/.dmg, nâng cấp giữ cấu hình. Trước phát hành công khai, ký và notarize gói phân phối. Intel/universal chỉ đưa vào danh sách hỗ trợ sau khi chạy thử |
| **R2 · daemon Ubuntu thuần Rust, tùy chọn** | Chuyển logic Go theo đơn vị có fixture; bổ sung tiến trình headless và systemd user unit. Chạy song song ở cổng khác với dữ liệu thử, so snapshot, auth, SSE và hành vi hook. Kiểm tra cswap/iPhone nếu server có client phụ thuộc | Chỉ đổi một VM thử khi không còn sai khác ngoài danh sách đã duyệt. Lưu cấu hình và cách khôi phục daemon Go; quay lại bằng đổi URL nguồn hoặc khôi phục user unit cũ |
| **A2 · agent mở rộng** | Gemini CLI ưu tiên hook chính thức của phiên bản thử. Cline ưu tiên hook nếu có; chỉ dùng notify watcher sau khi xác minh profile VS Code, schema state và task ID. Claude Desktop trên macOS/Ubuntu cần nguồn tín hiệu riêng đã kiểm chứng | Mỗi adapter có fixture, trường hợp version lạ và bài thử app thật. Với watcher, thử file ghi dở, đổi tên, nhiều workspace. Lỗi một collector được cô lập. Thêm agent không đổi API v1 |
| **Các tính năng MuDo khác** | Lập danh sách nhu cầu Accounts/cswap, client iPhone, editor/tab code-server, tmux pane, và các distro Linux khác. Chọn phạm vi từng bản sau dựa trên môi trường sử dụng | Giữ daemon Go cho client còn phụ thuộc. Chỉ công bố hỗ trợ một tổ hợp OS/agent/terminal sau khi có kết quả test tương ứng |

Ubuntu Server có thể theo dõi qua laptop ngay sau U1, kể cả khi VM không cài giao diện đồ họa. U2 chỉ cần thiết khi anh muốn đặt widget trực tiếp trên màn hình Ubuntu.

## 7. Kiểm thử, phát hành và phân công

| Phạm vi | Bài thử bắt buộc | Bằng chứng khi giao |
|---|---|---|
| Core/API dùng chung | Dữ liệu trùng, sự kiện muộn, hai host cùng ID phiên, khác biệt turn/session, schema cũ, snapshot đua với stream, restart lúc ghi | Fixture đã ẩn dữ liệu riêng và kết quả CI. Thay đổi schema phải chạy lại consumer cũ |
| Agent/hook | Gửi prompt, chờ duyệt nếu agent hỗ trợ, tiếp tục, kết thúc, hủy, hai session song song, hub tắt | Bảng agent/version/OS và danh sách sự kiện quan sát thực. Test hook không thay đổi quyết định duyệt |
| Native/UI | Click đúng đích, từ chối quyền, ứng dụng đã đóng, title trùng, nhiều màn hình, widget không lấy focus khi có cập nhật | Kết quả trên OS thật, ghi rõ mức hỗ trợ app/window/tab và fallback |
| Cài đặt | Clean install, upgrade từ bản trước, gỡ với config có hook người dùng. Kiểm tra phát hiện cổng bận, SQLite migration, khởi động lại | Gói cài, CLI đi kèm, checksum, ghi chú phiên bản và quy trình quay lại bản cũ sau khi sao lưu cấu hình/database |
| Vận hành | Đo cold start, RAM idle, p50/p95 hook và thời gian từ event tới card khi chạy đồng thời 10 session. Thử offline/online remote | Ghi máy, build, số mẫu và kết quả để so hồi quy giữa các release |

Nếu dùng nhiều coding agent để triển khai, một người phụ trách schema/API và merge. Sau khi chốt fixture, tách phần core/replay, adapter CLI, Win32/WinRT và widget thành các PR độc lập. Người tích hợp chạy lại kịch bản đầu-cuối trên Windows trước khi gắn tag. Việc chia agent không làm giảm thời gian cần để thử máy thật và gói cài.

**Bản demo cuối tuần đầu:** trên laptop Win11, mở Claude Code, gửi prompt, quan sát card chuyển trạng thái và bấm về terminal. Sau đó thử hai cửa sổ cùng tên và hai hội thoại Claude Desktop. Kết quả ba bài này quyết định nhãn hành động trên card, mức hỗ trợ Desktop và lựa chọn bộ cài cho các tuần còn lại.

**Tài liệu dùng khi triển khai:** [Đóng gói Tauri](https://v2.tauri.app/distribute/), [Claude Code hooks](https://code.claude.com/docs/en/hooks), [Codex hooks](https://developers.openai.com/codex/hooks/), [Antigravity hooks](https://antigravity.google/docs/hooks).

## 8. Hợp đồng dữ liệu v1

Rust sở hữu mô hình và validation. Mã TypeScript dùng type sinh từ schema hoặc được kiểm tra bằng cùng fixture trong CI. Tên trường JSON dùng camelCase, giá trị enum dùng kebab-case. Adapter chuyển payload gốc trước khi đưa vào hub.

| Trường | Kiểu và ràng buộc |
|---|---|
| schemaVersion, eventId | Số nguyên bằng 1; ID dạng chuỗi tối đa 128 ký tự. CLI tạo ID một lần và dùng lại khi retry. |
| hostId, agentType | Chuỗi bắt buộc. Host local dùng ID bền vững theo bản cài. Với remote, connector gán ID theo cấu hình host trên desktop. |
| scope, sessionId, turnId | scope nhận session hoặc application. Session bắt buộc có sessionId; turnId tùy khả năng nguồn. Application bỏ cả hai. |
| source | hook, file-watcher, os-notification hoặc remote-stream. Tách nguồn quan sát khỏi host chứa phiên. |
| status | Bắt buộc với session, dùng enum ở mục 3. Application có eventKind=notification và bỏ status. |
| timestamp, sourceSequence | timestamp ở UTC theo RFC 3339. sourceSequence tùy chọn, là số nguyên không âm do nguồn cấp, chỉ so trong cùng chuỗi sự kiện của nguồn. |
| projectName, message, windowHint | Tùy chọn. message chỉ lưu khi người dùng bật. windowHint là object gồm app và các gợi ý có thật như title hoặc paneId. Các chuỗi hiển thị là văn bản thuần. |

**Ví dụ thông báo Claude Desktop khi thiếu định danh hội thoại**

~~~json
{"schemaVersion":1,"eventId":"toast-93","hostId":"zon-win11","agentType":"claude-desktop","scope":"application","source":"os-notification","eventKind":"notification","timestamp":"2026-11-29T02:00:00Z"}
~~~

**Reducer xử lý một lượt**

| Dữ kiện adapter xác nhận | Thay đổi trạng thái và UI |
|---|---|
| Bắt đầu lượt mới | Đặt running và turnId mới. Xóa cờ nhắc của lượt trước. |
| Chờ người dùng duyệt | Đặt waiting-permission. Hiển thị thao tác mở agent. Việc duyệt thực hiện trong agent gốc. |
| Tiếp tục sau duyệt | Trở lại running khi có tín hiệu tiếp tục cho cùng lượt. |
| Lượt chính dừng hoặc báo lỗi | Đặt completed hoặc error theo tín hiệu. Đặt unseen cho lượt mới kết thúc. Subagent dừng chỉ tác động đối tượng có định danh tương ứng. |
| Người dùng xem hoặc snooze | Cập nhật seen/snoozedUntil theo lượt. Hết snooze thì xét lại chính sách nhắc. |
| Mất nguồn, sự kiện cũ hoặc mơ hồ | Ghi lý do và thời điểm quan sát. Giữ trạng thái cuối đã xác nhận. Một đợt đồng bộ mới có thể xác nhận lại các phiên. |

## 9. API, IPC và lưu trữ

**Giao dịch ghi.** Xác thực trước khi xử lý. Giới hạn body đề xuất 32 KiB. Tính fingerprint từ các trường của sự kiện sau khi chuẩn hóa. Trong cùng một transaction, kiểm tra khóa (hostId, eventId), lưu fingerprint, cập nhật session và ghi thay đổi cần phát. Sau commit mới thông báo subscriber. Cùng ID và cùng fingerprint trả lại revision ban đầu; rollback phải cho phép gửi lại.

| Trường hợp | HTTP | Body mẫu |
|---|---:|---|
| Ghi thành công | 201 | `{"result":"accepted","revision":42}` |
| Retry đã ghi | 200 | `{"result":"duplicate","revision":42}` |
| Sai schema / thiếu trường | 400 | `{"error":{"code":"invalid_event","field":"sessionId"}}` |
| Chưa xác thực / xung đột ID | 401 / 409 | error.code bằng unauthorized hoặc event_id_conflict |
| Body quá lớn / hub chưa ghi được | 413 / 503 | error.code bằng payload_too_large hoặc unavailable |

**Đọc và bắt kịp thay đổi.** Snapshot chứa revision, sessions, notifications và hosts lấy từ cùng một lần đọc nhất quán. SSE nhận Last-Event-ID, phát id bằng revision và một batch thay đổi theo từng transaction. Client bỏ revision trùng. Nếu cursor cũ hơn lịch sử còn lưu, server trả 409 với code snapshot_required trước khi mở stream. Client tải lại snapshot rồi kết nối bằng revision mới. Khi người dùng lần đầu mở widget, UI dùng cùng nguyên tắc qua IPC.

| Tauri command / event đề xuất | Hành vi |
|---|---|
| get_snapshot / hub_changed | Lấy snapshot ban đầu. Event mang revision và thay đổi. Nếu hụt revision, gọi lại get_snapshot. |
| focus_session | Nhận khóa phiên. Trả tab, window, ambiguous, unavailable hoặc denied kèm nhãn hiển thị. Đích remote cần ánh xạ đến terminal/editor mở trên desktop. |
| mark_seen / snooze_turn | Tham số có khóa phiên và turnId khi biết. Chỉ thay thuộc tính của lượt còn khớp; UI tải lại nếu người dùng vừa bấm vào lượt hết hiệu lực. |
| get_capabilities / set_preferences | Trả khả năng theo agent, phiên bản, OS và tình trạng quyền. Lưu theme, âm thanh, thời gian snooze và chính sách hiển thị nội dung. |

**SQLite.** Dùng bảng hosts cho danh tính máy, sessions cho trạng thái hiện tại, notifications cho thông báo cấp app, event_receipts cho chống trùng, changes cho replay theo revision, preferences cho tùy chọn và schema_migrations cho phiên bản DB. Chỉ mục chính của sessions là (host_id, agent_type, session_id). Lưu metadata thay cho payload gốc. Đề xuất giữ changes 7 ngày và receipts 30 ngày; CLI chỉ retry sự kiện trong tối đa 24 giờ. Dọn theo lô nhỏ. Khi khôi phục DB từ bản sao, đổi stream epoch để client nhận biết phải tải lại snapshot; cursor lưu cả epoch và revision. Trên SSE mã hóa id dạng epoch/revision, trong UI hiển thị revision dạng số. Health, snapshot và phản hồi ghi đều cung cấp epoch qua header X-ZonDock-Epoch.

**Cấu hình và bí mật.** Tách preferences khỏi token. Lưu khóa truy cập bằng kho thông tin xác thực của OS khi khả dụng. Trên server headless dùng file quyền riêng cho user chạy daemon. Check token đối với cả API đọc và ghi; health chỉ có trạng thái tối thiểu. CLI tra endpoint/token từ cấu hình theo user. Cổng bận phải báo qua doctor và có tùy chọn đổi cổng đồng bộ cho CLI, tuyệt đối không âm thầm gửi sự kiện tới tiến trình lạ. Log mặc định gồm mã lỗi, agent và phiên bản, bỏ token, prompt, câu trả lời và đường dẫn đầy đủ.

## 10. CLI, adapter và trải nghiệm sử dụng

| Lệnh dự kiến | Hợp đồng triển khai |
|---|---|
| zondock-ctl hook --agent claude-code | Đọc payload của nhà cung cấp, lọc trường cho phép, gửi local API. Adapter Codex/Antigravity chọn bằng cùng cờ. Không in nội dung vào stdout của hook. Khi hub offline, hook kết thúc phù hợp với hợp đồng theo dõi của nhà cung cấp. |
| zondock-ctl doctor | Kiểm tra hub, xác thực, quyền đọc cấu hình, phiên bản adapter, hook đã đăng ký và lần thấy sự kiện gần nhất. Lệnh chẩn đoán trả mã lỗi khi kiểm tra thất bại. |
| zondock-ctl hooks install / uninstall --agent | Cập nhật đúng entry do ZonDock quản lý; backup và ghi file cấu hình bằng thay thế nguyên tử. Nếu cấu hình lỗi hoặc bị sửa đồng thời, giữ bản gốc và báo chẩn đoán. |

Adapter khai báo bảng khả năng theo phiên bản: bắt đầu lượt, kết thúc lượt, chờ duyệt, nhận dạng phiên, nhận dạng cửa sổ/tab. Mỗi adapter kèm fixture tối thiểu cho từng tín hiệu đã bật. Phiên bản chưa xác minh hiện trong màn hình chẩn đoán. Hook không có turn ID dùng ID nội bộ chỉ khi có ranh giới lượt rõ ràng, không so ID tự sinh giữa các nguồn.

Widget có bốn trạng thái màn hình cần thiết kế: chưa kết nối agent, có phiên đang chạy, có phiên cần chú ý, nguồn đã offline. Hiển thị icon kèm tên agent, project, host nếu có nhiều máy, nhãn trạng thái và thời điểm cập nhật. Màn hình cài đặt có Integrations, Remote hosts và Appearance. Mục Integrations đưa tới doctor và hiển thị riêng tình trạng đã cài hook, đã nhận event, đã cấp quyền. Đóng cửa sổ đưa app về tray khi tùy chọn chạy nền bật; Quit dừng host và giải phóng cổng.

## 11. Build, kiểm thử và phát hành

- **Mỗi PR:** kiểm tra định dạng Rust, clippy, cargo test cho core/API, typecheck frontend, test reducer và snapshot/SSE. Chạy contract fixture trên cả producer và consumer. Dùng lockfile cho Rust và frontend.
- **Theo nền tảng:** build native trên runner của từng OS khi mở nhánh đó. Gói Windows kèm zondock-ctl.exe; Ubuntu Desktop dùng .deb; macOS dùng .app/.dmg. Server headless có binary riêng nếu triển khai R2. Chốt target OS, kiến trúc CPU, phiên bản agent và checksum trong release notes.
- **Trước gắn tag:** thử cài mới, nâng cấp, quay về bản trước trên DB sao lưu, thu hồi quyền và gỡ riêng hook. Bản Win11 phải vượt ca hai Claude cùng project và một Codex, khi bấm đích trùng không tự chọn nhầm tab.
- **Đo và sửa lỗi:** theo dõi độ trễ hook p50/p95, độ trễ đến widget, CPU/RAM khi idle, số sự kiện trùng và số lần reconnect trong kịch bản 10 phiên. Ghi baseline trên máy thật trước khi đặt ngưỡng chặn release. Bảng kết quả có bản OS, CPU, RAM, phiên bản agent và kích thước mẫu.

## 12. Quyết định cần chốt bằng thử nghiệm

| Thời điểm | Điều cần xác minh | Quyết định phát hành |
|---|---|---|
| Cuối tuần 1 | WinRT listener có nhận được toast thật trên gói cài dự kiến, với đúng AppID và quyền theo user? | Bật collector trên tổ hợp đã đạt; nếu thiếu session ID thì chỉ hiện thông báo cấp app. |
| Cuối tuần 1 | Terminal/editor cung cấp định danh nào bền khi trùng tiêu đề và PID thay đổi? | Chốt ngữ nghĩa nút mở tab/cửa sổ và cách chọn khi mơ hồ. |
| Trước Win11 MVP | Mỗi bản Claude/Codex/Antigravity cung cấp những hook nào trong chế độ sử dụng của anh? | Công bố ma trận agent/version; mỗi trạng thái có một bài thử tái hiện được. |
| Trước U1/U2/M1 | Giao thức daemon Go đã ghim, bản Ubuntu LTS và môi trường đồ họa mục tiêu, máy Mac và tài khoản ký | Chốt phạm vi tổ hợp thực sự được hỗ trợ và điều chỉnh lịch riêng của nhánh đó. |

**Tiêu chí hoàn thành dự án theo phạm vi roadmap:** Win11 có bản v1 cài được, Win11 đọc được VM Ubuntu, Ubuntu Desktop và macOS có gói native đã thử, cùng một schema v1 đi xuyên qua các lớp. Mỗi release có danh sách chức năng đã kiểm thử, giới hạn đã biết và đường quay lại bản dùng trước.
