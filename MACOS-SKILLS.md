# Branchdesk · 8 skill macOS

Giải nén vào thư mục gốc dự án bằng unzip -n để giữ file đã có. Nếu từng cài phiên bản cũ, đối chiếu các file trùng trước khi dùng. Hai thư mục ẩn .agents/skills và .claude/skills chứa bản sao độc lập. Khi tùy chỉnh hãy cập nhật cả hai. Dùng diff -r .agents/skills .claude/skills nếu dự án chỉ chứa bộ này.

Mở phiên mới tại dự án. Với Codex dùng $tên-skill, với Claude Code dùng /tên-skill. Chạy từng yêu cầu theo phạm vi cần thiết.

| Skill | Yêu cầu mẫu |
|---|---|
| macos-ui-audit | Chỉ review workspace hiện tại. Xếp lỗi theo mức ảnh hưởng và ghi cách tái hiện. |
| macos-native-design | Triển khai sidebar co giãn, giữ lựa chọn khi đổi cửa sổ. |
| macos-design-system | Ánh xạ ION vào theme hiện tại, xử lý chuyển light và dark khi inspector mở. |
| macos-developer-tools | Xử lý phản hồi đến sai thứ tự khi chuyển request A sang B. |
| macos-motion | Sửa giật khi đảo chiều đóng mở inspector. Kiểm tra Reduce Motion. |
| macos-liquid-glass | Kiểm tra SDK trước khi áp dụng vật liệu cho toolbar và giữ fallback. |
| macos-accessibility | Kiểm tra thứ tự focus, VoiceOver và Escape trong command palette. |
| macos-performance | Đo cuộn danh sách 10.000 log trước và sau tối ưu. |

Chạy từ thư mục gốc với Python 3 để kiểm tra palette ION mẫu

    python3 .agents/skills/macos-design-system/scripts/audit.py

Dùng --tokens đường_dẫn_JSON cho token thực đã ánh xạ theo assets/ion.json. Dùng --source đường_dẫn_UI để tìm một số màu và spacing viết trực tiếp. Kết quả gợi ý cần xem lại thủ công. Kiểm tra bản build và VoiceOver riêng trên Mac.
