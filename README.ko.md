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

![공유할 서비스 선택](docs/guide/ko/add.png)

</details>

<details>
<summary>클라이언트 페어링</summary>

클라이언트와 공유 항목별로 SSH 키를 만들고 서버 지문을 확인한 뒤 별칭을 설정합니다.

![클라이언트 페어링](docs/guide/ko/guide.png)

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

![서버에서 폴더 권한 설정](docs/guide/ko/storage.png)

</details>

<details>
<summary>클라이언트에서 파일 탐색</summary>

원격 연결에서 저장소 연결을 추가하고 페어링한 SSH 별칭을 입력한 뒤 엽니다.

![클라이언트에서 파일 탐색](docs/guide/ko/browse.png)

</details>

## 업데이트 확인

GitHub Releases에서 업데이트 목록을 받아 Ed25519 서명을 검증합니다. 다운로드한 설치 파일의 SHA-256 해시도 확인합니다.

![업데이트 확인](docs/guide/upd.svg)

<details>
<summary>모양 설정에서 업데이트 확인</summary>

업데이트를 확인하고 다운로드를 승인합니다. 설치가 끝나면 앱을 다시 시작하세요.

![모양 설정에서 업데이트 확인](docs/guide/ko/appearance.png)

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

`mcp`는 표준 입출력을 사용합니다. `portripple_` 도구 10개는 기본적으로 조회와 미리보기만 지원합니다. 신뢰하는 로컬 에이전트에서만 `mcp --allow-write`를 활성화하고 사용자 승인 후 `confirm: true`를 전달합니다. SSH 페어링, 드라이버 설치, PIN 입력과 터치는 로컬에서 처리합니다.

## 저장소 공유

서버에 디스크를 마운트한 상태에서 공유 추가 메뉴로 폴더와 권한을 선택합니다. 공유 목록의 RO 또는 RW로 변경할 수 있습니다. 각 공유마다 강제 명령이 설정된 SSH 키와 별칭을 따로 연결합니다. 클라이언트에서 새 연결의 저장소를 선택합니다. `~/.portripple/storage-hosts`에 별칭을 한 줄에 하나씩 등록할 수 있습니다.

```sh
portripple storage share archive ro "/media/usb"
portripple storage share drop rw "/media/usb/PortRipple"
portripple storage access drop ro
portripple storage access drop rw
portripple storage list archive
portripple storage put drop report.pdf ./report.pdf
portripple storage get drop report.pdf ./copy.pdf
```

읽기 전용 디스크와 쓰기 가능한 폴더에 별도 별칭을 사용합니다. 앱에서 파일과 폴더를 새로 만들 수 있고 덮어쓰기, 삭제, 링크, 경로 이탈은 차단됩니다. Windows 서버는 하드 링크를 지원해야 합니다. Linux에서 재부팅하거나 다시 마운트하면 볼륨을 확인하고 공유를 다시 만드세요.
