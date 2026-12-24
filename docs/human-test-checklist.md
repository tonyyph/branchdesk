# Branch Desk — checklist cho các bước cần người thật

Các gate D6, D7, D8 và E trong `docs/release-readiness.md` chỉ được tính
**pass** khi có người làm thật và ghi kết quả vào đây. Không điền trước, không
đoán. Chỗ nào không làm được thì ghi `pending` kèm lý do.

Dùng **bản RC đã notarize mới nhất** (`src-tauri/target-arm64/rc/BranchDesk-…-arm64.zip`).
Ghi lại sha256 của file zip đã thử: `______________________`

---

## D6a — Cài trên máy build (đã làm 2026-12-24)

RC `530191d` (zip sha256 khớp), cài vào /Applications như bản tải từ Safari (cờ
quarantine), mở bằng Finder/`open`. Người thử bấm qua hộp thoại của macOS.

- [x] Hộp thoại "tải từ Internet" có nút **Open**; không có "không thể kiểm tra"/"bị hỏng".
- [x] App mở, đúng bảng màu Maldives.
- [x] Investigation cũ còn nguyên (cùng dữ liệu với các lần chạy trước).
- [x] Open sample → Jump to first difference chọn `cache.merge`.
- [x] ⌘Q rồi mở lại: không hỏi lại, mở đúng chỗ cũ.

Kết quả D6a: **pass**. Máy này có công cụ build, chứng chỉ và dữ liệu cũ, nên
không thay được D6 bên dưới.

## D6 — Cài trên một máy Mac khác (chưa từng cài Branch Desk)

Máy: `model ______ · macOS ______ · chip ______` Người thử: `______` Ngày: `______`

1. Gửi file zip sang máy đó bằng AirDrop, Drive hoặc mail (để macOS gắn cờ "tải từ internet").
2. Nhấp đúp file zip, kéo **Branch Desk.app** vào **Applications**.
3. Mở app bằng cách nhấp đúp.
   - [ ] macOS chỉ hỏi "được tải từ internet, có mở không?" và **có** nút **Open**. Không có thông báo "không thể kiểm tra" hay "bị hỏng".
   - [ ] Cửa sổ chào hiện ra, có **New investigation**, **Open repository…**, **Open sample**, **Take the tour**.
4. Bấm **Open sample**, rồi **Jump to first difference**.
   - [ ] Dòng `cache.merge` được chọn, khung bên phải hiện chi tiết.
5. Thoát app (⌘Q), mở lại.
   - [ ] App mở lại đúng chỗ cũ.

Kết quả D6: `pass / fail / pending` — ghi chú: `______`

---

## D7 — Dùng bằng VoiceOver (không nhìn màn hình)

Bật VoiceOver: ⌘F5. Điều hướng: VO = Control + Option; VO + ←/→ đi qua từng mục, VO + Space để bấm.

1. Cửa sổ chào: đi hết các nút.
   - [ ] Nút nào cũng được đọc tên rõ ràng (không có "button" trống).
2. Bấm **Open sample** chỉ bằng VoiceOver.
   - [ ] Vào được màn Compare.
3. Dùng ⌘J (Jump to first difference).
   - [ ] VoiceOver đọc ra dòng đang chọn (bước và trạng thái, ví dụ "cache.merge, Changed").
4. Dùng ↑/↓ trong danh sách dòng.
   - [ ] Mỗi lần di chuyển đều được đọc, thứ tự hợp lý.
5. Bấm **Pin and add note**, gõ một câu.
   - [ ] Ô ghi chú được đọc là "Note"; sau khi dừng gõ, trạng thái **Saved** được đọc hoặc dễ tìm thấy.
6. Mở ⌘K, gõ "notes", Enter.
   - [ ] Vào được trang Notes, VoiceOver đọc tiêu đề trang.
7. Esc ở các bảng, menu và hộp thoại.
   - [ ] Esc đóng chúng và trả focus về chỗ cũ.

Chỗ khó dùng (ghi nguyên văn câu VoiceOver đọc nếu có thể): `______`

Kết quả D7: `pass / fail / pending`

---

## D8 — Đi hết Guide và Get started

1. Từ cửa sổ chào, bấm **Take the tour**.
2. Làm theo từng bước của **Get started**, bấm nút của bước đó (**Open sample**, **Jump to it**, **Choose folder…**, **Go to Runs**, **Open Review**).
   - [ ] Mỗi nút đưa tới đúng chỗ và bước tự được đánh dấu xong.
   - [ ] Bước "Pin the first difference" nhảy tới điểm khác biệt đầu tiên (kể cả khi app vừa mở sample).
3. Mở **Help › Branch Desk Guide** (⇧⌘?), gõ tìm một chủ đề (ví dụ "pin").
   - [ ] Có kết quả, bấm vào mở đúng chủ đề.
4. Đọc lướt từng chủ đề.
   - [ ] Không có nút hay nhãn nào trong guide mà app không có (ghi lại nếu có).

Chỗ guide nói khác app: `______`

Kết quả D8: `pass / fail / pending`

---

## E — Dùng thật: một bug thật, Live Capture → Compare

Mục này cho biết Branch Desk có giúp tìm bug nhanh hơn không. **Không dùng
dữ liệu khách hàng hay secret thật** trong ảnh chụp hoặc ghi chú.

Mỗi lần thử ghi một khối:

```
Lần thử #__   Người thử: ____   Ngày: ____   Bản RC (sha256 8 ký tự): ____
Bug (1 câu, không có dữ liệu riêng tư): ____
Nguồn dữ liệu: Android / iOS Simulator / backend log / file import
1. Ghi run chạy đúng (Record to disk):          ok / lỗi: ____
2. Ghi run chạy lỗi:                             ok / lỗi: ____
3. Compare hai run, Jump to first difference:    dòng: ____   đúng chỗ bug?  có / không / gần
4. Thời gian từ lúc bắt đầu ghi tới lúc thấy chỗ khác biệt: ____ phút
5. Nếu không dùng Branch Desk, ước tính mất: ____ phút
6. Pin + ghi chú + Export Markdown:              ok / lỗi: ____
7. Có gì sai, khó hiểu hoặc bị chậm: ____
8. Có dùng lại lần sau không?   có / có thể / không — vì: ____
```

Mốc để tính **pass** cho E:
- ít nhất **3 lần thử** trên bug thật, ít nhất **2 người** khác nhau;
- ở ít nhất 2 lần, **Jump to first difference** chỉ đúng hoặc sát chỗ bug;
- không có lần nào mất dữ liệu đã ghi hoặc lộ secret trong export.

Kết quả E: `pass / fail / pending`

---

Làm xong thì gửi lại file này (hoặc dán kết quả). Mình sẽ cập nhật
`docs/release-readiness.md`, sửa những gì phát hiện ra và chấm lại điểm.
