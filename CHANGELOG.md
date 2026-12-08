# Nhật ký thay đổi

Định dạng theo [Keep a Changelog](https://keepachangelog.com/vi/1.1.0/), đánh số phiên bản theo [SemVer](https://semver.org/lang/vi/).

## [3.7.3] – chưa phát hành (bản kiểm định cho Windows 10/11, 48+ máy)
### Sửa lỗi – an toàn dữ liệu (P0)
- **Đóng băng xóa mất bài làm trong thư mục con mới**: thư mục BaiLam / TuGiaoVien nằm trong một thư mục cha tạo sau khi chụp bản mẫu
  bị xóa khi trả máy về bản mẫu. Nay giữ BaiLam / TuGiaoVien ở mọi cấp.
- **Đóng băng với bản mẫu chưa đầy đủ**: ổ đầy, mất điện, file bị khóa hay thiếu quyền khi chụp bản mẫu vẫn bật đóng băng với bản mẫu thiếu,
  lần khởi động sau học sinh mất dữ liệu. Nay chụp vào thư mục tạm, kiểm tra dung lượng trước, chỉ thay bản mẫu và bật khi không có lỗi nào;
  lỗi thì giữ nguyên và thử lại lần khởi động sau. Bản mẫu bị mất thì không xóa gì.
- Đóng băng nhận đúng tài khoản Windows theo SID, đọc đường dẫn hồ sơ từ ProfileList, từ chối tài khoản quản trị (kiểm tra thật bằng nhóm
  S-1-5-32-544, không theo tên). Linux: từ chối root và nhóm sudo/admin/wheel. Bản mẫu chỉ quản trị đọc được.
- **Cập nhật Agent hỏng thì không khôi phục được**: khi file .old đang bị khóa, bản cũ được đổi sang tên khác nhưng khôi phục lại tìm .old.
  Nay nhớ đúng file sao lưu, kiểm tra SHA-256 sau khi chép và khôi phục khi sai.
### Sửa lỗi (P1)
- File gửi xong quá nhanh (trước khi giao diện kịp ghi nhận) thì cứ hiện "đang gửi".
- Lỗi khi khởi động giao diện (đăng ký sự kiện thất bại) làm Console trắng màn hình: nay hiện lỗi và nút **Thử lại**, không đăng ký trùng.
- Lưu cài đặt thất bại (vd đổi nền tối) không báo gì: nay báo lỗi.
- Đặt quyền thư mục trên Windows (icacls) thất bại mà không ghi nhận: nay kiểm tra mã thoát và ghi log.
- Máy giáo viên có nhiều card mạng chỉ hiện một địa chỉ IP: nay liệt kê mọi địa chỉ IPv4 dùng được (bỏ card ảo, loopback).
- **Trắc nghiệm**: máy học sinh rớt mạng đúng lúc phát đề không bao giờ nhận được đề. Nay máy rớt mạng dưới 2 phút vẫn được tính và nhận đề ngay khi nối lại.
### Thêm
- Tùy chọn **Báo cho học sinh khi bị xem hoặc điều khiển** (Cài đặt › Phòng máy, mặc định bật).
- Kiểm thử Windows x64 chạy tay trên GitHub Actions (`windows-test.yml`), công cụ giả lập nhiều máy học sinh `sim_agents` để kiểm thử tải.
### Hiệu năng
- Bộ nhớ kết quả chạy lệnh có giới hạn (50 lệnh, 30 phút); xóa ảnh thu nhỏ khi xóa máy.

## [3.7.2] – 2026-12-07
### Sửa lỗi
- **Gửi file lớn cho cả lớp làm nhiều máy mất kết nối** (vd 192 MB: 4 máy nhận được, các máy khác mất kết nối rồi hiện lại):
  file dữ liệu chiếm hết hàng đợi nên lệnh hỏi trạng thái không tới được máy học sinh. Nay chỉ gửi cho 4 máy một lúc và luôn chừa chỗ
  cho lệnh thường. Áp dụng cho gửi file, cài phần mềm và cập nhật LabControl.
- **Máy học sinh mất kết nối rồi nối lại liên tục** khi máy giáo viên có hai địa chỉ IP (dây mạng + Wi-Fi, hoặc dùng --teacher-ip):
  máy học sinh nối hai lần và hai phiên đá nhau ra. Nay chỉ nối một lần cho mỗi máy giáo viên (cần cập nhật máy học sinh).
- Chạy lệnh / cài phần mềm: lệnh xong quá nhanh thì cửa sổ kết quả cứ hiện "đang chạy". Nay luôn hiện đủ kết quả.
- Máy học sinh dùng bản cũ không hiểu lệnh cài / gỡ: nay báo ngay "cần cập nhật" thay vì chờ mãi.

### Thêm
- Nút **Gỡ phần mềm…** trên trang Quản lý máy: gom danh sách phần mềm của các máy, chọn một phần mềm, gỡ trên mọi máy có nó.

## [3.7.1] – 2026-12-07
### Sửa lỗi
- Trang Quản lý máy bị chậm, giật: ảnh thu nhỏ của cả lớp làm vẽ lại toàn trang liên tục.
  Nay ảnh được gom lại mỗi 0,2 giây, bảng chỉ vẽ lại dòng của máy có thay đổi, và máy giáo viên chỉ xin ảnh thu nhỏ khi đang ở trang Lớp học
  (đỡ tốn mạng và CPU ở các trang khác).

## [3.7.0] – 2026-12-07
### Thêm
- Mục **Quản lý máy** ở thanh bên trái: cấu hình từng máy (CPU, RAM, ổ đĩa, hệ điều hành), cảnh báo sức khỏe máy và lý do máy ngoại tuyến
  (ổ đĩa đầy, RAM gần hết, LabControl bị crash, máy tắt đột ngột, máy ngừng phản hồi), cập nhật LabControl, cài phần mềm, chạy lệnh,
  xem và **gỡ phần mềm đã cài**.
- **Chiếu màn hình một học sinh cho cả lớp**: chuột phải vào máy › Chiếu màn hình máy này cho cả lớp.
- Lưới màn hình cỡ **Vừa** (mặc định): tự sắp xếp để thấy hết các máy trong một màn hình, không phải cuộn.
- Cần cập nhật máy học sinh lên 3.7.0 để có thông tin cấu hình và gỡ phần mềm.

## [3.6.0] – 2026-12-07
### Thêm
- **Đóng băng tài khoản học sinh (mức 1)**, Windows và Linux: mỗi lần bật máy, tài khoản học sinh trở về bản mẫu; giữ thư mục BaiLam, TuGiaoVien.
  Nguồn ▾ › Đóng băng / Mở băng, hoặc chuột phải vào máy. Helper làm việc này lúc khởi động (Linux: trước màn hình đăng nhập).
- **Chạy lệnh** và **cài phần mềm** trên nhiều máy cùng lúc (Mở ứng dụng ▾), có quyền quản trị qua Helper, xem kết quả từng máy.
- **Danh sách trắng web**: Chặn web ▾ › Chỉ cho phép các trang chọn (Chrome, Edge, Brave, Chromium, Firefox).
- Trắc nghiệm: **ảnh minh họa** cho câu hỏi; **trộn câu hỏi / đáp án** riêng cho từng máy.
- Cần cập nhật máy học sinh lên 3.6.0 (nút **Cập nhật**) để dùng các tính năng mới.

## [3.5.1] – 2026-12-07
### Sửa lỗi
- Bỏ phần "giảm RAM" của 3.5.0 (đường ảnh `lcimg`, chỉ xin ảnh máy đang hiện, mimalloc), quay về cách truyền ảnh của bản 3.3.1/3.4.x
  đã chạy ổn định. Bản 3.5.0 gặp lỗi trình chiếu và có phòng máy không nhận máy học sinh.
- Giữ nguyên các tính năng sau 3.3.1: mở máy từ xa (Wake-on-LAN), Tác giả & góp ý, ủng hộ tác giả, khóa chỉ hiện
  "Máy đã bị giáo viên khóa", mở xem là điều khiển ngay, không hiện chỉ báo "đang xem".

## [3.5.0] – 2026-11-28
### Thêm
- **Mở máy từ xa (Wake-on-LAN)**: Nguồn ▾ › Mở máy, hoặc chuột phải vào máy đang tắt. Máy học sinh báo địa chỉ MAC khi vào lớp
  (cần cập nhật máy học sinh lên 3.5.0 và bật Wake-on-LAN trong BIOS).

### Cải tiến
- Giảm RAM và CPU của phần mềm giáo viên:
  - Ảnh màn hình học sinh được đưa thẳng dạng JPEG vào giao diện (giao thức nội bộ `lcimg`), không còn đổi sang base64/JSON.
  - Gom cập nhật ảnh thu nhỏ, không vẽ lại cả lớp cho từng máy.
  - Chỉ xin ảnh thu nhỏ của các máy đang hiện trên màn hình; ngừng hẳn khi cửa sổ LabControl bị thu nhỏ hoặc đang xem dạng danh sách.
  - Dùng bộ cấp phát bộ nhớ mimalloc (ít phân mảnh hơn).
- Xem / điều khiển một máy học sinh mượt hơn (khung hình cũng đi theo đường mới).

## [3.4.1] – 2026-11-28
### Thêm
- Mục **Tác giả & góp ý** (nút **Góp ý** ở thanh bên trái): tên tác giả Ngô Văn Hưng, email liên hệ hỗ trợ,
  ô góp ý / báo lỗi / đề xuất tính năng (mở ứng dụng thư với nội dung điền sẵn), và thông tin ủng hộ tác giả (mã VietQR Vietcombank).
- Trang Giới thiệu và README ghi tên tác giả.

## [3.4.0] – 2026-11-28
### Bỏ
- Bỏ ảnh/video nền màn hình khóa (gây mất kết nối ở phòng nhiều máy). Máy giáo viên và máy học sinh tự xóa dữ liệu cũ.
- Bỏ chỉ báo "Giáo viên đang xem màn hình của bạn" trên máy học sinh.

### Thay đổi
- Màn hình khóa chỉ hiện "Máy đã bị giáo viên khóa", không kèm lời nhắn.
- Mở xem một máy là **điều khiển được ngay**, không cần bấm nút Điều khiển (bấm "Thôi điều khiển" để chỉ xem).
- Cần cập nhật máy học sinh (nút **Cập nhật**).

## [3.3.1] – 2026-11-28
### Sửa lỗi
- Sau khi cập nhật máy học sinh lên 3.3.0, các máy liên tục mất kết nối rồi nối lại (ảnh thu nhỏ chập chờn, số máy trực tuyến nhảy lung tung).
  Nguyên nhân: máy giáo viên gửi ảnh/video nền màn hình khóa cho cả phòng cùng một lúc, lệnh hỏi trạng thái bị kẹt sau dữ liệu lớn
  nên máy giáo viên tưởng máy học sinh không trả lời và ngắt kết nối, rồi gửi lại từ đầu.
  Nay chỉ gửi cho 3 máy một lúc, chia gói nhỏ và luôn ưu tiên lệnh thường.
- Video nền được thu nhỏ còn 960×540 và giới hạn 20 MB để gửi nhanh qua mạng LAN.

## [3.3.0] – 2026-11-28
### Thay đổi
- **Khóa máy bấm là khóa ngay**, không hiện hộp gõ lời nhắn. Các máy đang chọn (hoặc cả lớp) đã khóa thì nút đổi thành **Mở khóa**.
- Chọn máy kiểu quen thuộc: bấm để chọn một máy, **Ctrl/⌘ + bấm** để chọn nhiều máy, **Shift + bấm** chọn một dải, **Ctrl/⌘ + A** chọn tất cả, **Esc** bỏ chọn.

### Thêm
- Cài đặt › **Màn hình khóa**: dòng chữ, **ảnh hoặc video nền** (video được cắt thành khung hình chạy lặp lại). Máy giáo viên gửi trước tới máy học sinh, nên khóa là hiện ngay.
- Chuột phải vào máy: **Mở trang web…**, **Mở ứng dụng…**, và bỏ chặn riêng từng thứ cho máy đó: **Mở web**, **Bỏ chặn ứng dụng**, **Bật tiếng**, **Tắt chế độ thi**.
- Cần cập nhật máy học sinh lên 3.3.0 (nút **Cập nhật**) để hiện ảnh/video nền. Máy bản cũ vẫn khóa được, với nền mặc định.

## [3.2.2] – 2026-11-25
### Thêm
- Nút **Tắt tiếng** trên thanh công cụ: tắt loa máy học sinh (cả lớp, máy đang chọn hoặc từng máy).
  Học sinh tự bật lại sẽ bị tắt lại sau khoảng 1,5 giây; bỏ giới hạn thì tiếng trở lại.
- Ô máy hiện biểu tượng loa gạch khi máy đang bị tắt tiếng.
- Windows dùng Core Audio; Linux dùng `pactl` (PulseAudio/PipeWire) hoặc `amixer`.
- Cần cập nhật máy học sinh (nút **Cập nhật**) để dùng tính năng này.
- Phần mềm giáo viên có bản **macOS** (`.dmg`, chạy cả chip Apple và Intel), điều khiển được máy học sinh Windows và Linux.

## [3.2.1] – 2026-11-25

### Thêm – giới hạn riêng từng máy
- Chặn web / Chặn ứng dụng / Chế độ thi / Bỏ giới hạn áp dụng cho **các máy đang chọn**; không chọn máy nào thì cho cả lớp
  (như các lệnh khác). Áp dụng cho cả lớp sẽ xóa mọi giới hạn riêng.
- Chuột phải vào máy: **Bỏ giới hạn cho máy này** (ví dụ cả lớp bị chặn web nhưng một máy cần mở web) và
  **Dùng giới hạn chung của lớp**. Máy có giới hạn riêng có biểu tượng trên ô và đầu trang hiện "N máy có giới hạn riêng".

### Sửa
- Vài chữ "trang web" chưa được dịch sang tiếng Anh.

## [3.2.0] – 2026-11-25

### Thêm
- **Tiếng Anh** cho toàn bộ phần mềm: giao diện máy giáo viên, thông báo, file kết quả trắc nghiệm (CSV) và các cửa sổ trên
  máy học sinh (màn hình khóa, tin nhắn, bài trắc nghiệm, dải chế độ thi, thông báo nhận file). Máy học sinh tự đổi theo
  ngôn ngữ giáo viên chọn. Thêm ngôn ngữ mới chỉ cần một bảng dịch (`console/src/i18n.ts`, `agent/src/i18n.rs`).
- **Giao diện tùy biến** (Cài đặt › Giao diện & ngôn ngữ), xem trước ngay khi chỉnh, bấm Hủy để trả lại:
  - chế độ Sáng / Tối / Theo hệ thống;
  - màu nhấn: 9 màu có sẵn hoặc tự chọn màu bất kỳ (chữ trên nút tự đổi đen/trắng cho dễ đọc);
  - 6 hình nền chuyển màu (Cực quang, Đại dương, Hoàng hôn, Rừng, Oải hương, Trơn);
  - độ kính trong suốt 0–100% (0 = tắt hẳn cho máy yếu);
  - cỡ giao diện 90–125%; bo góc Ít / Vừa / Nhiều; nút Khôi phục mặc định.

## [3.1.3] – 2026-11-25

### Sửa – nhiều phòng máy chung một mạng
- Máy học sinh **đã đặt tên phòng** chỉ ghép với máy giáo viên báo **đúng tên phòng đó**; không còn thử mật khẩu với
  máy giáo viên phòng khác hoặc máy giáo viên chưa đặt tên phòng (trước đây máy phòng 2 hiện ở mục "Chưa ghép" của phòng 1).
- Máy học sinh không đặt tên phòng mà đã ghép với một máy giáo viên thì không tự ghép thêm với máy giáo viên lạ.
- So tên phòng không phân biệt hoa thường và khoảng trắng ("P.Tin 2" = "p.tin2").
- Ghép sai với một máy giáo viên thì chờ lâu dần (30 giây → 30 phút) và chỉ khóa thử với máy giáo viên đó,
  không làm máy học sinh bị khóa ghép với máy giáo viên phòng mình.
- Máy giáo viên không đưa máy của phòng khác vào danh sách "Chưa ghép".

## [3.1.2] – 2026-11-25

### Sửa
- Màn hình học sinh **nhấp nháy liên tục** khi vừa khóa máy vừa trình chiếu toàn màn hình: hai cửa sổ toàn màn hình
  giành nhau tiêu điểm. Nay khóa máy được ưu tiên – cửa sổ trình chiếu tạm ẩn, mở khóa thì trình chiếu hiện lại;
  bắt đầu trình chiếu toàn màn hình (vốn đã khóa bàn phím, chuột) thì tự bỏ màn hình khóa.

## [3.1.1] – 2026-11-25

### Gửi file hoàn chỉnh
- Gửi **cả thư mục** (giữ nguyên thư mục con), tối đa 2.000 file / 4 GB một lần.
- **Kéo file hoặc thư mục từ máy tính thả vào cửa sổ** LabControl để gửi cho máy đang chọn hoặc cả lớp.
- **Bảng tiến độ** góc dưới phải: số file đã gửi / tổng, báo xong, liệt kê máy bị lỗi (ghi cả vào Nhật ký).
- Máy học sinh **báo cho học sinh** khi nhận xong ("Giáo viên vừa gửi N file…") và mở thư mục TuGiaoVien
  (không tự mở khi đang ở chế độ thi).
- Gửi tuần tự từng file cho mỗi máy, đoạn 64 KB: gửi cho cả lớp không chiếm nhiều bộ nhớ máy giáo viên.

### Sửa
- Kéo thả trong **Sơ đồ phòng** không hoạt động trên Windows (WebView2 tắt kéo thả HTML5 khi ứng dụng nhận file thả từ ngoài).
  Nay kéo thả bằng con trỏ, chạy trên mọi hệ điều hành.

## [3.1.0] – 2026-11-25

### Giao diện mới
- Phong cách tối giản, lớp "kính" trong suốt: thanh bên và thanh công cụ nổi, bo góc lớn, nút dạng viên thuốc,
  menu và hộp thoại kính mờ, thông báo dạng viên ở giữa đáy màn hình, nền chuyển màu nhẹ; nền tối được làm lại.
- Ô màn hình học sinh: thẻ bo tròn, ảnh bo góc đồng tâm, ô chọn và nút điều khiển chỉ hiện khi rê chuột.
- Tùy chọn **Hiệu ứng kính trong suốt** (Cài đặt › Hình ảnh & tốc độ) để tắt trên máy giáo viên yếu.
  Kính chỉ dùng cho khung giao diện, không dùng cho ô màn hình học sinh, để lớp đông máy vẫn mượt.

### Khác
- Tài liệu và chú thích mã không còn nhắc tên phần mềm thương mại khác.

## [3.0.4] – 2026-11-25

### Sửa
- Ô màn hình học sinh bị kéo cao bằng cả cửa sổ khi máy học sinh đang mở ứng dụng: dòng tên ứng dụng trong ô dùng trùng
  tên lớp CSS `app` với khung chính của giao diện. Đã đổi tên và kiểm tra với 44 máy trên Chromium (WebView2) và WebKitGTK.

## [3.0.3] – 2026-11-25

### Sửa
- Lưới màn hình học sinh bị kéo dài rất cao, ảnh dồn xuống đáy ô trên một số máy Linux (WebKitGTK cũ không hỗ trợ đúng `aspect-ratio`).
  Ô màn hình nay dùng khung cố định 16:10, hiển thị đúng trên mọi phiên bản.

## [3.0.2] – 2026-11-23

### Thêm
- **Báo bản mới cho máy giáo viên**: LabControl tự kiểm tra GitHub khi mở và mỗi 12 giờ, hiện dải "Đã có LabControl x.y.z – Xem & tải về".
  Có nút "Kiểm tra bản mới" trong Cài đặt › Giới thiệu.
- **Cập nhật máy học sinh từ xa**: bộ cài máy giáo viên mang theo Agent cùng phiên bản (Windows + Linux).
  Nút "N máy dùng bản cũ · Cập nhật" gửi bản mới xuống; Helper (quyền hệ thống) kiểm tra chữ ký của giáo viên
  và mã băm SHA-256, cài đặt rồi khởi động lại Agent. Có thể chọn file Agent khác trong Cài đặt › Cài máy học sinh.

### Sửa
- Lệnh lạ từ phiên bản khác không còn làm ngắt kết nối.

### Lưu ý
- Máy học sinh đang dùng 3.0.0 / 3.0.1 phải cài lại bằng tay **một lần** lên 3.0.2; từ đó về sau cập nhật từ xa được.

## [3.0.1] – 2026-11-23

### Thêm
- **Mở ứng dụng** trên máy học sinh: nhập tên chương trình, đường dẫn hoặc lệnh; có nút chọn nhanh (Word, Excel, PowerPoint,
  Paint, LibreOffice...) và danh sách ứng dụng riêng trong Cài đặt › Danh sách chặn.

### Sửa
- Trình chiếu toàn màn hình: học sinh không còn thoát ra màn hình chính được (chặn bàn phím, chuột như màn hình khóa;
  bị thu nhỏ thì tự phóng lại).
- Ô màn hình học sinh bị kéo dài xuống dưới khi các máy có tỉ lệ màn hình khác nhau.

## [3.0.0] – 2026-11-23

Đổi cách kết nối: **máy học sinh tự tìm và tự nối về máy giáo viên**, ghép bằng **mật khẩu phòng**.
Giao diện máy giáo viên làm lại hoàn toàn.

### Kết nối và ghép máy
- Máy học sinh gửi tín hiệu tìm máy giáo viên (UDP 47901), máy giáo viên trả lời; máy học sinh nối TLS về cổng 47900 của máy giáo viên.
  Máy học sinh không mở cổng nào, không cần mở tường lửa.
- Ghép lần đầu bằng mật khẩu phòng (SPAKE2 + xác nhận HMAC gắn với phiên TLS), sau đó dùng chữ ký Ed25519. Không còn phải chép "mã giáo viên".
- Tùy chọn tên phòng (nhiều phòng chung mạng), địa chỉ IP máy giáo viên cố định (mạng chặn quảng bá), tắt nhận máy mới, đổi mật khẩu phòng từ xa.
- Tab "Chưa ghép" hiện máy nhập sai mật khẩu. Giới hạn 10 lần sai / 5 phút trên mỗi máy học sinh.
- Dịch vụ **Helper** (Windows Service / systemd) giữ mật khẩu phòng và thực hiện chặn web.

### Giao diện máy giáo viên
- Bố cục mới: thanh biểu tượng bên trái (Lớp học, Bài & kiểm tra, Nhật ký, Cài đặt, Nền tối), thanh công cụ lớn có menu thả xuống.
- Thanh lọc: chọn tất cả, tab Tất cả / Trực tuyến / Ngoại tuyến / Chưa ghép, tìm kiếm, sắp xếp, cỡ ảnh S/M/L.
- Ba kiểu xem: lưới màn hình, **sơ đồ phòng** kéo thả (xếp tự động theo tên), danh sách. Đặt tên hiển thị cho máy; máy ngoại tuyến vẫn hiện.
- Cài đặt dạng hộp thoại nhiều mục; nền tối; màu nhận diện xanh ngọc.

### Thêm
- Chặn trang web (file hosts, qua Helper), chặn công cụ hệ thống, chặn ứng dụng theo tên, đóng ứng dụng đang mở.
- Chế độ thi: dải "Đang trong giờ kiểm tra", đóng trình duyệt / ứng dụng nhắn tin / điều khiển từ xa / công cụ hệ thống.
- Giới hạn tự hết hạn sau 3 phút nếu máy giáo viên ngừng gửi lại (Console bị tắt ngang).
- Bài tập: giao bài (thư mục BaiLam + DE-BAI.txt), thu bài về máy giáo viên theo từng máy.
- Trắc nghiệm: soạn nhanh bằng văn bản, đếm giờ, tự nộp khi hết giờ, chấm điểm trực tiếp, xuất CSV. Không gửi đáp án xuống máy học sinh.
- Nhật ký buổi học.
- Bộ cài máy giáo viên tự mở tường lửa; script `cai-may-hoc-sinh.cmd`, `go-may-hoc-sinh.cmd`.

### Thay đổi không tương thích
- Giao thức 3 không nói chuyện được với Agent / Console bản 2. Cài lại máy học sinh bằng `cai-may-hoc-sinh.cmd`.
- Bỏ lệnh `install --teacher`, `add-teacher`; thay bằng `install --password`, `set-password`, `forget`.

## [2.0.0] – 2026-11-22

Đổi sang mô hình **không cần máy chủ**: máy giáo viên kết nối thẳng tới máy học sinh trong mạng LAN.
Bỏ hẳn Server và PostgreSQL.

### Thêm
- Xem màn hình cả lớp dạng lưới (phóng to/thu nhỏ ô); xem lớn từng máy.
- Điều khiển chuột, bàn phím máy học sinh từ xa.
- Trình chiếu màn hình giáo viên (toàn màn hình hoặc cửa sổ), chỉ gửi vùng thay đổi, máy vào muộn tự nhận trình chiếu.
- Khóa/mở khóa (chặn bàn phím, chuột), tin nhắn, mở trang web, gửi file, tắt máy/khởi động lại/đăng xuất.
- Xác thực bằng chữ ký Ed25519 gắn với phiên TLS; máy học sinh chỉ lưu khóa công khai của giáo viên.
- Chỉ báo "Giáo viên đang xem màn hình của bạn" trên máy học sinh.

### Bỏ
- Server FastAPI, PostgreSQL, đăng nhập nhiều người dùng, nhật ký tập trung (có trong bản 1.0.0).

## [1.0.0] – 2026-11-22

Bản phát hành đầu tiên, tương ứng giai đoạn 1–3 của kế hoạch LabControl.

### Có trong bản này

- **Server (FastAPI + PostgreSQL):**
  - đăng nhập, phân quyền theo vai trò và phạm vi phòng (Giáo viên, Quản lý phòng, Quản trị viên);
  - audit log, xuất CSV;
  - quản lý phòng và máy, đăng ký Agent bằng khóa có hạn dùng;
  - WebSocket thời gian thực, cảnh báo CPU/RAM/ổ đĩa/mất kết nối;
  - TLS tự ký có ghim dấu vân tay, migration Alembic.
- **Agent (Rust):**
  - heartbeat, thông tin phần cứng, người dùng đang đăng nhập;
  - lệnh trong danh sách cho phép;
  - chạy như Windows Service hoặc systemd, tự kết nối lại với thời gian chờ tăng dần.
- **Console (React + Tauri 2):**
  - giao diện Hybrid Modern: Dashboard, phòng máy dạng lưới và sơ đồ kéo thả, chi tiết máy, cảnh báo, nhật ký, cài đặt;
  - chạy dạng ứng dụng Desktop hoặc web.
- Phát hành theo giấy phép **AGPL-3.0-or-later**.
