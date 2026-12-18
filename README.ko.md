<img src="assets/PortRipple.png" alt="PortRipple" width="88">

# PortRipple · 로컬 네트워크 USB 공유

[English](README.md) · [简体中文](README.zh-CN.md) · [繁體中文](README.zh-TW.md) · [日本語](README.ja.md) · [한국어](README.ko.md)

SSH를 통해 보안 키, IPP 프린터, USB/IP 장치를 여러 컴퓨터와 공유합니다. 기본 상태에서는 어떤 장치도 공유되지 않습니다.

[다운로드](https://github.com/medking82/PortRipple/releases/latest) · macOS arm64 · Ubuntu 26.04 x64 · Windows x64

```sh
chmod +x PortRipple-x86_64.AppImage
./PortRipple-x86_64.AppImage
```

서버에서 공유할 장치를 선택합니다. 클라이언트마다 별도의 SSH 키를 만들고 공개 키로 실행할 수 있는 명령을 해당 공유 장치로 제한하세요.

브라우저에서 원격 키를 사용하려면 Linux UHID가 필요합니다. USB/IP 드라이버는 별도로 설치해야 합니다. Windows 버전은 시험 단계입니다.

창을 닫으면 최소화됩니다. 0.1.1부터 모양 설정에서 업데이트 확인을 누르세요. 서명을 검증한 후 설치 프로그램이 열리거나 AppImage 파일이 교체됩니다. 업데이트 후 앱을 다시 시작하세요.

Ubuntu에서 모양 설정의 실시간 배경을 선택하면 뒤쪽 창이 비칩니다. 실시간 흐림 및 굴절 효과에는 Blur my Shell이 필요합니다(버전 78에서 테스트). 앱 규칙이 사용되지 않은 기본 상태일 때만 PortRipple 전용 규칙을 적용하며 다른 배경으로 전환하면 복원합니다. 확장이 없거나 기존 규칙이 있으면 투명 효과만 적용됩니다.

[SSH](README.md#pairing) · [MIT](LICENSE)

## 여러 서버와 UPS

Mac과 Ubuntu는 공유와 연결을 동시에 지원합니다. 모든 장치를 0.1.5 이상으로 업데이트하고 같은 작업에 사용하도록 허용한 SSH 별칭을 우선순위대로 최대 8개까지 쉼표로 구분해 입력하세요. 인쇄 예시는 `yubiswitch client printer-a,printer-b 18631`입니다. 새 연결은 사용 가능한 서버로 전환되며 중단된 요청을 재전송하지 않습니다. USB/IP는 다시 연결해야 합니다. Linux에서는 예비 키를 각각 등록하고 전환 후 다시 인증하세요.

하나의 UPS로 Mac과 PC에 전원을 공급한다면 데이터 케이블은 Mac에 연결하고 [NUT](https://networkupstools.org/docs/man/macosx-ups.html)를 사용하세요. Windows 또는 Ubuntu에서 netclient 모드로 실제 전원을 공급하는 UPS를 모니터링하세요. 네트워크 장비에도 예비 전원을 공급하고 UPS는 자동 전환 대상에서 제외하세요.
