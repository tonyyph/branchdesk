# Branch Desk · Kế hoạch từ ngày đầu đến macOS 1.0

**Mục tiêu sản phẩm.** Một developer mở repo, ghi một lần chạy đúng và một lần lỗi, nhận ra khoảng đầu tiên khác nhau, xem dữ liệu chứng minh, ghim kết luận và xuất báo cáo có thể bàn giao cho QA. Mobile, Git, backend, database và note cùng phục vụ luồng này. Hỗ trợ cả phiên điều tra đơn lẻ khi chưa có baseline.

## Quyết định khởi đầu

- Một developer làm full-time. Ước lượng 8 tuần phát triển và 2 tuần pilot/sửa lỗi. Ngày là ngân sách dự kiến, chuyển chặng bằng kết quả nghiệm thu.
- macOS desktop, local-first, giao diện tiếng Anh, Tauri 2 + React + TypeScript strict. Rust chịu trách nhiệm lưu trữ, ingest, so sánh, quản lý tiến trình, HTTP và SQL. V1 ưu tiên Apple Silicon. Chỉ công bố các phiên bản macOS/kiến trúc đã thử bản đóng gói thực tế.
- Ba loại dữ liệu tách biệt: log trực tiếp có giới hạn, bản ghi run được lưu theo lựa chọn, bằng chứng đã ghim là snapshot bền vững. Một investigation có nhiều run, một run có nhiều source. Backend file và cả hai thiết bị mobile đều đi qua cùng hợp đồng event.
- Ngữ nghĩa cốt lõi: operation_id nhóm một thao tác; request_id nhận diện một lần gửi; trace_id/span_id phục vụ quan hệ cha con nếu nguồn cung cấp. Không căn hai run bằng ID ngẫu nhiên hoặc đồng hồ tuyệt đối. Git diff gợi vị trí đọc code; kết quả SQL mô tả thời điểm thực thi.
- Hướng tổ chức: src/features/{investigations,compare,capture,evidence,connections}; src/ui cho primitive đã có ít nhất hai nơi dùng; src-tauri/src/{domain,storage,sources,compare,commands}. Rust domain thuần, adapter thực hiện I/O, Tauri command mỏng. Chỉ tách crate khi có lý do đo được. Version hóa DTO, migration và fixture; giữ lockfile. Không cần server của Branch Desk, đăng nhập, cloud sync hay AI suy luận để hoàn thành MVP.

## Lịch làm việc

| Chặng | Prompt | Sản phẩm có thể mở và thử | Cửa nghiệm thu |
| --- | --- | --- | --- |
| Ngày 1 | 01–02 | App native và hai run mẫu có đáp án | Mở từ Terminal; hiểu fixture trước khi nối thiết bị |
| Tuần 1 | 03–04 | Compare bằng Rust và màn compare tương tác | Chọn đúng mốc merge; thiếu snapshot cho kết quả có giới hạn |
| Tuần 2 | 05–06 | Investigation, note và Git snapshot | Đóng/mở, đổi branch, bằng chứng cũ vẫn đọc được |
| Tuần 3 | 07–08 | Stream có giới hạn + Android thật | Rút cáp, reconnect, dừng capture sạch |
| Tuần 4 | 09–10 | Backend/HTTP và iOS Simulator | Một request đi xuyên mobile/backend; hai thiết bị không lẫn nguồn |
| Tuần 5 | 11–12 | SQL có tham số + helper React Native | Dùng được với project mẫu ngoài repo tool |
| Tuần 6 | 13–14 | Quy trình chạy lại, export và desktop UX | QA làm lại quy trình được từ bản bàn giao |
| Tuần 7 | 15 | Performance, recovery, toàn vẹn dữ liệu | Số đo release build và báo cáo fault injection |
| Tuần 8 | 16 | Release candidate cài qua Finder | DMG ký, notarize, thử trên máy sạch |
| Tuần 9–10 | 17 | Pilot, sửa nguyên nhân, quyết định phát hành | Có bằng chứng trên bug thật và kết quả hồi quy |

**Ngày đầu tiên, 08/12/2026.** 45 phút kiểm tra máy Mac, repo và toolchain; 90 phút scaffold và chạy native; 90 phút tạo hai run dữ liệu giả có đáp án; 60 phút thống nhất event contract và chạy test; 45 phút mở sample, lưu checkpoint và ghi blocker. Nếu thiết lập nhanh, bắt đầu 03. Demo cuối tuần đầu là màn compare chạy thuật toán thật; demo cuối ngày đầu chỉ cần app mở được và fixture tái lập được.

## Màn hình và tiêu chuẩn chất lượng

- Workspace mở gần nhất → investigation → Runs / Compare / Notes. Thanh trái dành cho repo và investigation; vùng giữa dành cho timeline; inspector bên phải hiển thị snapshot, nguồn và thao tác Pin. Connections và Settings ở cấp workspace. Tại 1280×800 dành khoảng 208 px cho sidebar, 320 px cho inspector; dưới 1080 px chuyển inspector thành drawer, ưu tiên vùng đọc diff.
- Desktop UI điềm tĩnh: dùng system font, mono cho ID/log/diff, baseline khoảng cách 4 px; token sáng/tối cho canvas, surface, border, text, accent, warning và changed. Dùng chữ/icon ngoài màu để đánh dấu Added, Missing, Changed, Unknown. Toolbar một hành động chính theo màn. Tôn trọng reduced motion; giữ dòng đang đọc khi dữ liệu mới tới.
- Mục tiêu ban đầu trên Mac Apple Silicon 16 GB, release build, ghi model, macOS, kích thước run và phiên bản app trong mọi báo cáo. Ở 500 event/s trong 10 phút: độ trễ ingest→hiển thị p95 ≤250 ms; thao tác phím/chọn dòng p95 ≤100 ms; so sánh hai run 20.000 event/run ≤2 giây với fixture đã quy định; physical footprint tổng app + WebContent ≤350 MB (MiB) sau warmup trên workload chuẩn (quyết định 2026-12-17: dùng footprint thay RSS vì RSS tính cả trang nhớ WebKit dùng chung; RSS vẫn được ghi để tham khảo). Đây là ngân sách để đo và điều chỉnh bằng lý do, chưa phải kết quả.
- Độ bền: 30 vòng start/stop, 10 vòng kill/reopen khi ghi, soak 2 giờ với tải biến thiên; không crash/hang quan sát được, không mất pin đã xác nhận lưu, không để lại child process sau stop/quit bình thường. Nếu crash cứng, xử lý orphan khi khởi động lại bằng định danh sở hữu an toàn. Ghi rõ dữ liệu đang buffer có thể chưa được lưu.
- Riêng tư: dùng dữ liệu giả cho demo, sanitize trước khi ghi/xuất; kết nối và token trong Keychain, log chẩn đoán cũng qua redaction; cho chọn trường khi export. Dùng tài khoản DB quyền đọc tối thiểu; lệnh read-only bổ sung lớp bảo vệ. Mọi phép đo hoặc kiểm tra chưa chạy trên Mac phải ghi pending.
- Gate theo thay đổi: fmt/clippy/test Rust, typecheck/lint/test UI, test migration khi đổi schema, contract test khi đổi DTO, native smoke khi đổi IPC hoặc adapter. Mỗi lỗi đã sửa có regression nhỏ nhất bắt được lỗi đó. Dùng CI trên macOS cho integration native khi có runner. Không coi test trình duyệt là kiểm chứng đã chạy bản native.

## Cách dùng bộ prompt

Lưu file này trong repo ở docs/branchdesk-playbook.md. Mở Claude Code tại gốc repo. Gửi từng khối theo thứ tự. Prompt 01 tạo CLAUDE.md để phiên Claude mới vẫn đọc được quy tắc. Khi quay lại sau vài ngày, đọc docs/status.md để chọn prompt kế. Không dán cả bộ một lượt. Mỗi prompt dưới đây là một giao việc triển khai có đầu ra kiểm tra được.

### 01 · Khởi tạo dự án và đường chạy trên Mac

```text
Branch Desk — chặng 01. Đọc docs/branchdesk-playbook.md, CLAUDE.md và docs/status.md nếu có. Kiểm tra đầu ra chặng trước trong repo.

Đọc docs/branchdesk-playbook.md. Kiểm tra repo hiện tại, git status, macOS/arch, Rust/Cargo, Node/pnpm và Xcode command line tools. Bảo toàn thay đổi đã có. Tạo app Tauri 2 + React/TS strict, một cửa sổ Branch Desk và một Tauri command trả app version để thử IPC. Dùng phiên bản tương thích và commit lockfile vào thay đổi dự kiến. Tạo CLAUDE.md ngắn: đọc playbook và status, mỗi lượt chỉ làm prompt hiện tại, quyền OS ở Rust, không secrets trong log, không bịa kết quả. Tạo docs/status.md và lệnh dự án cho dev, check, test, bundle; ghi đúng lệnh đã kiểm tra. Chạy app native và gates nền. Nếu host không phải Mac, hoàn thành phần portable và ghi chính xác bước native còn thiếu. Kết thúc bằng lệnh để Tony mở app lần đầu.

Thực hiện trong repo. Kết thúc bằng thay đổi chính, lệnh/test đã chạy và kết quả, bước demo, gate còn pending và cập nhật docs/status.md. Không tự chuyển chặng.
```

### 02 · Hợp đồng event và dữ liệu chuẩn

```text
Branch Desk — chặng 02. Đọc docs/branchdesk-playbook.md, CLAUDE.md và docs/status.md nếu có. Kiểm tra đầu ra chặng trước trong repo.

Tạo fixture versioned cho bug trùng giao dịch sau foreground. Hai JSONL tổng hợp good/bad dùng operation/request ID khác nhau, time lệch, backend response đều có một transaction; cache và render của bad có hai. Thêm biến thể thiếu snapshot, retry cùng operation, hai request song song và một dòng JSON hỏng. Định nghĩa Event gồm version, run/source, sequence, timestamp nguồn tùy chọn, ingest time, operation/step, correlation IDs tùy chọn, payload đã sanitize, quality/gap. Viết expected outputs độc lập với thuật toán, README cách đọc, parser có giới hạn kích thước dòng và error có vị trí. Test parser, fixture lỗi và version chưa hỗ trợ. Trên UI thêm Open sample mở được metadata hai run từ backend Rust. Không yêu cầu ADB hoặc DB.

Thực hiện trong repo. Kết thúc bằng thay đổi chính, lệnh/test đã chạy và kết quả, bước demo, gate còn pending và cập nhật docs/status.md. Không tự chuyển chặng.
```

### 03 · Engine so sánh và độ tin cậy

```text
Branch Desk — chặng 03. Đọc docs/branchdesk-playbook.md, CLAUDE.md và docs/status.md nếu có. Kiểm tra đầu ra chặng trước trong repo.

Viết compare thuần Rust trên fixture 02. Trong một run nhóm theo operation, liên kết theo ID thực khi có; giữa hai run dùng tên nghiệp vụ, mốc và thứ tự xuất hiện trong nhóm phù hợp. Tách unmatched/ambiguous khi mốc lặp song song hoặc nhiều cách ghép; đừng ép thứ tự nhân quả giữa nguồn. Cho khai báo field volatile theo đường dẫn; giữ giá trị nghiệp vụ có ý nghĩa. Trả aligned rows, bằng chứng hai phía, first observed difference hoặc bounded interval/unknown và lý do. Test good vs good, đảo input, missing, retries, parallel, timestamp skew và hai sự kiện giống hệt khác nguồn. Đo 20k event mỗi phía, tránh ma trận toàn run bậc hai. Expose command compare qua DTO versioned.

Thực hiện trong repo. Kết thúc bằng thay đổi chính, lệnh/test đã chạy và kết quả, bước demo, gate còn pending và cập nhật docs/status.md. Không tự chuyển chặng.
```

### 04 · Màn Compare đủ đẹp để demo

```text
Branch Desk — chặng 04. Đọc docs/branchdesk-playbook.md, CLAUDE.md và docs/status.md nếu có. Kiểm tra đầu ra chặng trước trong repo.

Xây Compare với dữ liệu thật từ 03. Toolbar chọn baseline/candidate, swap, jump to first difference; timeline căn hàng, inspector hiển thị payload và nguồn; sidebar điều hướng được. Thiết kế token theo playbook, theme system/light/dark, system sans + mono. Mỗi hàng có trạng thái bằng chữ/icon; hiện giải thích khi confidence thấp. Có empty/loading/error/large payload. Mũi tên lên/xuống đổi hàng, Escape đóng inspector, focus quay về hàng trước. Kiểm tra 1024×700, 1280×800, 1440×900 và zoom 125%; sửa clipping và scroll ngang ngoài dự kiến. Chụp ảnh hai theme trên native nếu có Mac, ghi rõ nếu chỉ render web. Gate: Tony mở sample, nhảy tới cache.merge và đọc được hai snapshot trong tối đa ba thao tác.

Thực hiện trong repo. Kết thúc bằng thay đổi chính, lệnh/test đã chạy và kết quả, bước demo, gate còn pending và cập nhật docs/status.md. Không tự chuyển chặng.
```

### 05 · Workspace, session và notes có thể khôi phục

```text
Branch Desk — chặng 05. Đọc docs/branchdesk-playbook.md, CLAUDE.md và docs/status.md nếu có. Kiểm tra đầu ra chặng trước trong repo.

Thiết kế SQLite nội bộ với workspace, investigation, run, source, evidence và note; migrations đánh phiên bản, mở DB tại app data. Ghi pin cùng sanitized snapshot và provenance trong một transaction; ref tới live buffer chỉ dùng cho điều hướng tùy chọn. Tạo/mở/đổi tên investigation, autosave note có trạng thái Saving/Saved/Failed, tìm note/evidence theo workspace. Phân biệt run tạm với run đã ghi. Xử lý concurrent update và đóng cửa sổ khi đang lưu; chỉ báo Saved sau commit. Test nâng schema cũ, kill/reopen, xóa buffer vẫn mở được pin, khóa DB và lỗi ghi bằng injection. UI phải có đường phục hồi nội dung đang sửa. Gate: tạo note ngay từ Compare, khởi động lại, mở đúng dòng và nội dung.

Thực hiện trong repo. Kết thúc bằng thay đổi chính, lệnh/test đã chạy và kết quả, bước demo, gate còn pending và cập nhật docs/status.md. Không tự chuyển chặng.
```

### 06 · Git context có thể kiểm chứng

```text
Branch Desk — chặng 06. Đọc docs/branchdesk-playbook.md, CLAUDE.md và docs/status.md nếu có. Kiểm tra đầu ra chặng trước trong repo.

Dùng git CLI qua argv có cấu trúc, working directory đã chọn. Đọc branch/HEAD/status và staged/unstaged diff lúc bắt đầu run; lưu snapshot bounded, chỉ rõ truncation. Cho chọn file/hunk và pin vào note. Compare hai run hiển thị cả committed và uncommitted context. Hỗ trợ detached HEAD, repo chưa có commit, path có khoảng trắng/unicode, binary diff, worktree và repo bận. Chạy test với repo tạm tự tạo, đổi branch sau pin vẫn xem diff cũ. Tôn trọng repo của người dùng, thao tác module này chỉ đọc.

Thực hiện trong repo. Kết thúc bằng thay đổi chính, lệnh/test đã chạy và kết quả, bước demo, gate còn pending và cập nhật docs/status.md. Không tự chuyển chặng.
```

### 07 · Đường ống streaming và lifecycle

```text
Branch Desk — chặng 07. Đọc docs/branchdesk-playbook.md, CLAUDE.md và docs/status.md nếu có. Kiểm tra đầu ra chặng trước trong repo.

Thêm source supervisor trong Rust dùng Tokio, bounded channels, batching IPC, ring buffer theo bytes/events, backpressure có bộ đếm drop/gap. Tách live follow, pause scroll và stop capture. Khi record, ghi tuần tự có giới hạn dung lượng và flush policy; UI cho biết retained/dropped/disk full. Có cancellation, timeout, drain stderr, nhận diện generation khi reconnect, cleanup child sở hữu. Thêm synthetic source phát burst có invalid UTF-8, dòng dài, partial line và exit giữa chừng. Test cạnh tranh start/stop, đổi workspace, sleep/wake mô phỏng và stop khi consumer chậm. Hiển thị lượng event thực; đảm bảo UI không thực hiện một render cho từng event. Đo smoke với 500 event/s trước khi nối ADB.

Thực hiện trong repo. Kết thúc bằng thay đổi chính, lệnh/test đã chạy và kết quả, bước demo, gate còn pending và cập nhật docs/status.md. Không tự chuyển chặng.
```

### 08 · Android thật và onboarding thiết bị

```text
Branch Desk — chặng 08. Đọc docs/branchdesk-playbook.md, CLAUDE.md và docs/status.md nếu có. Kiểm tra đầu ra chặng trước trong repo.

Thêm adapter ADB dựa trên supervisor 07. Discover SDK theo cấu hình/path hệ thống, có picker binary vì app từ Finder có PATH khác Terminal. List serial + trạng thái offline/unauthorized, chọn app/process; các lệnh luôn chỉ rõ serial. Thu log ứng dụng, xử lý app restart/PID đổi và disconnect; mất capture phải tạo gap marker. Cho pin đoạn log và tìm request_id từ dòng JSON. Test parser qua transcript giả và chạy máy Android/emulator nếu có. Gate: hai thiết bị kết nối song song, chọn đúng một; rút thiết bị giữa capture, workspace và note vẫn dùng được. Ghi bước tái hiện và kết quả thật.

Thực hiện trong repo. Kết thúc bằng thay đổi chính, lệnh/test đã chạy và kết quả, bước demo, gate còn pending và cập nhật docs/status.md. Không tự chuyển chặng.
```

### 09 · Backend log và HTTP có correlation

```text
Branch Desk — chặng 09. Đọc docs/branchdesk-playbook.md, CLAUDE.md và docs/status.md nếu có. Kiểm tra đầu ra chặng trước trong repo.

Thêm tail JSONL local xử lý partial write, truncate/rotate; thêm stdout/stderr từ service do người dùng chọn executable, argv và cwd, chỉ chạy khi người dùng nhấn Start. Thêm HTTP requests lưu theo workspace, variables local/staging, method/headers/body, timeout/cancel và giới hạn preview. Secrets lưu Keychain, không tự gửi lại non-idempotent request. Lọc mobile/backend theo request_id; nếu chỉ gần nhau về thời gian, cho ghim thủ công. Dùng server loopback giả để test timeout, JSON hỏng, rotate, 401, 500 và hai lần gửi cùng operation. Redact authorization/cookie/configured fields trước disk, IPC chẩn đoán và export. Gate: click một request mobile ra đúng backend event của nó.

Thực hiện trong repo. Kết thúc bằng thay đổi chính, lệnh/test đã chạy và kết quả, bước demo, gate còn pending và cập nhật docs/status.md. Không tự chuyển chặng.
```

### 10 · iOS Simulator

```text
Branch Desk — chặng 10. Đọc docs/branchdesk-playbook.md, CLAUDE.md và docs/status.md nếu có. Kiểm tra đầu ra chặng trước trong repo.

Tạo adapter xcrun simctl độc lập qua supervisor. Liệt kê simulator booted theo UDID; chọn app/process, stream unified logs ở format có thể parse trên Xcode đang cài; xác minh bằng help trên Mac. Nếu thiếu Xcode hoặc simulator chưa boot, hiển thị cách sửa và cho tiếp tục dùng module khác. Chạy transcript test cho shutdown/reboot, device trùng tên, unknown event format. Tạo một run trên simulator thực rồi mở trong cùng màn Compare với Android. Giữ platform-specific metadata trong adapter. Ghi rõ phạm vi iOS Simulator trong onboarding và release notes.

Thực hiện trong repo. Kết thúc bằng thay đổi chính, lệnh/test đã chạy và kết quả, bước demo, gate còn pending và cập nhật docs/status.md. Không tự chuyển chặng.
```

### 11 · Kiểm chứng SQL có tham số

```text
Branch Desk — chặng 11. Đọc docs/branchdesk-playbook.md, CLAUDE.md và docs/status.md nếu có. Kiểm tra đầu ra chặng trước trong repo.

Thêm connection profiles PostgreSQL và SQLite ngoài app; tách hoàn toàn với internal DB. Secret trong Keychain, mở SQLite read-only, PostgreSQL dùng restricted role + read-only transaction, enforce timeout/row cap và bind params của saved query. Schema browser tối giản, kết quả typed gồm null, decimal, timestamp và preview long value. Query phải do người dùng chủ động chạy; chọn correlation ID để điền tham số. Ghim các hàng/cột được chọn cùng query template, thời điểm và environment; sanitize trước khi persist. Test connection failed, cancel, NULL vs empty, quyền ghi bị từ chối ở DB và đóng session giữa query. Gate: dùng DB fixture giao dịch để phân biệt một record DB với hai hàng UI.

Thực hiện trong repo. Kết thúc bằng thay đổi chính, lệnh/test đã chạy và kết quả, bước demo, gate còn pending và cập nhật docs/status.md. Không tự chuyển chặng.
```

### 12 · React Native helper và demo end-to-end

```text
Branch Desk — chặng 12. Đọc docs/branchdesk-playbook.md, CLAUDE.md và docs/status.md nếu có. Kiểm tra đầu ra chặng trước trong repo.

Tạo helper TS opt-in nhỏ trong packages/rn-trace để phát event versioned từ app RN; không bắt buộc native module. API đánh dấu operation, request attempt, step và snapshot field allowlist; lazy payload và tắt mặc định ở production. Không patch global fetch. Tạo demo good/bad dùng dữ liệu giả và function merge tái lập được, một backend loopback trả JSON có correlation ID, seed DB nhỏ. Viết cách chạy trên Android emulator và iOS simulator, lưu ý địa chỉ host theo môi trường. Chứng minh một run có thể đi từ mobile sang backend, query DB và so sánh cache; thêm đường nhập file cho team chưa tích hợp helper. Gate: một người khác làm theo README tạo được hai run không cần sửa code Branch Desk.

Thực hiện trong repo. Kết thúc bằng thay đổi chính, lệnh/test đã chạy và kết quả, bước demo, gate còn pending và cập nhật docs/status.md. Không tự chuyển chặng.
```

### 13 · Playbook, retest và Markdown export

```text
Branch Desk — chặng 13. Đọc docs/branchdesk-playbook.md, CLAUDE.md và docs/status.md nếu có. Kiểm tra đầu ra chặng trước trong repo.

Từ một investigation đã có bằng chứng, lưu template gồm bước QA, tên milestones, saved query refs và expected assertions. Chạy lại tạo run mới với kết quả pass/fail/inconclusive; thiếu dữ liệu phải inconclusive. Markdown export chứa bước tái hiện, build/commit, expected/actual, snapshot đã chọn và câu hỏi mở. Preview nội dung cuối cùng, chọn field, escape code fences và markdown đặc biệt; xử lý hủy file picker. Cho sửa note sau export mà không tác động snapshot cũ. Test golden export với secret đánh dấu và đảm bảo không xuất hiện trong file, diagnostics hoặc fixture snapshot. Gate: QA nhận một file đọc độc lập và có đủ bước để retest.

Thực hiện trong repo. Kết thúc bằng thay đổi chính, lệnh/test đã chạy và kết quả, bước demo, gate còn pending và cập nhật docs/status.md. Không tự chuyển chặng.
```

### 14 · Polish như ứng dụng macOS

```text
Branch Desk — chặng 14. Đọc docs/branchdesk-playbook.md, CLAUDE.md và docs/status.md nếu có. Kiểm tra đầu ra chặng trước trong repo.

Đi qua từng luồng bằng chuột và bàn phím. Thêm Cmd+O mở workspace, Cmd+F tìm trong vùng đang dùng, Cmd+K mở action palette nếu có ít nhất ba action thực; có menu tương ứng, focus ring, label cho VoiceOver, drag resize panes và persist layout. Tối ưu density và timestamp/ID copy; empty state có action; giữ anchor khi insert batch; lỗi adapter nằm ngay tại source. Kiểm tra light/dark, tăng cỡ chữ, reduced motion, long paths, tiếng Việt, keyboard-only, VoiceOver native. Lưu ảnh Compare, Live và Notes ở hai kích thước; ghi lại phát hiện, sửa lỗi làm mất thông tin trước khi tinh chỉnh màu. Cập nhật test interaction.

Thực hiện trong repo. Kết thúc bằng thay đổi chính, lệnh/test đã chạy và kết quả, bước demo, gate còn pending và cập nhật docs/status.md. Không tự chuyển chặng.
```

### 15 · Hardening, đo tải và phục hồi

```text
Branch Desk — chặng 15. Đọc docs/branchdesk-playbook.md, CLAUDE.md và docs/status.md nếu có. Kiểm tra đầu ra chặng trước trong repo.

Tạo benchmark deterministic theo ngân sách playbook; tách thời gian parse/align/serialize/render, đo trên release build và ghi máy/OS. Kiểm tra capture 500 event/s x 10 phút, burst, 20k-event compare, soak hai giờ, stop/start 30 lần, kill/reopen 10 lần, disk full/locked, permission revoked, stream disconnect, mất DB, malformed payload. Đếm child processes/file handles và theo dõi RSS theo thời gian. Test migrations và backup/restore từ bản RC trước khi thay schema. Sửa bottleneck đo được, ghi số liệu trước/sau. Đảm bảo diagnostics có thể xuất khi người dùng chọn và đã sanitize. Mỗi mục báo pass/fail/pending với log hoặc artifact; không hạ ngưỡng âm thầm. Block RC nếu mất pin, lộ secret hoặc crash có thể tái hiện.

Thực hiện trong repo. Kết thúc bằng thay đổi chính, lệnh/test đã chạy và kết quả, bước demo, gate còn pending và cập nhật docs/status.md. Không tự chuyển chặng.
```

### 16 · Đóng gói và kiểm thử DMG

```text
Branch Desk — chặng 16. Đọc docs/branchdesk-playbook.md, CLAUDE.md và docs/status.md nếu có. Kiểm tra đầu ra chặng trước trong repo.

Kiểm tra tài liệu chính thức Tauri/Apple hiện hành. Xác định bundle ID do chủ app sở hữu, semver, minimum OS đã test, arch, icon, attribution/licenses. Tạo release runbook và workflow build/test có thể chạy thủ công; tách unsigned internal build, signed RC và thao tác publish. Dùng Developer ID Application, ký/notarize/staple đúng artifact theo pipeline hiện tại; credentials/config lấy từ Keychain hoặc CI secrets. Verify chữ ký, assessment Gatekeeper và stapling. Tải DMG theo đường có quarantine, cài qua Finder trên Mac sạch, thử lần đầu, quyền truy cập, thiếu ADB/Xcode, mở lại và nâng từ RC cũ giữ nguyên dữ liệu. Không publish khi chưa được giao; thiếu certificate/máy test thì ghi blocker và artifact nào đã build thực sự.

Thực hiện trong repo. Kết thúc bằng thay đổi chính, lệnh/test đã chạy và kết quả, bước demo, gate còn pending và cập nhật docs/status.md. Không tự chuyển chặng.
```

### 17 · Pilot và quyết định 1.0

```text
Branch Desk — chặng 17. Đọc docs/branchdesk-playbook.md, CLAUDE.md và docs/status.md nếu có. Kiểm tra đầu ra chặng trước trong repo.

Chuẩn bị 5 bug đa tầng đã có đáp án được ẩn với người thử; dùng fixture đã sanitize. Cho nhóm thử đổi thứ tự quy trình cũ/Branch Desk giữa các case để giảm hiệu ứng học. Ghi thời gian tới khi xác định đúng tầng kèm bằng chứng, số lần liên kết nhầm, setup time, lỗi onboarding, lần dùng tiếp theo và một lượt QA chạy playbook của người khác. Mục tiêu pilot: giảm median thời gian 50%, 3/5 dev quay lại với issue thứ hai, onboarding sample ≤10 phút. Thu kết quả thật, ghi sample size và limitations. Triaging blocker → regression → fix → rerun trên RC. Đề xuất ship/hold cùng bằng chứng, known issues, cách liên hệ báo lỗi và hướng dẫn quay về build tương thích với schema/backup. Chỉ phát hành khi chủ app duyệt.

Thực hiện trong repo. Kết thúc bằng thay đổi chính, lệnh/test đã chạy và kết quả, bước demo, gate còn pending và cập nhật docs/status.md. Không tự chuyển chặng.
```

## Prompt khôi phục khi Claude làm lệch hoặc test đỏ

```text
Đọc CLAUDE.md, docs/status.md và diff hiện tại. Xác định gate đầu tiên chưa đạt và tái hiện bằng đường dùng thật nhỏ nhất. Ghi expected/actual và nguyên nhân bằng chứng cho phép kết luận. Viết regression test nếu suite hiện tại bỏ lọt, sửa nguyên nhân, chạy lại gate này và gate phụ thuộc trực tiếp. Giữ nguyên dữ liệu và thay đổi chưa commit của tôi. Không bỏ assertion, nâng timeout hay bỏ qua test để làm xanh. Báo phần nào đã kiểm tra trên macOS thật. Dừng tại chặng hiện tại.
```

## Checklist quyết định phát hành

- Có RC định danh được bằng version, commit, lockfiles, kiến trúc và checksum. Danh sách macOS đã kiểm tra dùng đúng bản DMG phát hành.
- Compare hiển thị đúng khác biệt, phạm vi chưa đủ dữ liệu và liên kết mơ hồ; người dùng mở được bằng chứng gốc.
- Không còn lỗi đã biết làm mất pin đã lưu, ghi ngoài phạm vi DB, lộ secret, crash/hang ở luồng chính hoặc cài đặt bị Gatekeeper chặn.
- Đã thử install, upgrade và phục hồi bằng backup. Bản cũ không được mở ghi schema mới ngoài khả năng tương thích.
- Hướng dẫn 10 phút có sample offline, known limitations và cách cung cấp diagnostics đã xem trước. Pilot còn thiếu dữ liệu thì giữ nhãn beta.

Tài liệu đối chiếu cho release: [Tauri macOS bundle](https://v2.tauri.app/distribute/macos-application-bundle/), [macOS code signing](https://v2.tauri.app/distribute/sign/macos/), [Tauri capabilities](https://v2.tauri.app/security/capabilities/).

