![PortRipple。不用再來回插拔 USB。macOS、Linux、Windows 互相共享裝置。](docs/guide/zh-TW/hero.webp)

# PortRipple

[English](README.md) · [简体中文](README.zh-CN.md) · [繁體中文](README.zh-TW.md) · [日本語](README.ja.md) · [한국어](README.ko.md) · [GPL-3.0](LICENSE)

同時使用 macOS、Linux 和 Windows 時，常要把同一支安全金鑰或隨身碟在幾台電腦之間換來換去。這樣很麻煩，反覆插拔也會磨損連接埠。有了 PortRipple，裝置插著不動，其他電腦經由區域網路就能使用。

**[下載 PortRipple](https://github.com/medking82/PortRipple/releases/latest)**

## 每台都能共享，也能使用

所有電腦都用同一個應用程式，不分固定的主機。一台電腦可以共享自己的裝置，同時使用其他電腦的裝置。下圖的 Mac 把安全金鑰共享給 Linux 電腦，也在使用那台電腦的磁碟。

![Mac 共享安全金鑰並使用磁碟，Linux 電腦共享磁碟並使用安全金鑰](docs/guide/zh-TW/both.svg)

「首頁」同時顯示兩邊：這台電腦共享了什麼，又在使用其他電腦的什麼。

![首頁左側是三個共享項目，右側是正在使用的安全金鑰和資料夾](docs/guide/zh-TW/home.webp)

## 用插在另一台電腦上的安全金鑰登入

YubiKey 一直插在 Mac 上，Linux 的瀏覽器會看到一支虛擬金鑰。網站要求驗證時，觸碰實體金鑰即可。多台電腦可以同時保持連線，金鑰一次處理一個要求。

![在 Linux 上登入，再觸碰 Mac 上的金鑰](docs/guide/zh-TW/key.svg)

## 共享磁碟，原有檔案不會被動到

整個磁碟只開放讀取，另外指定一個資料夾接收新檔案。任何共享都不能修改或刪除既有檔案。檔案可以在 PortRipple 裡開啟，也可以掛載到檔案管理員。

![archive 可讀取整個磁碟，drop 還能加入新檔案，兩者都不能修改或刪除](docs/guide/zh-TW/folder.svg)

## 列印，或使用其他 USB 裝置

多台電腦可以透過列印服務（IPP）共用一台印表機。掃描器等其他 USB 裝置使用 USB/IP，需要另外安裝驅動程式，同一時間只能由一台電腦使用。

## 每台電腦只能用你允許的項目

剛安裝時不共享任何裝置。要共享什麼由你逐項選擇，每台電腦的每個共享項目都要有自己的 SSH 金鑰。連線使用 OpenSSH，只走你的區域網路，不經雲端，也不用註冊帳號。

![一把 SSH 金鑰只能開啟一個共享項目，沒有金鑰就無法存取](docs/guide/zh-TW/pair.svg)

## 開始使用

**1. 選擇要共享的項目。** 在接著裝置的電腦上打開「新增共享」，選擇列印服務、USB 裝置或資料夾。安全金鑰的開關在「本機裝置」。

![在新增共享中選擇資料夾與讀寫權限](docs/guide/zh-TW/add.webp)

**2. 配對另一台電腦。** 在「配對電腦」選擇共享項目，按「產生配對碼」。在另一台電腦按「連接其他電腦」，輸入這個短碼。配對碼只能使用一次，10 分鐘後失效。共享的電腦需要開啟 SSH 服務：macOS 開啟「遠端登入」，Linux 安裝 openssh-server，Windows 在「設定 → 系統 → 選用功能」新增「OpenSSH 伺服器」並啟動服務。由 Windows 共享並用短碼配對，需要 0.4.3。

![配對電腦頁面顯示的配對碼](docs/guide/zh-TW/pair.webp)

**3. 開始使用。** 配對成功後會直接開啟。之後可以在「其他電腦」找到它。資料夾可以選擇「瀏覽」或「掛載」。

![在其他電腦中查看共享資料夾的檔案](docs/guide/zh-TW/open.webp)

「已共享」會列出這台電腦提供的所有項目，也可以在這裡暫停資料夾。點這裡或首頁上的垃圾桶圖示，確認後即可移除共享，還可以同時取消電腦配對。每項共享旁的「已配對」會列出配對過的電腦，點其中的垃圾桶可以取消某一台的配對。「來自其他電腦」一欄的垃圾桶圖示，用來移除這台電腦上的連線。

![已共享頁面列出兩個資料夾和一台印表機](docs/guide/zh-TW/shared.webp)

### 連線中斷時

PortRipple 會自動重新連線，間隔最長 10 秒。「首頁」和「其他電腦」會顯示中斷了多久和原因。點「連線」立即重試，點「停止」結束。

- 正在讀寫掛載資料夾的複製會等連線恢復，然後繼續。
- 應用程式內下載從最後一段完整資料之後繼續，上傳會從頭重傳。
- 鍵盤和滑鼠閒置兩秒後會自動回來。
- 另一台電腦正在使用 USB 裝置時，PortRipple 不會搶回來，而是結束連線，由你決定。
- 共享暫停或移除後，大約每分鐘詢問一次。配對失效時連線會結束，需要重新配對。

以上功能需要兩台電腦都是 0.5.0 或更新版本。

### 讓 AI agent 幫你安裝

把這段話傳給 Claude Code、Codex 或其他能在電腦上執行指令的 agent：

```text
幫我在這台電腦上安裝最新版 PortRipple 並設定好。先讀 README：
https://github.com/medking82/PortRipple/blob/main/README.zh-TW.md

1. 先問我：這台電腦是共享裝置，還是使用別台共享的裝置？是什麼裝置？
2. 從 GitHub Releases 下載對應系統的安裝檔，用 SHA256SUMS 核對後再安裝。
3. 如果由這台電腦共享，開啟 SSH 服務，只允許區域網路存取。
4. 需要 sudo 或系統管理員權限、安裝驅動程式、修改系統設定時，先說明要做什麼，等我同意。
5. 把 PortRipple 加進你的 MCP 設定（portripple mcp），保持唯讀，不加 --allow-write。
6. 告訴我怎麼產生配對碼、在哪裡輸入。不要公開配對碼。
7. 確認共享能用，再列出改了什麼、怎麼復原。
```

## 各系統支援的功能

|  | macOS | Linux | Windows |
| --- | --- | --- | --- |
| 共享和使用印表機 | 支援 | 支援 | 支援 |
| 共享和瀏覽資料夾 | 支援 | 支援 | 支援 |
| 掛載到檔案管理員 | Finder | GNOME 檔案 | 檔案總管，實驗功能 |
| 共享安全金鑰 | 支援，已用 YubiKey 測試 | 需要 HID 裝置權限 | 尚未測試 |
| 在瀏覽器使用共享的金鑰 | 不支援 | 支援 | 不支援 |
| 其他 USB 裝置 | 需另裝驅動程式 | 需另裝驅動程式 | 需另裝驅動程式 |

提供 Apple 晶片 Mac、Ubuntu 26.04 x64 和 Windows x64 版本。目前仍是早期版本，Windows 支援屬於實驗性質，已在實體 Windows 11 電腦上測試。

## 桌面應用程式

打開 PortRipple，或執行 `portripple gui [DIR]`。新安裝的設定放在 `~/.portripple`，既有的設定會自動辨識。SSH 強制命令裡請繼續使用原來的設定路徑。macOS 上可用 `portripple native DIR` 開啟舊版中文 AppKit 主控台。只需要命令列時，用 `--no-default-features` 編譯。

介面支援 16 種語言：簡體中文、繁體中文、英文、日文、韓文、西班牙文、法文、德文、葡萄牙文、俄文、義大利文、印尼文、越南文、泰文、土耳其文和印地文。中文和日文依所選語言使用各自的字形。暫不支援阿拉伯文等由右至左的文字。

在「外觀」中可以切換「內建光影」和「桌面背景」，選擇「磨砂玻璃」或「液態玻璃」，並調整不透明度。macOS 預設使用「桌面背景」，在 macOS 26 及以上顯示原生液態玻璃，舊系統或選擇磨砂玻璃時使用系統視窗模糊；Windows 使用 Acrylic，Ubuntu 的「桌面背景」只顯示桌布。

Ubuntu 上選擇「即時背景」可以透出後面的視窗。即時磨砂和液態效果需要啟用 Blur my Shell（已測試第 78 版）。只有在它的應用程式規則未使用且為預設值時，PortRipple 才會寫入只針對自己的規則，切回其他背景後會還原。沒有該擴充功能或已有其他規則時，只啟用透明效果。應用程式不需要螢幕錄製權限。內嵌的中日韓字型子集使用 [SIL OFL](src/desktop/fonts/OFL.txt) 授權。

## 安裝與更新

[下載頁](https://github.com/medking82/PortRipple/releases/latest)提供 Apple 晶片 Mac、Ubuntu 26.04 x64 和 Windows x64 版本。Ubuntu 可以下載 AppImage，加上執行權限後啟動。AppImage 需要 FUSE，不會安裝驅動程式。

```sh
chmod +x PortRipple-x86_64.AppImage
./PortRipple-x86_64.AppImage
```

關閉視窗就會結束應用程式。正在使用其他電腦的裝置或有傳輸在進行時，會先詢問你。你共享出去的裝置不受影響。在 Linux 上，可以在「外觀」開啟「關閉時縮小到工作列」。

在 Windows 上，關閉視窗後 PortRipple 會留在系統匣，可從系統匣選單開啟或結束；不想這樣，可在「外觀」關閉「關閉時收到系統匣」。安裝版預設開機自動啟動，只進系統匣、不顯示視窗，也可在「外觀」關閉。

PortRipple 啟動時和之後每天會向 GitHub 檢查新版本，側欄出現藍色版本號表示可以更新。點選之前不會下載，也可以在「外觀」關閉檢查。Windows 安裝版和 AppImage 會原地更新，macOS 和 `.deb` 會開啟系統安裝程式。更新前會先驗證更新清單的 Ed25519 簽章，再核對安裝檔的 SHA-256。

更新完成後，視窗會自動重新啟動。視窗裡有正在使用的連線時，會等你按下重新啟動按鈕，新視窗再接上這些連線。從 0.4.7 更新時還不會自動接上，手動填寫的連線也不會恢復。重新啟動期間被其他電腦接管的裝置留在那邊。掛載的資料夾會自動換成新版本；有程式正在使用時，PortRipple 會請你取消掛載後再掛載一次。從 0.4.7 更新後，共享資料夾的電腦請先打開一次 PortRipple 再重新啟動電腦，否則需要重新共享這些資料夾。0.4.6 之前的版本需要手動重新啟動。其他獨立執行的背景用戶端，等閒置時再重新啟動。0.1.0 需要手動升級一次。安裝檔沒有發行者簽章。

## 編譯

需要 Rust 穩定版 1.95 或以上。在要執行的系統上編譯。

```sh
cargo test --locked
cargo build --release --locked
```

把 `target/release/portripple`（Windows 為 `portripple.exe`）放到可信任的程式目錄。不帶參數執行會管理 `~/.portripple`，也可以用 `portripple gui /absolute/private/directory` 指定目錄。在 Mac 上打包應用程式：

```sh
mkdir -p PortRipple.app/Contents/MacOS PortRipple.app/Contents/Resources
cp LICENSE src/desktop/fonts/OFL.txt PortRipple.app/Contents/Resources/
cp deploy/Info.plist PortRipple.app/Contents/
cp target/release/portripple PortRipple.app/Contents/MacOS/
codesign --force --sign - PortRipple.app
```

## 在共享端選擇裝置

為專用服務帳號建立一個只有它能存取的目錄，同一台裝置的所有用戶端共用這個目錄。Windows 請使用絕對路徑，並把權限限制為擁有者。範例中的 ID 和連接埠請換成你電腦上的值，只執行需要的行。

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

共享名稱為 1 到 48 個小寫英文字母、數字或連字號。已有的名稱不會被覆寫。只有設定而沒有 SSH 配對時，其他電腦無法存取。

## 配對

兩台電腦都是 0.4.0 或以上時，應用程式和命令列都可以用短碼配對。由 Windows 共享時，Windows 需要 0.4.3；如果 Windows 帳號名稱含空格或非英文字母，另一台也需要 0.4.3：

```sh
portripple pair invite printer                       # on the computer that shares
portripple pair join me@192.168.1.20/K7QF-29XM-4TRA  # on the computer that uses it
```

短碼包含位址和 60 位元亂數。兩台電腦用它產生一把臨時 SSH 金鑰，OpenSSH 只允許這把金鑰做一件事：交換長期使用的公鑰和共享名稱。回覆中帶有 SSH 主機金鑰的證明，所以區域網路裡的其他機器無法冒充共享的電腦。短碼只能使用一次，10 分鐘後失效。在此期間拿到短碼的人都能配對這一項共享，請不要公開。

共享的電腦會在 `~/.ssh/authorized_keys` 增加一行受限的公鑰。另一台會在 `~/.ssh/portripple` 存放金鑰、固定的主機金鑰和 `printer-studio` 這樣的別名，並在 `~/.ssh/config` 增加一行 `Include`。

要查看配對的電腦或取消配對，在共享的電腦上打開「已共享」，或執行：

```sh
portripple pair list
portripple pair remove printer studio  # 有重名時，在後面加上金鑰末尾
```

取消配對會刪除對應的那一行，並結束這項共享的既有工作階段，仍在配對中的電腦會重新連線。電腦名稱由對方自己填寫，請核對金鑰末尾。在對方電腦上執行 `ssh-keygen -y -f ~/.ssh/portripple/別名` 可以查看金鑰。

如果 Windows 帳號是系統管理員，OpenSSH 讀取的是 `C:\ProgramData\ssh\administrators_authorized_keys`。產生配對碼時 Windows 會要求授權，配對電腦觸發的命令也會以系統管理員權限執行。這時只有以系統管理員身分開啟的終端機才能查看或取消配對，視窗會顯示要執行的命令。用標準帳號共享可以避免這些限制。SSH 服務須使用預設的 shell `cmd.exe`。

### 手動配對

使用一個沒有管理權限的專用帳號，每台用戶端的每項共享各用一把金鑰，並先核對主機指紋。在服務帳號的 `authorized_keys` 中，把每把公鑰限制為一條固定命令，路徑和公鑰換成你自己的。不要開放 shell、轉送或設定目錄。接上裝置前，先確認 OpenSSH 確實執行了限制。

```text
restrict,command="/usr/local/bin/portripple serve /home/share/.portripple printer" ssh-ed25519 REPLACE_WITH_CLIENT_PUBLIC_KEY
```

每多一台電腦，就用它自己的金鑰另加一行。共享其他裝置時，把 `printer` 換成對應的共享名稱。然後在用戶端的 SSH 設定中建立別名，並自行寫入 `known_hosts`。

```text
Host lab-printer
    HostName printer-host.local
    User share
    IdentityFile ~/.ssh/lab-printer
    IdentitiesOnly yes
```

不要設定 `RemoteCommand`，也不要讓登入指令碼向標準輸出列印內容。用戶端要求免互動驗證和嚴格的主機金鑰檢查。按 Ctrl+C 停止用戶端。`portripple unshare "$D" printer` 會結束共享和既有工作階段。SSH 公鑰會保留，重新使用同一個共享名稱時會恢復存取；用 `portripple pair remove` 可以刪除公鑰。

### 印表機

請為單台印表機準備專用的本機 IPP 服務，例如已經透過本機列印佇列共享的 USB 印表機。授權範圍是**整個連接埠**，包括其他佇列和管理頁面，不要開放不受限的列印伺服器。

執行 `portripple client lab-printer 18631`，再用實際的佇列路徑新增印表機，例如 `ipp://127.0.0.1:18631/ipp/print`。多台用戶端可以使用同一個佇列，每個本機連接埠最多 16 個連線。

### 安全金鑰

使用共享的金鑰需要小端序 Linux，systemd 支援 OpenFile，並且有 UHID（裝置號 10:239）。

1. 把程式安裝到 `/usr/local/bin/portripple`，並載入 `uhid` 模組。
2. 把 `deploy` 中的兩個 systemd 單元複製到 `/etc/systemd/system`，在 socket 單元中把 `SocketUser` 設為可信任的桌面使用者。預設只允許 root。
3. 以管理員身分執行 `systemctl daemon-reload` 和 `systemctl enable --now portripple-fido.socket`。`/dev/uhid` 保持受限。
4. 以桌面使用者執行 `portripple key lab-key`，其中 `lab-key` 是配對到金鑰共享的別名。

解除安裝前先停止並停用這個 socket。

多台用戶端可以同時待機。拔出金鑰後，工作階段約一秒內結束，用戶端會自動重新連線。共享端用鎖逐個處理請求，忙碌時回傳 `CHANNEL_BUSY`。一次登入驗證在兩次回應之間最多占用 30 秒，輸入 PIN 會分成多次操作，請不要同時登入，否則金鑰可能讓另一台的操作失效。PIN 檢查不會自動重試。輸錯一次 PIN，這台電腦共享的所有金鑰都會對所有用戶端暫停。請先在這台電腦上確認 PIN，再到「本機裝置」、「已共享」或終端機選單選擇「恢復」。重新啟動電腦不會解除暫停。觸碰會核准目前正在等待的請求，只在你認得這個請求時才觸碰。

整合其他程式時，`portripple key-stdio lab-key` 透過標準輸入輸出交換 64 位元組的 CTAPHID 資料，不會建立瀏覽器可見的裝置。金鑰被拔出或暫停時，它會報錯結束。

### 其他 USB 裝置

先用隔離且相容的 [USB/IP 1.1.1 後端](https://docs.kernel.org/usb/usbip_protocol.html)匯出裝置，只監聽本機回送位址，或阻止網路直接存取。在用戶端執行 `portripple client lab-scanner 13240`，再用支援該連接埠的匯入工具。Linux 載入 `vhci_hcd` 後的範例：

```sh
usbip --tcp-port 13240 list -r 127.0.0.1
sudo usbip --tcp-port 13240 attach -r 127.0.0.1 -b 1-2
usbip port
```

停止通道前，先用匯入工具中斷對應的虛擬連接埠。一台裝置同時只能由一台用戶端使用。共享端只允許列出和匯入已授權的匯流排 ID，並核對包括裝置號在內的 USB/IP 描述資訊，資訊變化後需要重新授權。換成完全相同的裝置時，不一定能分辨出來。PortRipple 不附帶驅動程式或核心模組，也不會自動從主機上分離裝置。

## 驗證

執行 `cargo clippy --locked --all-targets -- -D warnings` 和 `cargo test --locked`。下面的選用測試需要一把閒置的實體金鑰，只傳送 INIT 和 GetInfo，並在第一個工作階段保持連線時開啟第二個。

```sh
PORTRIPPLE_TEST_VID=1050 PORTRIPPLE_TEST_PID=0406 cargo test --locked --test integration discovery -- --ignored
```

本機檢查包括 macOS 和 Ubuntu 編譯、一把接在 Mac 上的實體金鑰、兩個經 SSH 並行的 IPP 屬性查詢，以及 USB/IP 協定測試資料。實際列印、實體裝置的 USB/IP 匯入，以及用這個獨立版本完成的瀏覽器登入，仍需在真實硬體上驗證。這個獨立專案不包含私人部署指令碼、帳號設定或第三方 USB 伺服器程式。

## 多台伺服器

Mac 和 Ubuntu 可以同時共享本機裝置並連接其他伺服器。各端升級到 0.1.5 或以上後，在「其他電腦 → 新增連線」中依優先順序填寫最多八個已配對的 SSH 別名，用半形逗號分隔。只填寫允許接收同一份資料、可以互換的裝置。程式不會掃描區域網路。

- 列印佇列使用 `portripple client printer-a,printer-b 18631`，兩端佇列路徑須一致。USB/IP 需使用匯流排 ID 相同的同等裝置和相容的驅動程式，斷線後要重新掛接。
- Linux UHID 使用上述標準 socket，執行 `portripple key key-a,key-b`。`key-auto` 用於已有 /run/portripple-hid.sock 的部署。每個虛擬裝置只執行一個轉送服務。每把金鑰都要先分別註冊到要使用的帳號。macOS 可以共享實體金鑰，但此版本沒有供瀏覽器使用的虛擬 HID 用戶端。
- 傳送資料前會先等待服務就緒的回應，優先沿用可用的伺服器，失敗的伺服器降低優先順序 10 秒。進行中的連線留在同一台，中斷後不會重送最後的請求。重新列印前請先檢查佇列。金鑰切換後，請確認目前是哪一把並重新驗證。憑證不會在金鑰之間複製。

## 一台 UPS 為 Mac 和 PC 供電

UPS 資料線接到 Mac。兩台電腦和通訊所需的網路設備都要有備援電力。受支援的 UPS 可用 [macosx-ups](https://networkupstools.org/docs/man/macosx-ups.html) 和 [upsd](https://networkupstools.org/docs/man/upsd.conf.html)。TCP 3493 只開放給可信任的監控端，並讓 Mac 保持運作到用戶端都關機為止。

Windows 只查看狀態可用 [WinNUT](https://github.com/nutdotnet/WinNUT-Client)。需要無人值守關機時，使用相容的 [Windows NUT 服務](https://networkupstools.org/docs/man/nut.exe.html)，或 Ubuntu 的 nut-monitor，選擇 netclient 模式並設定專用的 secondary 帳號。正式使用前，先核對 UPS 名稱、狀態、失去通訊時的處理和關機設定。每台電腦都要監控實際為它供電的 UPS。不要把 UPS 放進 PortRipple 的自動切換，也不要用 USB/IP 匯出。

## Rust CLI 與 MCP

使用套件中的 `portripple`，也可直接執行 AppImage。macOS 程式位於 `PortRipple.app/Contents/MacOS`，Windows 使用 `portripple.exe`。

```sh
portripple doctor --json
portripple status --json
portripple devices --json
portripple install --apply --json
portripple mcp
```

`install --apply` 為目前使用者安裝 CLI 與 MCP 副本。將回傳的 `command` 和 `args` 填入代理程式設定。`rollback --apply` 還原前一份副本。Windows 請從另一份發行套件執行。`update` 驗證桌面版更新清單簽章，`update --apply` 開啟安裝程式或替換執行中的 AppImage。

```sh
portripple plan configure printer ipp 631
portripple pool lab primary,backup --apply
portripple pools --json
portripple client @lab 18631
```

新增設定指令預設只預覽，核對後加上 `--apply`。舊指令 `share` 與 `unshare` 仍立即生效。排程集區只填已配對且可互換的裝置別名，下次啟動生效。`key-auto` 需要 Linux HID 通訊端。請勿匯出已掛載的磁碟。

在 Windows 上，JSON 輸出只含 ASCII，其他輸出依主控台字碼頁編碼。

`mcp` 使用標準輸入輸出，十個 `portripple_` 工具預設唯讀或僅預覽。僅在可信任的本機代理程式啟用 `mcp --allow-write`，取得使用者同意後才傳入 `confirm: true`。SSH 配對、驅動程式安裝、PIN 輸入與觸碰由本機使用者完成。

## 儲存共享

磁碟保持掛載於伺服器。在「新增共享 → 資料夾」選擇目錄和權限，按「已共享」中的「唯讀」或「讀寫」按鈕調整權限。每個共享分別配對受限的 SSH 金鑰與別名，沿用強制命令。用戶端在「其他電腦」新增連線並選擇資料夾。常用別名可寫入 `~/.portripple/storage-hosts`，每行一個。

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

整個磁碟唯讀與可寫入資料夾分別使用獨立的別名。可寫入資料夾僅允許新增檔案和資料夾。需要重新命名或取代原檔的應用程式可能無法儲存。Windows 伺服器的檔案系統須支援硬連結才能接收上傳。

共享的電腦重新啟動或磁碟重新插入後，資料夾可以繼續使用。資料夾刪除後重建，或同一路徑換了另一顆磁碟，都需要重新共享。檔案系統不記錄建立時間時，每次重新啟動後也要重新共享。暫停或移除共享會結束進行中的上傳。

應用程式傳輸檔案時會顯示進度和「停止」按鈕，停止後不會留下半個檔案。`storage get` 和 `storage put` 連續五分鐘收不到資料就會放棄。

### 在檔案管理員掛載網路磁碟

macOS Finder 使用 `mount_webdav`。Ubuntu 的 GNOME 檔案管理員需要 `gio` 和 GVfs DAV 後端。Windows 檔案總管需要啟用 WebClient 服務並保留可用的磁碟機代號，這項功能仍在測試中。

資料夾清單快取 2 秒，大檔案按每段最多 8 MB 讀取。分段讀取需要兩台電腦都是 0.3.6 或以上。檔名以 Unicode 傳輸，不受 Windows 字碼頁影響。Linux 上不是 Unicode 的檔名（例如舊的 GBK 或 Shift-JIS 名稱）會計入 PortRipple 顯示的數量，但無法開啟。

讀寫卷只允許複製新檔案，無法編輯、覆寫或刪除既有檔案，透過暫存檔儲存的程式也無法在上面儲存。請先確認傳輸結果再處理來源檔案。

- **macOS：** 對方電腦沒有回應時，複製的檔案會稍後傳送。「其他電腦」會顯示還有多少個檔案待傳送，在此之前請勿關機。對方拒絕的檔案會放進 `~/PortRipple/未傳送`（名稱隨應用程式語言變化）。讀取等待超過約 75 秒會報錯。
- **Linux：** 直接使用資料夾路徑的程式收不到上傳失敗的訊息。GNOME 檔案管理員和 `gio copy` 會等待並顯示錯誤。
- **Windows：** 單一檔案上限為 50 MB。更大的檔案請在 PortRipple 的檔案視窗裡傳輸，或調高 WebClient 服務的 `FileSizeLimitInBytes`。斷網約一分鐘後複製會報錯，可以重新複製。檔案時間不會保留。0.5.0 之前，新檔案傳過去是空的。

WebDAV 僅在用戶端本機執行，檔案經由 SSH 在區域網路傳輸。使用完畢後，請退出網路磁碟或中斷網路磁碟機連線。在 macOS 上，掛載過的共享會在下次登入和程序當機後自動恢復；伺服器離線時會等它上線。在 Finder 中退出只會停到下次登入，`portripple storage unmount 別名` 才會徹底停止。

### 在 Linux 伺服器重新插入隨身碟

新增共享時，PortRipple 會為可辨識的 USB 儲存裝置記錄指紋。要為舊共享加上這項更嚴格的檢查，請先核對實體裝置，趁兩個共享都能存取時在 Linux 伺服器執行下列指令。

```sh
portripple storage remember archive
portripple storage remember drop
```

將同一顆磁碟重新掛載到原路徑後，PortRipple 會核對 USB 序號、檔案系統 UUID 和資料夾身分，相符後沿用原權限。若缺少識別資訊或核對失敗，請先確認裝置，再重新建立受影響的共享。已暫停的共享維持暫停。必要時在用戶端重新掛載網路磁碟。

## 授權條款

Copyright (C) 2026 PortRipple contributors。PortRipple 是自由軟體，依 [GNU 通用公共授權條款](LICENSE)第 3 版或更新版本發布，不提供任何擔保。0.5.4 及更早版本依 MIT 授權條款發布，仍可依該條款使用。隨附的字型與函式庫保留各自的授權。
