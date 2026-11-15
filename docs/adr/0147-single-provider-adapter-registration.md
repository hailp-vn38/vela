# ADR 0147 — Một Provider Adapter Registration compile-time

## Status

Accepted

## Context

Kiến thức của một Provider Adapter đang được chia giữa descriptor registry, factory registry, local runtime registry và các nhánh kiểm tra tên adapter. Bỏ sót một nhánh thường không gây lỗi biên dịch mà chỉ lộ khi chạy.

ADR 0043 yêu cầu adapter được chọn và build từ code compile-time, không dùng plugin runtime. ADR 0076 đặt Provider Asset Manager cạnh adapter và đăng ký nó để Provider Runtime Manager chuẩn bị model trước khi build.

## Decision

Mỗi Provider Adapter được compile vào binary có một ProviderAdapterRegistration, được liệt kê trong REGISTRATIONS. Registration là nguồn chung cho descriptor, Provider Factory, kiểm tra desired configuration, credential, deployment configuration, kế hoạch runtime cục bộ và các quy tắc riêng của TTS khi áp dụng.

Provider Registry tra cứu các registration này theo adapter và loại provider. Biến thể factory phải khớp ProviderDescriptor.provider_type; test registry kiểm tra quan hệ đó cùng các phần bắt buộc theo loại. Adapter vẫn được chọn qua typed configuration lúc startup. Thêm, thay hoặc bỏ adapter cần build lại và restart.

Provider Asset Manager vẫn thuộc adapter như ADR 0076 quy định. Chỉ adapter nạp model trên host có local runtime registration và asset manager; adapter remote không có kế hoạch chuẩn bị model cục bộ. Quy tắc TTS như binding, voice catalog và diagnostic cũng được khai báo trong thư mục adapter.

Local registration cũng sở hữu các executable bổ sung có ảnh hưởng tới physical identity. Kokoro VI khai báo G2P executable và worker script bằng `extra_executables`; factory fingerprint chúng theo thứ tự đã khai báo khi plan yêu cầu G2P.

Speaker hiện tiếp tục dùng registration và factory riêng; đưa Speaker vào REGISTRATIONS nằm ngoài phạm vi quyết định này. Quy tắc liên adapter, gồm ủy quyền credential qua LLM Gateway, tiếp tục ở lớp điều phối phù hợp.

## Consequences

- Đường đi compile-time vẫn tuân theo ADR 0043: không có plugin, code discovery hay adapter được nạp lúc runtime.
- Mỗi adapter có một điểm đăng ký, giúp test phát hiện sớm phần khai báo bắt buộc bị thiếu.
- Khi thêm adapter, developer cập nhật thư mục adapter, một dòng trong REGISTRATIONS và enum typed configuration tương ứng.
- local vắng mặt vẫn cho Provider Runtime Manager biết adapter không cần chuẩn bị asset cục bộ, như ADR 0076 yêu cầu.
- Các danh sách tên adapter bên ngoài thư mục adapter được thay bằng thông tin có kiểu từ registration; ngoại lệ liên adapter được giữ tại nơi sở hữu chính sách đó.
