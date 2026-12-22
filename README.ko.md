![PortRipple](docs/guide/hero.svg)

# PortRipple · 로컬 네트워크 USB 공유

[English](README.md) · [简体中文](README.zh-CN.md) · [繁體中文](README.zh-TW.md) · [日本語](README.ja.md) · [한국어](README.ko.md)

SSH를 통해 보안 키, IPP 프린터, USB/IP 장치를 여러 컴퓨터와 공유합니다. 기본 상태에서는 어떤 장치도 공유되지 않습니다.

[PortRipple 다운로드](https://github.com/medking82/PortRipple/releases/latest)

## 로컬 네트워크의 컴퓨터 연결

macOS, Linux, Windows 모두 서버와 클라이언트 역할을 동시에 수행할 수 있습니다. 지원 장치는 플랫폼에 따라 다르며 Windows 버전은 실험 단계입니다. SSH 호스트 지문을 확인하고 각 키의 접근 범위를 공유 항목 하나로 제한하세요.

![로컬 네트워크의 컴퓨터 연결](docs/guide/pair.svg)

<details>
<summary>공유할 서비스 선택</summary>

프린터 한 대에 전용 IPP 포트를 사용합니다. USB/IP는 별도 드라이버가 필요하며 한 번에 한 대만 장치를 가져올 수 있습니다.

![공유할 서비스 선택](docs/guide/en/add.webp)

</details>

<details>
<summary>클라이언트 페어링</summary>

클라이언트와 공유 항목별로 SSH 키를 만들고 서버 지문을 확인한 뒤 별칭을 설정합니다.

![클라이언트 페어링](docs/guide/en/guide.webp)

</details>

## Ubuntu에서 Mac의 보안 키 사용

YubiKey는 Mac에 꽂아 둡니다. Ubuntu 브라우저는 가상 HID 장치로 인증을 요청합니다. 안내가 표시되면 실제 키를 터치하세요.

![Ubuntu에서 Mac의 보안 키 사용](docs/guide/auth.svg)

## 지정한 폴더에만 쓰기 허용

서버에 드라이브를 마운트한 상태로 `archive`를 통해 드라이브 전체를 읽고 `drop`을 통해 지정한 폴더에 파일과 폴더를 만듭니다. 기존 항목은 덮어쓰거나 삭제할 수 없습니다.

![지정한 폴더에만 쓰기 허용](docs/guide/perm.svg)

<details>
<summary>서버에서 폴더 권한 설정</summary>

저장소에서 폴더와 권한을 선택합니다. 두 번째 공유 항목은 별도로 만드세요.

![서버에서 폴더 권한 설정](docs/guide/en/storage.webp)

</details>

<details>
<summary>클라이언트에서 파일 탐색</summary>

원격 연결에서 저장소 연결을 추가하고 페어링한 SSH 별칭을 입력합니다. 앱에서 파일을 탐색하거나 **마운트**를 선택해 시스템 파일 관리자에서 엽니다.

![클라이언트에서 파일 탐색](docs/guide/en/browse.webp)

</details>

### 파일 관리자에서 네트워크 드라이브 열기 · 0.3.3

macOS Finder는 `mount_webdav`를 사용합니다. Ubuntu GNOME 파일에는 `gio`와 GVfs DAV 백엔드가 필요합니다. Windows 파일 탐색기에서는 WebClient 서비스를 활성화하고 사용 가능한 드라이브 문자를 확보하세요. Windows 지원은 실험 단계입니다.

![파일 관리자에서 네트워크 드라이브 열기](docs/guide/mount.svg)

쓰기 가능한 볼륨에는 비어 있지 않은 새 파일만 복사하세요. 빈 파일은 앱에서 업로드하세요. 기존 파일은 편집하거나 덮어쓰거나 삭제할 수 없습니다. 전송을 확인할 때까지 원본을 보관하세요.

WebDAV는 클라이언트의 루프백에서만 작동하며 LAN에서는 SSH를 통해 파일을 전송합니다. 작업을 마치면 파일 관리자에서 네트워크 드라이브를 꺼내거나 연결을 끊으세요. macOS에서는 마운트한 공유가 다음 로그인과 프로세스 충돌 후에 자동으로 복구되며, 서버가 오프라인이면 다시 연결될 때까지 기다립니다. Finder에서 꺼내면 다음 로그인까지 멈추고, `portripple storage unmount 별칭`으로 완전히 중지합니다.

## 업데이트 확인

시작할 때와 하루에 한 번 새 버전을 자동으로 확인합니다. 사이드바에 파란색 버전 번호가 나타나면 업데이트할 수 있습니다. 선택하기 전에는 다운로드하지 않으며 '모양'에서 자동 확인을 끌 수 있습니다. Windows 설치본과 AppImage는 바로 교체되고 macOS와 `.deb`는 시스템 설치 프로그램을 엽니다.

GitHub Releases에서 업데이트 목록을 받아 Ed25519 서명을 검증합니다. 다운로드한 설치 파일의 SHA-256 해시도 확인합니다.

![업데이트 확인](docs/guide/upd.svg)

<details>
<summary>모양 설정에서 업데이트 확인</summary>

업데이트를 확인하고 다운로드를 승인합니다. 설치가 끝나면 앱을 다시 시작하세요.

![모양 설정에서 업데이트 확인](docs/guide/en/appearance.webp)

</details>

macOS arm64 · Ubuntu 26.04 x64 · Windows x64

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

서버에 디스크를 마운트한 상태에서 공유 추가 메뉴로 폴더와 권한을 선택합니다. 공유 목록의 RO 또는 RW로 변경할 수 있습니다. 각 공유마다 강제 명령이 설정된 SSH 키와 별칭을 따로 연결합니다. 클라이언트에서 새 연결의 저장소를 선택합니다. `~/.portripple/storage-hosts`에 별칭을 한 줄에 하나씩 등록할 수 있습니다.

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

### Linux 서버에 USB 드라이브 다시 연결하기

새 공유를 만들 때 PortRipple은 식별 가능한 USB 드라이브의 지문을 기록합니다. 기존 공유는 실제 장치를 확인한 다음 두 공유 모두 접근할 수 있는 상태에서 Linux 서버에서 아래 명령을 실행하세요.

```sh
portripple storage remember archive
portripple storage remember drop
```

같은 드라이브를 원래 경로에 다시 마운트하면 USB 일련번호, 파일 시스템 UUID, 폴더 식별 정보를 확인하고 일치할 때 기존 권한을 적용합니다. 식별 정보가 없거나 확인에 실패하면 장치를 확인한 후 해당 공유를 다시 만드세요. 일시 중지된 공유는 그대로 유지됩니다. 필요한 경우 클라이언트에서 네트워크 드라이브를 다시 마운트하세요.
