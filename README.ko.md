![PortRipple. USB를 옮겨 꽂는 일은 이제 그만. macOS, Linux, Windows에서 장치를 함께 사용합니다.](docs/guide/ko/hero.webp)

# PortRipple

[English](README.md) · [简体中文](README.zh-CN.md) · [繁體中文](README.zh-TW.md) · [日本語](README.ja.md) · [한국어](README.ko.md) · [MIT](LICENSE)

macOS, Linux, Windows를 함께 쓰다 보면 같은 보안 키나 USB 드라이브를 여러 컴퓨터에 번갈아 꽂게 됩니다. 번거롭고, 자주 꽂고 뺄수록 포트도 닳습니다. PortRipple을 쓰면 장치는 그대로 꽂아 두고 다른 컴퓨터에서 로컬 네트워크로 사용합니다.

**[PortRipple 다운로드](https://github.com/medking82/PortRipple/releases/latest)**

## 모든 컴퓨터가 공유하고 사용합니다

모든 컴퓨터가 같은 앱을 쓰며 정해진 서버가 없습니다. 자기 장치를 공유하면서 다른 컴퓨터의 장치도 동시에 쓸 수 있습니다. 아래 예에서 Mac은 보안 키를 Linux PC와 공유하고 그 PC의 드라이브를 사용합니다.

![Mac은 보안 키를 공유하고 드라이브를 사용하며, Linux PC는 드라이브를 공유하고 보안 키를 사용합니다](docs/guide/ko/both.svg)

'홈'에는 이 컴퓨터가 공유하는 항목과 다른 컴퓨터에서 가져와 쓰는 항목이 함께 표시됩니다.

![왼쪽에 공유 항목 세 개, 오른쪽에 사용 중인 보안 키와 폴더가 있는 홈](docs/guide/ko/home.webp)

## 다른 컴퓨터에 꽂힌 보안 키로 로그인

YubiKey는 Mac에 꽂아 둡니다. Linux 브라우저에는 가상 키로 보입니다. 사이트에서 요청하면 실제 키를 터치하세요. 여러 컴퓨터가 동시에 연결될 수 있고, 키는 요청을 하나씩 처리합니다.

![Linux에서 로그인하고 Mac의 보안 키를 터치합니다](docs/guide/ko/key.svg)

## 드라이브를 공유해도 기존 파일은 그대로

드라이브 전체는 읽기 전용으로 열고, 새 파일을 받을 폴더를 하나 지정합니다. 어떤 공유로도 기존 파일을 바꾸거나 지울 수 없습니다. PortRipple에서 열거나 파일 관리자에 마운트하세요.

![archive는 드라이브 전체를 읽고 drop은 새 파일도 추가합니다. 둘 다 변경하거나 삭제할 수 없습니다](docs/guide/ko/folder.svg)

## 인쇄와 다른 USB 장치

인쇄 서비스(IPP)를 통해 여러 컴퓨터가 프린터 한 대를 함께 씁니다. 스캐너 같은 다른 USB 장치는 USB/IP를 사용합니다. 별도 드라이버가 필요하고 한 번에 한 컴퓨터만 쓸 수 있습니다.

## 허용한 것만 사용할 수 있습니다

처음 설치하면 아무것도 공유하지 않습니다. 공유할 항목은 직접 고르고, 컴퓨터마다 공유 항목별로 SSH 키를 따로 만듭니다. 연결은 OpenSSH를 쓰고 로컬 네트워크 안에서만 이루어집니다. 클라우드나 계정은 필요 없습니다.

![SSH 키 하나로 공유 항목 하나만 열 수 있고, 키가 없으면 접근할 수 없습니다](docs/guide/ko/pair.svg)

## 시작하기

**1. 공유할 항목을 고릅니다.** 장치가 연결된 컴퓨터에서 '공유 추가'를 열고 인쇄 서비스, USB 장치, 폴더 중에서 선택하세요. 보안 키 스위치는 '내 장치'에 있습니다.

![공유 추가에서 폴더와 읽기 및 쓰기 권한 선택](docs/guide/ko/add.webp)

**2. 다른 컴퓨터를 페어링합니다.** '컴퓨터 페어링'에서 공유 항목을 고르고 '코드 만들기'를 누르세요. 다른 컴퓨터의 '다른 컴퓨터 사용'에 이 짧은 코드를 입력합니다. 코드는 한 번만 사용할 수 있으며 10분 후 만료됩니다. 공유하는 컴퓨터에는 SSH 서버가 켜져 있어야 합니다. macOS는 원격 로그인, Linux는 openssh-server입니다. Windows에서 공유할 때는 [SSH를 직접 설정](README.md#pairing)(영어)하세요.

![컴퓨터 페어링 화면에 표시된 코드](docs/guide/ko/pair.webp)

**3. 사용합니다.** 페어링이 끝나면 바로 열립니다. 이후에는 '다른 컴퓨터'에서 찾을 수 있습니다. 폴더는 목록에서 열거나 '마운트'를 선택합니다.

![다른 컴퓨터의 공유 폴더의 파일 보기](docs/guide/ko/open.webp)

'공유 중'에는 이 컴퓨터가 제공하는 모든 항목이 표시됩니다. 여기서 폴더를 일시 중지할 수 있습니다. 여기나 홈에서 휴지통 아이콘을 누르고 확인하면 공유가 해제됩니다.

![공유 중 화면에 폴더 두 개와 프린터 한 대 표시](docs/guide/ko/shared.webp)

## 운영 체제별 지원

|  | macOS | Linux | Windows |
| --- | --- | --- | --- |
| 프린터 공유와 사용 | 지원 | 지원 | 지원 |
| 폴더 공유와 탐색 | 지원 | 지원 | 지원 |
| 파일 관리자에 마운트 | Finder | GNOME 파일 | 파일 탐색기(실험 기능) |
| 보안 키 공유 | 지원(YubiKey로 확인) | HID 장치 권한 필요 | 미확인 |
| 브라우저에서 공유된 키 사용 | 미지원 | 지원 | 미지원 |
| 다른 USB 장치 | 별도 드라이버 필요 | 별도 드라이버 필요 | 별도 드라이버 필요 |

Apple 실리콘 Mac, Ubuntu 26.04 x64, Windows x64용을 제공합니다. 아직 초기 버전이며 Windows 지원은 실험 단계입니다. Windows 버전은 실제 Windows 11 PC에서 테스트합니다.

## 설치와 업데이트

시작할 때와 하루에 한 번 새 버전을 자동으로 확인합니다. 사이드바에 파란색 버전 번호가 나타나면 업데이트할 수 있습니다. 선택하기 전에는 다운로드하지 않으며 '모양'에서 자동 확인을 끌 수 있습니다. Windows 설치본과 AppImage는 바로 교체되고 macOS와 `.deb`는 시스템 설치 프로그램을 엽니다.

GitHub Releases에서 업데이트 목록을 받아 Ed25519 서명을 검증합니다. 다운로드한 설치 파일의 SHA-256 해시도 확인합니다.

```sh
chmod +x PortRipple-x86_64.AppImage
./PortRipple-x86_64.AppImage
```

서버에서 공유할 장치를 선택합니다. 클라이언트마다 별도의 SSH 키를 만들고 공개 키로 실행할 수 있는 명령을 해당 공유 장치로 제한하세요.

브라우저에서 원격 키를 사용하려면 Linux UHID가 필요합니다. USB/IP 드라이버는 별도로 설치해야 합니다. Windows 버전은 시험 단계입니다.

창을 닫으면 최소화됩니다. 업데이트 후 앱을 다시 시작하세요.

Ubuntu에서 모양 설정의 실시간 배경을 선택하면 뒤쪽 창이 비칩니다. 실시간 흐림 및 굴절 효과에는 Blur my Shell이 필요합니다(버전 78에서 테스트). 앱 규칙이 사용되지 않은 기본 상태일 때만 PortRipple 전용 규칙을 적용하며 다른 배경으로 전환하면 복원합니다. 확장이 없거나 기존 규칙이 있으면 투명 효과만 적용됩니다.

[SSH](README.md#pairing) · [MIT](LICENSE)

## 여러 서버와 UPS

Mac과 Ubuntu는 공유와 연결을 동시에 지원합니다. 모든 장치를 0.1.5 이상으로 업데이트하고 같은 작업에 사용하도록 허용한 SSH 별칭을 우선순위대로 최대 8개까지 쉼표로 구분해 입력하세요. 인쇄 예시는 `portripple client printer-a,printer-b 18631`입니다. 새 연결은 사용 가능한 서버로 전환되며 중단된 요청을 재전송하지 않습니다. USB/IP는 다시 연결해야 합니다. Linux에서는 예비 키를 각각 등록하고 전환 후 다시 인증하세요.

하나의 UPS로 Mac과 PC에 전원을 공급한다면 데이터 케이블은 Mac에 연결하고 [NUT](https://networkupstools.org/docs/man/macosx-ups.html)를 사용하세요. Windows 또는 Ubuntu에서 netclient 모드로 실제 전원을 공급하는 UPS를 모니터링하세요. 네트워크 장비에도 예비 전원을 공급하고 UPS는 자동 전환 대상에서 제외하세요.

## Rust CLI 및 MCP

패키지의 `portripple` 또는 AppImage를 실행합니다. macOS에서는 `PortRipple.app/Contents/MacOS`에 있습니다. Windows에서는 `portripple.exe`를 사용합니다.

```sh
portripple doctor --json
portripple status --json
portripple devices --json
portripple install --apply --json
portripple mcp
```

`install --apply`로 사용자용 CLI와 MCP를 설치하고 반환된 `command`와 `args`를 에이전트에 등록합니다. `rollback --apply`로 이전 복사본을 복원합니다. Windows에서는 별도 배포본으로 실행합니다. `update`로 서명을 확인하고 `update --apply`로 설치 프로그램을 열거나 AppImage를 교체합니다.

```sh
portripple plan configure printer ipp 631
portripple pool lab primary,backup --apply
portripple pools --json
portripple client @lab 18631
```

새 설정 명령은 미리 본 후 `--apply`로 적용합니다. 기존 `share`와 `unshare`는 즉시 적용됩니다. 풀에는 페어링된 대체 가능한 장치의 별칭만 지정합니다. 다음 실행부터 적용됩니다. `key-auto`는 Linux HID 소켓이 필요합니다. 마운트된 드라이브를 내보내지 마세요.

화면은 16개 언어를 지원하며 중국어와 일본어는 선택한 언어의 글자 모양으로 표시합니다. 아랍어처럼 오른쪽에서 왼쪽으로 쓰는 문자는 아직 지원하지 않습니다. 파일 이름은 Unicode로 전송되어 Windows 코드 페이지의 영향을 받지 않습니다. Windows에서 JSON 출력은 ASCII만 포함하고 다른 출력은 콘솔 코드 페이지를 따릅니다.

`mcp`는 표준 입출력을 사용합니다. `portripple_` 도구 10개는 기본적으로 조회와 미리보기만 지원합니다. 신뢰하는 로컬 에이전트에서만 `mcp --allow-write`를 활성화하고 사용자 승인 후 `confirm: true`를 전달합니다. SSH 페어링, 드라이버 설치, PIN 입력과 터치는 로컬에서 처리합니다.

## 저장소 공유

서버에 디스크를 마운트한 상태에서 공유 추가 메뉴로 폴더와 권한을 선택합니다. '공유 중'의 '읽기 전용' 또는 '읽기 및 쓰기' 버튼으로 변경할 수 있습니다. 각 공유마다 강제 명령이 설정된 SSH 키와 별칭을 따로 연결합니다. 클라이언트에서 새 연결의 저장소를 선택합니다. `~/.portripple/storage-hosts`에 별칭을 한 줄에 하나씩 등록할 수 있습니다.

```sh
portripple storage share archive ro "/media/usb"
portripple storage share drop rw "/media/usb/PortRipple"
portripple storage access drop ro
portripple storage access drop rw
portripple storage list archive
portripple storage mount archive
portripple storage mount drop
portripple storage unmount drop   # macOS
portripple storage put drop report.pdf ./report.pdf
portripple storage get drop report.pdf ./copy.pdf
```

읽기 전용 디스크와 쓰기 가능한 폴더에는 서로 다른 별칭을 사용합니다. 쓰기 가능한 폴더에서는 파일과 폴더를 새로 만들 수 있습니다. 저장할 때 파일 이름을 바꾸거나 기존 파일을 교체하는 앱은 저장에 실패할 수 있습니다. Windows 서버에서 업로드를 받으려면 하드 링크 지원이 필요합니다.

### 파일 관리자에서 네트워크 드라이브 열기

macOS Finder는 `mount_webdav`를 사용합니다. Ubuntu GNOME 파일에는 `gio`와 GVfs DAV 백엔드가 필요합니다. Windows 파일 탐색기에서는 WebClient 서비스를 활성화하고 사용 가능한 드라이브 문자를 확보하세요. Windows 지원은 실험 단계입니다.

쓰기 가능한 볼륨에는 비어 있지 않은 새 파일만 복사하세요. 빈 파일은 앱에서 업로드하세요. 기존 파일은 편집하거나 덮어쓰거나 삭제할 수 없습니다. 전송을 확인할 때까지 원본을 보관하세요.

WebDAV는 클라이언트의 루프백에서만 작동하며 LAN에서는 SSH를 통해 파일을 전송합니다. 작업을 마치면 파일 관리자에서 네트워크 드라이브를 꺼내거나 연결을 끊으세요. macOS에서는 마운트한 공유가 다음 로그인과 프로세스 충돌 후에 자동으로 복구되며, 서버가 오프라인이면 다시 연결될 때까지 기다립니다. Finder에서 꺼내면 다음 로그인까지 멈추고, `portripple storage unmount 별칭`으로 완전히 중지합니다.

### Linux 서버에 USB 드라이브 다시 연결하기

새 공유를 만들 때 PortRipple은 식별 가능한 USB 드라이브의 지문을 기록합니다. 기존 공유는 실제 장치를 확인한 다음 두 공유 모두 접근할 수 있는 상태에서 Linux 서버에서 아래 명령을 실행하세요.

```sh
portripple storage remember archive
portripple storage remember drop
```

같은 드라이브를 원래 경로에 다시 마운트하면 USB 일련번호, 파일 시스템 UUID, 폴더 식별 정보를 확인하고 일치할 때 기존 권한을 적용합니다. 식별 정보가 없거나 확인에 실패하면 장치를 확인한 후 해당 공유를 다시 만드세요. 일시 중지된 공유는 그대로 유지됩니다. 필요한 경우 클라이언트에서 네트워크 드라이브를 다시 마운트하세요.
