![PortRipple. USB를 옮겨 꽂는 일은 이제 그만. macOS, Linux, Windows에서 장치를 함께 사용합니다.](docs/guide/ko/hero.webp)

# PortRipple

[English](README.md) · [简体中文](README.zh-CN.md) · [繁體中文](README.zh-TW.md) · [日本語](README.ja.md) · [한국어](README.ko.md) · [GPL-3.0](LICENSE)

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

**2. 다른 컴퓨터를 페어링합니다.** '컴퓨터 페어링'에서 공유 항목을 고르고 '코드 만들기'를 누르세요. 다른 컴퓨터의 '다른 컴퓨터 사용'에 이 짧은 코드를 입력합니다. 코드는 한 번만 사용할 수 있으며 10분 후 만료됩니다. 공유하는 컴퓨터에는 SSH 서버가 켜져 있어야 합니다. macOS는 원격 로그인, Linux는 openssh-server, Windows는 '설정 → 시스템 → 선택적 기능'에서 추가하고 시작하는 OpenSSH 서버입니다. Windows에서 짧은 코드로 공유하려면 0.4.3이 필요합니다.

![컴퓨터 페어링 화면에 표시된 코드](docs/guide/ko/pair.webp)

**3. 사용합니다.** 페어링이 끝나면 바로 열립니다. 이후에는 '다른 컴퓨터'에서 찾을 수 있습니다. 폴더는 목록에서 열거나 '마운트'를 선택합니다.

![다른 컴퓨터의 공유 폴더의 파일 보기](docs/guide/ko/open.webp)

'공유 중'에는 이 컴퓨터가 제공하는 모든 항목이 표시됩니다. 여기서 폴더를 일시 중지할 수 있습니다. 여기나 홈에서 휴지통 아이콘을 누르고 확인하면 공유가 해제됩니다. 이때 컴퓨터 페어링도 함께 해제할 수 있습니다. 공유 항목의 '페어링'을 누르면 페어링된 컴퓨터가 표시되고, 휴지통 아이콘으로 한 대씩 해제할 수 있습니다. 다른 컴퓨터에서 가져와 쓰는 항목 옆의 휴지통 아이콘은 이 컴퓨터에서 연결을 제거합니다.

![공유 중 화면에 폴더 두 개와 프린터 한 대 표시](docs/guide/ko/shared.webp)

### 연결이 끊겼을 때

PortRipple은 자동으로 다시 연결하며 시도 간격은 최대 10초입니다. '홈'과 '다른 컴퓨터'에 연결이 끊긴 시간과 이유가 표시됩니다. '연결'을 누르면 바로 다시 시도하고 '중지'를 누르면 끝냅니다.

- 마운트한 폴더에서 진행 중인 복사는 연결을 기다렸다가 계속됩니다.
- 앱의 다운로드는 마지막으로 완료된 부분 다음부터 계속됩니다. 업로드는 처음부터 다시 시작합니다.
- 키보드와 마우스는 2초 동안 사용하지 않으면 자동으로 돌아옵니다.
- 다른 컴퓨터가 사용 중인 USB 장치는 되가져오지 않습니다. 연결을 끝내므로 넘겨받을지 직접 결정하면 됩니다.
- 일시 중지되거나 해제된 공유는 약 1분마다 확인합니다. 페어링이 유효하지 않으면 연결이 끝나며 다시 페어링해야 합니다.

이 기능을 모두 쓰려면 두 컴퓨터에 0.5.0 이상이 필요합니다.

### AI 에이전트에게 설정 맡기기

Claude Code, Codex처럼 컴퓨터에서 명령을 실행할 수 있는 에이전트에 다음 내용을 붙여 넣으세요.

```text
이 컴퓨터에 PortRipple 최신 버전을 설치하고 설정해 주세요. 먼저 README를 읽어 주세요.
https://github.com/medking82/PortRipple/blob/main/README.ko.md

1. 이 컴퓨터가 장치를 공유하는 쪽인지 사용하는 쪽인지, 어떤 장치인지 먼저 물어보세요.
2. GitHub Releases에서 이 운영 체제용 패키지를 내려받고 SHA256SUMS로 확인한 뒤 설치하세요.
3. 공유하는 쪽이면 SSH 서버를 켜고 로컬 네트워크에서만 접속할 수 있게 하세요.
4. sudo나 관리자 권한을 쓰거나 드라이버를 설치하거나 시스템 설정을 바꾸기 전에 내용을 설명하고 답을 기다리세요.
5. PortRipple을 MCP 서버에 추가하세요(portripple mcp). --allow-write 없이 읽기 전용으로 두세요.
6. 페어링 코드를 만드는 방법과 입력할 곳을 알려 주세요. 코드는 공개하지 마세요.
7. 공유가 되는지 확인한 뒤 바꾼 내용과 되돌리는 방법을 정리해 주세요.
```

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

## 데스크톱 앱

PortRipple을 열거나 `portripple gui [DIR]`을 실행합니다. 새로 설치하면 설정은 `~/.portripple`에 저장되고 기존 설정은 자동으로 찾습니다. SSH 강제 명령에는 기존 설정 경로를 그대로 사용하세요. macOS에서는 `portripple native DIR`로 이전 중국어 AppKit 콘솔을 열 수 있습니다. CLI만 필요하면 `--no-default-features`로 빌드하세요.

화면은 16개 언어를 지원합니다. 중국어 간체와 번체, 영어, 일본어, 한국어, 스페인어, 프랑스어, 독일어, 포르투갈어, 러시아어, 이탈리아어, 인도네시아어, 베트남어, 태국어, 튀르키예어, 힌디어입니다. 중국어와 일본어는 선택한 언어의 글자 모양으로 표시합니다. 아랍어처럼 오른쪽에서 왼쪽으로 쓰는 문자는 아직 지원하지 않습니다.

'모양'에서 '내장'과 '바탕 화면' 배경을 전환하고 '불투명 유리'나 '리퀴드 글라스'를 고른 뒤 불투명도를 조절할 수 있습니다. macOS의 기본값은 '바탕 화면'입니다. macOS 26 이상에서는 Liquid Glass를, 이전 버전이나 불투명 유리에서는 시스템 창 흐림을 사용합니다. Windows는 Acrylic을 사용합니다. Ubuntu의 '바탕 화면'은 배경 화면 그림만 보여 줍니다.

Ubuntu에서 '실시간'을 선택하면 뒤쪽 창이 비칩니다. 실시간 유리 효과에는 Blur my Shell이 필요합니다(버전 78에서 테스트). 앱 규칙이 사용되지 않은 기본 상태일 때만 PortRipple 전용 규칙을 적용하고 다른 배경으로 바꾸면 되돌립니다. 확장이 없거나 기존 규칙이 있으면 투명 효과만 적용됩니다. 화면 녹화 권한은 필요하지 않습니다. 포함된 한중일 글꼴 일부는 [SIL Open Font License](src/desktop/fonts/OFL.txt)로 배포합니다.

## 설치와 업데이트

[다운로드 페이지](https://github.com/medking82/PortRipple/releases/latest)에서 Apple 실리콘 Mac, Ubuntu 26.04 x64, Windows x64용을 제공합니다. Ubuntu에서는 AppImage를 내려받아 실행 권한을 주고 시작합니다. AppImage에는 FUSE가 필요하며 드라이버는 설치하지 않습니다.

```sh
chmod +x PortRipple-x86_64.AppImage
./PortRipple-x86_64.AppImage
```

창을 닫으면 앱이 종료됩니다. 다른 컴퓨터의 장치를 쓰고 있거나 전송 중이면 먼저 물어봅니다. 이 컴퓨터가 공유하는 장치는 그대로 쓸 수 있습니다. Linux에서는 '모양'에서 '닫으면 최소화'를 켤 수 있습니다.

Windows에서는 창을 닫아도 PortRipple이 알림 영역에 남습니다. 그곳의 메뉴에서 열거나 끝낼 수 있습니다. 닫을 때 끝내려면 '모양'에서 '닫으면 트레이에 유지'를 끄세요. 설치판은 로그인할 때 창 없이 시작하며, 이것도 '모양'에서 끌 수 있습니다.

시작할 때와 하루에 한 번 GitHub에서 새 버전을 확인합니다. 사이드바에 파란색 버전 번호가 나타나면 업데이트할 수 있습니다. 선택하기 전에는 다운로드하지 않으며 '모양'에서 확인을 끌 수 있습니다. Windows 설치본과 AppImage는 바로 교체되고 macOS와 `.deb`는 시스템 설치 프로그램을 엽니다. 업데이트 목록의 Ed25519 서명을 검증한 다음 내려받은 파일의 SHA-256 해시를 확인합니다.

업데이트가 끝나면 창이 자동으로 다시 시작됩니다. 사용 중인 연결이 있으면 다시 시작 버튼을 누를 때까지 기다리며, 새 창이 그 연결을 다시 엽니다. 0.4.7에서 업데이트할 때는 아직 다시 열지 않습니다. 직접 입력한 연결도 돌아오지 않습니다. 다시 시작하는 동안 다른 컴퓨터가 가져간 장치는 그대로 둡니다. 마운트한 폴더는 자동으로 새 버전으로 바뀝니다. 프로그램이 사용 중이면 해제한 뒤 다시 마운트하라고 안내합니다. 0.4.7에서 업데이트한 뒤, 폴더를 공유하는 컴퓨터에서는 컴퓨터를 다시 시작하기 전에 PortRipple을 한 번 여세요. 그러지 않으면 폴더를 다시 공유해야 합니다. 0.4.6 이전 버전은 직접 다시 시작해야 합니다. 그 밖의 백그라운드 클라이언트는 사용하지 않을 때 다시 시작합니다. 0.1.0은 한 번 직접 업그레이드해야 합니다. 패키지에는 게시자 서명이 없습니다.

## 빌드

Rust 안정 버전 1.95 이상이 필요합니다. 프로그램을 실행할 운영 체제에서 빌드하세요.

```sh
cargo test --locked
cargo build --release --locked
```

`target/release/portripple`(Windows는 `portripple.exe`)을 신뢰할 수 있는 실행 파일 폴더에 설치합니다. 인수 없이 실행하면 `~/.portripple`을 관리하고, `portripple gui /absolute/private/directory`로 폴더를 지정할 수도 있습니다. Mac에서 앱으로 묶으려면 다음을 실행합니다.

```sh
mkdir -p PortRipple.app/Contents/MacOS PortRipple.app/Contents/Resources
cp LICENSE src/desktop/fonts/OFL.txt PortRipple.app/Contents/Resources/
cp deploy/Info.plist PortRipple.app/Contents/
cp target/release/portripple PortRipple.app/Contents/MacOS/
codesign --force --sign - PortRipple.app
```

## 공유할 장치 선택

전용 서비스 계정만 접근할 수 있는 폴더를 하나 만듭니다. 같은 장치를 쓰는 모든 클라이언트가 이 폴더를 사용합니다. Windows에서는 절대 경로를 쓰고 소유자만 접근하도록 제한하세요. 예시의 ID와 포트는 내 컴퓨터의 값으로 바꾸고 필요한 줄만 실행합니다.

```sh
D="$HOME/.portripple"
mkdir -p -m 700 "$D"
portripple devices
portripple share "$D" key fido 1050 0406
portripple share "$D" printer ipp 8631
portripple exports 3240
portripple share "$D" scanner usbip 3240 1-2
portripple shares "$D"
```

공유 이름은 영문 소문자, 숫자, 하이픈으로 1~48자입니다. 이미 있는 이름은 덮어쓸 수 없습니다. 설정만으로는 네트워크 접근 권한이 생기지 않습니다.

## 페어링

두 컴퓨터가 모두 0.4.0 이상이면 앱과 CLI에서 짧은 코드로 페어링할 수 있습니다. Windows에서 공유할 때는 Windows 쪽에 0.4.3이 필요합니다. Windows 계정 이름에 공백이나 영문이 아닌 글자가 있으면 다른 컴퓨터에도 0.4.3이 필요합니다.

```sh
portripple pair invite printer                       # on the computer that shares
portripple pair join me@192.168.1.20/K7QF-29XM-4TRA  # on the computer that uses it
```

코드에는 주소와 60비트 난수가 들어 있습니다. 두 컴퓨터는 이 코드로 임시 SSH 키를 만듭니다. OpenSSH가 이 키에 허용하는 작업은 계속 사용할 공개 키와 공유 이름을 교환하는 것뿐입니다. 응답에는 SSH 호스트 키로 만든 증명이 있어 네트워크의 다른 컴퓨터가 공유하는 컴퓨터를 사칭할 수 없습니다. 코드는 한 번만 쓸 수 있고 10분 후 만료됩니다. 그동안 코드를 아는 사람은 누구나 이 공유와 페어링할 수 있으므로 공개하지 마세요.

공유하는 컴퓨터의 `~/.ssh/authorized_keys`에는 제한된 줄이 하나 추가됩니다. 다른 컴퓨터의 `~/.ssh/portripple`에는 키, 고정된 호스트 키, `printer-studio` 같은 별칭이 저장되고 `~/.ssh/config`에는 `Include` 줄이 하나 추가됩니다.

페어링된 컴퓨터를 확인하거나 해제하려면 공유하는 컴퓨터에서 '공유 중'을 열거나 다음을 실행하세요.

```sh
portripple pair list
portripple pair remove printer studio  # 이름이 같으면 키의 끝부분을 추가
```

해제하면 해당 줄을 삭제하고 그 공유의 열린 세션을 끝냅니다. 페어링이 남아 있는 컴퓨터는 다시 연결합니다. 이름은 상대 컴퓨터가 정한 것이므로 키의 끝부분을 비교하세요. 상대 컴퓨터에서 `ssh-keygen -y -f ~/.ssh/portripple/별칭`으로 키를 볼 수 있습니다.

Windows 계정이 관리자이면 OpenSSH는 `C:\ProgramData\ssh\administrators_authorized_keys`를 읽습니다. 코드를 만들 때 Windows가 허용할지 묻고, 페어링한 컴퓨터의 명령은 관리자 권한으로 실행됩니다. 이때 페어링을 확인하거나 해제하려면 관리자 권한으로 연 터미널이 필요합니다. 실행할 명령은 창에 표시됩니다. 표준 계정으로 공유하면 이런 제한을 피할 수 있습니다. SSH 서버는 기본 셸인 `cmd.exe`를 사용해야 합니다.

### 직접 페어링하기

관리자 권한이 없는 전용 계정을 사용하고, 클라이언트와 공유마다 별도의 키를 만들고, 호스트 지문을 확인합니다. 서비스 계정의 `authorized_keys`에서 공개 키마다 실행할 명령을 하나로 고정합니다. 경로와 키는 내 값으로 바꾸세요. 셸, 포워딩, 설정 폴더 접근은 허용하지 마세요. 장치를 연결하기 전에 OpenSSH가 제한을 실제로 적용하는지 확인합니다.

```text
restrict,command="/usr/local/bin/portripple serve /home/share/.portripple printer" ssh-ed25519 REPLACE_WITH_CLIENT_PUBLIC_KEY
```

컴퓨터를 추가할 때는 그 컴퓨터의 키로 줄을 하나 더 만듭니다. 다른 장치를 공유할 때는 `printer`를 해당 공유 이름으로 바꿉니다. 클라이언트의 SSH 설정에 별칭을 만들고 `known_hosts`는 따로 준비하세요.

```text
Host lab-printer
    HostName printer-host.local
    User share
    IdentityFile ~/.ssh/lab-printer
    IdentitiesOnly yes
```

`RemoteCommand`를 설정하거나 표준 출력에 메시지를 내보내지 마세요. 클라이언트에는 비대화형 인증과 엄격한 호스트 키 확인이 필요합니다. Ctrl+C로 클라이언트를 멈춥니다. `portripple unshare "$D" printer`를 실행하면 공유와 열린 세션이 끝납니다. SSH 키는 남으며 같은 공유 이름을 다시 쓰면 접근할 수 있습니다. 키는 `portripple pair remove`로 삭제합니다.

### 프린터

로컬 인쇄 대기열로 이미 공유 중인 USB 프린터처럼 프린터 한 대만 제공하는 로컬 IPP 서비스를 사용하세요. 허용 범위는 다른 대기열과 관리 화면을 포함한 **포트 전체**입니다. 제한 없는 인쇄 서버는 공유하지 마세요.

`portripple client lab-printer 18631`을 실행하고 `ipp://127.0.0.1:18631/ipp/print`처럼 실제 대기열 경로로 프린터를 추가합니다. 여러 클라이언트가 같은 대기열을 쓸 수 있습니다. 로컬 포트마다 최대 16개 연결을 허용합니다.

### 보안 키

공유 키를 사용하는 컴퓨터에는 리틀 엔디언 Linux, OpenFile을 지원하는 systemd, UHID(장치 번호 10:239)가 필요합니다.

1. 실행 파일을 `/usr/local/bin/portripple`에 설치하고 `uhid`를 불러옵니다.
2. `deploy`의 systemd 유닛 두 개를 `/etc/systemd/system`에 복사하고 소켓 유닛의 `SocketUser`를 신뢰하는 데스크톱 사용자로 설정합니다. 기본값은 root만 허용합니다.
3. 관리자로 `systemctl daemon-reload`와 `systemctl enable --now portripple-fido.socket`을 실행합니다. `/dev/uhid`는 제한된 상태로 둡니다.
4. 데스크톱 사용자로 `portripple key lab-key`를 실행합니다. `lab-key`는 보안 키 공유와 페어링한 별칭입니다.

제거하기 전에 이 소켓을 중지하고 비활성화하세요.

여러 클라이언트가 연결된 상태로 대기할 수 있습니다. 키를 뽑으면 약 1초 뒤 세션이 끝나고 클라이언트가 자동으로 다시 연결합니다. 공유하는 쪽은 잠금을 사용해 요청을 하나씩 처리하고 사용 중이면 `CHANNEL_BUSY`를 반환합니다. 로그인 과정은 응답 사이에 최대 30초 동안 잠금을 유지합니다. PIN 확인은 여러 작업으로 나뉩니다. 동시에 로그인하면 키가 다른 클라이언트의 작업을 무효로 만들 수 있으니 피하세요. PIN 확인은 자동으로 다시 시도하지 않습니다. PIN을 한 번 틀리면 그 컴퓨터가 공유하는 모든 키가 모든 클라이언트에서 일시 중지됩니다. 공유하는 컴퓨터에서 PIN을 확인한 뒤 '내 장치', '공유 중' 또는 터미널 메뉴에서 '재개'를 선택하세요. 컴퓨터를 다시 시작해도 일시 중지는 풀리지 않습니다. 키를 터치하면 대기 중인 요청이 승인되므로 내가 아는 요청일 때만 터치하세요.

다른 프로그램과 연동할 때 `portripple key-stdio lab-key`는 표준 입출력으로 64바이트 CTAPHID 보고서를 주고받습니다. 브라우저에서 보이는 장치는 만들지 않습니다. 키를 뽑거나 키가 일시 중지되면 오류와 함께 끝납니다.

### 다른 USB 장치

먼저 격리된 호환 [USB/IP 1.1.1 백엔드](https://docs.kernel.org/usb/usbip_protocol.html)로 장치를 내보냅니다. 루프백에서만 수신하게 하거나 네트워크에서 직접 접근하지 못하게 막으세요. 클라이언트에서 `portripple client lab-scanner 13240`을 실행하고 이 포트를 지원하는 가져오기 도구를 사용합니다. Linux에서 `vhci_hcd`를 불러온 경우의 예입니다.

```sh
usbip --tcp-port 13240 list -r 127.0.0.1
sudo usbip --tcp-port 13240 attach -r 127.0.0.1 -b 1-2
usbip port
```

터널을 멈추기 전에 가져오기 도구로 할당된 가상 포트를 분리하세요. 장치 하나는 한 번에 한 클라이언트만 사용할 수 있습니다. 공유하는 쪽은 허용한 버스 ID만 조회하고 가져오게 하며 장치 번호를 포함한 USB/IP 설명자를 확인합니다. 바뀌면 다시 허용해야 합니다. 똑같은 장치로 교체한 경우에는 구분하지 못할 수 있습니다. 드라이버와 커널 모듈은 포함되지 않으며 호스트에서 자동으로 분리하지도 않습니다.

## 검증

`cargo clippy --locked --all-targets -- -D warnings`와 `cargo test --locked`를 실행합니다. 아래 테스트는 선택 사항입니다. 사용하지 않는 실제 키에 INIT와 GetInfo만 보내고, 첫 세션을 연결한 채 두 번째 세션을 엽니다.

```sh
PORTRIPPLE_TEST_VID=1050 PORTRIPPLE_TEST_PID=0406 cargo test --locked --test integration discovery -- --ignored
```

지금까지 macOS와 Ubuntu 빌드, Mac에 꽂은 실제 키, SSH를 통한 동시 IPP 속성 조회 두 건, USB/IP 프로토콜 테스트 데이터를 확인했습니다. 실제 용지 인쇄, 실제 장치의 USB/IP 가져오기, 이 독립 버전을 통한 브라우저 로그인은 실제 하드웨어에서 검증해야 합니다. 이 독립 프로젝트에는 개인 배포 스크립트, 계정 설정, 타사 USB 서버 프로그램이 들어 있지 않습니다.

## 여러 서버

Mac과 Ubuntu는 자기 장치를 공유하면서 다른 서버에도 연결할 수 있습니다. 풀을 쓰려면 모든 컴퓨터를 0.1.5 이상으로 업데이트하세요. '다른 컴퓨터 → 새 연결'에서 따로 페어링한 SSH 별칭을 우선순위대로 쉼표로 구분해 최대 8개까지 입력합니다. 같은 데이터를 보내도 되는, 서로 대체할 수 있는 장치만 지정하세요. LAN 검색은 하지 않습니다.

- 인쇄 대기열은 `portripple client printer-a,printer-b 18631`을 사용합니다. 두 서버의 대기열 경로가 같아야 합니다. USB/IP는 버스 ID가 같은 동등한 장치와 맞는 드라이버를 사용하고, 연결이 끊기면 다시 연결합니다.
- Linux UHID에서는 위의 표준 소켓으로 `portripple key key-a,key-b`를 실행합니다. `key-auto`는 기존 /run/portripple-hid.sock 구성을 위한 명령입니다. 가상 장치마다 중계는 하나만 실행하세요. 각 키는 사용할 계정에 따로 등록해 두어야 합니다. macOS는 실제 키를 공유할 수 있지만 이 빌드에는 브라우저용 가상 HID 클라이언트가 없습니다.
- 데이터를 보내기 전에 준비 완료 응답을 기다립니다. 작동 중인 서버를 우선 사용하고 실패한 서버는 10초 동안 우선순위를 낮춥니다. 진행 중인 연결은 같은 서버에 머물며, 끊겨도 마지막 요청을 다시 보내지 않습니다. 다시 인쇄하기 전에 대기열을 확인하세요. 키가 바뀌면 어떤 키가 활성 상태인지 확인하고 인증을 다시 시작하세요. 인증 정보는 키 사이에 복사되지 않습니다.

## UPS 한 대로 Mac과 PC에 전원 공급

UPS 데이터 케이블은 Mac에 연결합니다. 두 컴퓨터와 통신에 필요한 네트워크 장비에도 예비 전원을 공급하세요. 지원되는 UPS는 [macosx-ups](https://networkupstools.org/docs/man/macosx-ups.html)와 [upsd](https://networkupstools.org/docs/man/upsd.conf.html)를 사용합니다. TCP 3493은 신뢰하는 모니터링 클라이언트에만 열고, 클라이언트가 종료될 때까지 Mac을 켜 두세요.

Windows에서 상태만 보려면 [WinNUT](https://github.com/nutdotnet/WinNUT-Client)을 사용할 수 있습니다. 자동으로 종료하려면 호환되는 [Windows용 NUT 서비스](https://networkupstools.org/docs/man/nut.exe.html)나 Ubuntu의 nut-monitor를 netclient 모드로 쓰고 전용 secondary 계정을 설정하세요. 사용하기 전에 UPS 이름, 상태, 통신이 끊겼을 때의 동작, 종료 설정을 확인합니다. 각 컴퓨터는 실제로 전원을 공급하는 UPS를 모니터링해야 합니다. UPS를 PortRipple 자동 전환에 넣거나 USB/IP로 내보내지 마세요.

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

Windows에서 JSON 출력은 ASCII만 포함하고 다른 출력은 콘솔 코드 페이지를 따릅니다.

`mcp`는 표준 입출력을 사용합니다. `portripple_` 도구 10개는 기본적으로 조회와 미리보기만 지원합니다. 신뢰하는 로컬 에이전트에서만 `mcp --allow-write`를 활성화하고 사용자 승인 후 `confirm: true`를 전달합니다. SSH 페어링, 드라이버 설치, PIN 입력과 터치는 로컬에서 처리합니다.

## 저장소 공유

서버에 디스크를 마운트한 상태에서 공유 추가 메뉴로 폴더와 권한을 선택합니다. '공유 중'의 '읽기 전용' 또는 '읽기 및 쓰기' 버튼으로 변경할 수 있습니다. 각 공유마다 강제 명령이 설정된 SSH 키와 별칭을 따로 연결합니다. 클라이언트의 '다른 컴퓨터 → 새 연결'에서 폴더를 선택합니다. `~/.portripple/storage-hosts`에 별칭을 한 줄에 하나씩 등록할 수 있습니다.

```sh
portripple storage share archive ro "/media/usb"
portripple storage share drop rw "/media/usb/PortRipple"
portripple storage access drop ro
portripple storage access drop rw
portripple storage list archive
portripple storage mount archive
portripple storage mount drop
portripple storage unmount drop
portripple storage put drop report.pdf ./report.pdf
portripple storage get drop report.pdf ./copy.pdf
```

읽기 전용 디스크와 쓰기 가능한 폴더에는 서로 다른 별칭을 사용합니다. 쓰기 가능한 폴더에서는 파일과 폴더를 새로 만들 수 있습니다. 저장할 때 파일 이름을 바꾸거나 기존 파일을 교체하는 앱은 저장에 실패할 수 있습니다. Windows 서버에서 업로드를 받으려면 하드 링크 지원이 필요합니다.

공유하는 컴퓨터를 다시 시작하거나 드라이브를 다시 꽂아도 폴더를 계속 사용할 수 있습니다. 삭제하고 다시 만든 폴더나 같은 경로의 다른 드라이브는 다시 공유해야 합니다. 만든 시간을 기록하지 않는 파일 시스템에서는 컴퓨터를 다시 시작할 때마다 다시 공유해야 합니다. 폴더를 일시 중지하거나 공유를 해제하면 진행 중인 업로드가 끝납니다.

앱에서 파일을 전송하는 동안 진행률과 '중지' 버튼이 표시됩니다. 중지해도 미완성 파일은 남지 않습니다. `storage get`과 `storage put`은 5분 동안 데이터가 오지 않으면 끝납니다.

### 파일 관리자에서 네트워크 드라이브 열기

macOS Finder는 `mount_webdav`를 사용합니다. Ubuntu GNOME 파일에는 `gio`와 GVfs DAV 백엔드가 필요합니다. Windows 파일 탐색기에서는 WebClient 서비스를 활성화하고 사용 가능한 드라이브 문자를 확보하세요. Windows 지원은 실험 단계입니다.

폴더 목록은 2초 동안 보관하고 큰 파일은 최대 8MB씩 나누어 읽습니다. 나누어 읽으려면 두 컴퓨터 모두 0.3.6 이상이어야 합니다. 파일 이름은 Unicode로 전송되어 Windows 코드 페이지의 영향을 받지 않습니다. 오래된 GBK나 Shift-JIS처럼 Unicode가 아닌 Linux 파일 이름은 PortRipple의 개수에는 포함되지만 열 수 없습니다.

쓰기 가능한 볼륨에는 새 파일만 복사할 수 있습니다. 기존 파일은 편집하거나 덮어쓰거나 삭제할 수 없으며, 임시 파일을 거쳐 저장하는 프로그램은 저장할 수 없습니다. 전송을 확인할 때까지 원본을 보관하세요.

- **macOS:** 상대 컴퓨터가 응답하지 않을 때 복사한 파일은 나중에 보냅니다. 남은 파일 수는 '다른 컴퓨터'에 표시되며, 모두 보낼 때까지 컴퓨터를 끄지 마세요. 상대가 거부한 파일은 `~/PortRipple/전송되지 않음`에 들어갑니다(이름은 앱 언어에 따라 다름). 읽기 대기가 약 75초를 넘으면 오류가 납니다.
- **Linux:** 폴더 경로를 직접 사용하는 프로그램은 업로드 실패를 알 수 없습니다. GNOME 파일과 `gio copy`는 완료를 기다리고 오류를 표시합니다.
- **Windows:** 파일 하나의 최대 크기는 50MB입니다. 더 큰 파일은 PortRipple의 파일 창에서 전송하거나 WebClient 서비스의 `FileSizeLimitInBytes`를 늘리세요. 약 1분 동안 끊기면 복사 오류가 나며 다시 복사할 수 있습니다. 파일 시간은 유지되지 않습니다. 0.5.0 이전에는 새 파일이 빈 파일로 저장되었습니다.

WebDAV는 클라이언트의 루프백에서만 작동하며 LAN에서는 SSH를 통해 파일을 전송합니다. 작업을 마치면 파일 관리자에서 네트워크 드라이브를 꺼내거나 연결을 끊으세요. macOS에서는 마운트한 공유가 다음 로그인과 프로세스 충돌 후에 자동으로 복구되며, 서버가 오프라인이면 다시 연결될 때까지 기다립니다. Finder에서 꺼내면 다음 로그인까지 멈추고, `portripple storage unmount 별칭`으로 완전히 중지합니다.

### Linux 서버에 USB 드라이브 다시 연결하기

새 공유를 만들 때 PortRipple은 식별 가능한 USB 드라이브의 지문을 기록합니다. 이전 공유에 이 엄격한 확인을 추가하려면 실제 장치를 확인한 다음 두 공유 모두 접근할 수 있는 상태에서 Linux 서버에서 아래 명령을 실행하세요.

```sh
portripple storage remember archive
portripple storage remember drop
```

같은 드라이브를 원래 경로에 다시 마운트하면 USB 일련번호, 파일 시스템 UUID, 폴더 식별 정보를 확인하고 일치할 때 기존 권한을 적용합니다. 식별 정보가 없거나 확인에 실패하면 장치를 확인한 후 해당 공유를 다시 만드세요. 일시 중지된 공유는 그대로 유지됩니다. 필요한 경우 클라이언트에서 네트워크 드라이브를 다시 마운트하세요.

## 라이선스

Copyright (C) 2026 PortRipple contributors. PortRipple은 [GNU General Public License](LICENSE) 버전 3 또는 그 이후 버전에 따라 배포하는 자유 소프트웨어이며, 어떠한 보증도 없습니다. 0.5.4 이하 버전은 MIT License로 공개되었고 계속 그 조건으로 사용할 수 있습니다. 포함된 글꼴과 라이브러리에는 각자의 라이선스가 적용됩니다.
