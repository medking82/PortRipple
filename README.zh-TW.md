![PortRipple。不用再來回插拔 USB。macOS、Linux、Windows 互相共享裝置。](docs/guide/zh-TW/hero.webp)

# PortRipple

[English](README.md) · [简体中文](README.zh-CN.md) · [繁體中文](README.zh-TW.md) · [日本語](README.ja.md) · [한국어](README.ko.md) · [MIT](LICENSE)

同時使用 macOS、Linux 和 Windows 時，常要把同一支安全金鑰或隨身碟在幾台電腦之間換來換去。這樣很麻煩，反覆插拔也會磨損連接埠。有了 PortRipple，裝置插著不動，其他電腦經由區域網路就能使用。

**[下載 PortRipple](https://github.com/medking82/PortRipple/releases/latest)**

## 每台都能共享，也能使用

所有電腦都用同一個應用程式，不分固定的主機。一台電腦可以共享自己的裝置，同時使用別台的裝置。下圖的 Mac 把安全金鑰共享給 Linux 電腦，也在使用那台電腦的磁碟。

![Mac 共享安全金鑰並使用磁碟，Linux 電腦共享磁碟並使用安全金鑰](docs/guide/zh-TW/both.svg)

「首頁」同時顯示兩邊：這台電腦共享了什麼，又在使用別台的什麼。

![首頁左側是三個共享項目，右側是正在使用的安全金鑰和資料夾](docs/guide/zh-TW/home.webp)

## 用插在別台電腦上的安全金鑰登入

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

**2. 配對另一台電腦。** 在「配對電腦」選擇共享項目，按「產生配對碼」。到另一台電腦的「使用別台」輸入這個短碼。配對碼只能使用一次，10 分鐘後失效。共享的電腦需要開啟 SSH 服務：macOS 開啟「遠端登入」，Linux 安裝 openssh-server。由 Windows 共享時，需要[手動設定 SSH](README.md#pairing)（英文）。

![配對電腦頁面顯示的配對碼](docs/guide/zh-TW/pair.webp)

**3. 開始使用。** 配對成功後會直接開啟。之後可以在「其他電腦」找到它。資料夾可以選擇「瀏覽」或「掛載」。

![在其他電腦中查看共享資料夾的檔案](docs/guide/zh-TW/open.webp)

「已共享」會列出這台電腦提供的所有項目，也可以在這裡暫停資料夾。點這裡或首頁上的垃圾桶圖示，確認後即可移除共享。

![已共享頁面列出兩個資料夾和一台印表機](docs/guide/zh-TW/shared.webp)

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

## 安裝與更新

啟動時與之後每天會自動檢查新版本，側欄出現藍色版本號即表示可更新。確認前不會下載，也可在「外觀」關閉自動檢查。Windows 安裝版與 AppImage 會原地更新，macOS 與 `.deb` 會開啟系統安裝程式。

PortRipple 從 GitHub Releases 取得更新清單，驗證 Ed25519 簽章後，再用 SHA-256 核對下載的安裝檔。

```sh
chmod +x PortRipple-x86_64.AppImage
./PortRipple-x86_64.AppImage
```

在伺服器選擇要分享的裝置，為每個用戶端建立獨立的 SSH 金鑰，將公鑰限制為單一分享指令。

瀏覽器使用遠端安全金鑰需要 Linux UHID。USB/IP 需要另行安裝驅動程式。Windows 仍在測試中。

關閉視窗會最小化。更新後請重新啟動應用程式。

Ubuntu 的「外觀 → 即時背景」可透出後方視窗。即時磨砂與折射需啟用 Blur my Shell（已測試第 78 版）。僅在應用程式規則未使用且為預設值時設定 PortRipple 專用規則，切換至其他背景後會還原。若沒有該擴充功能或已有其他規則，則只啟用透明效果。

[SSH](README.md#pairing) · [MIT](LICENSE)

## 多伺服器與 UPS

Mac 和 Ubuntu 可同時提供及使用服務。所有端點升級至 0.1.5 後，可在「其他電腦」依優先順序輸入最多八個已配對的 SSH 別名，以半形逗號分隔。只選擇獲授權且可互換的裝置。列印範例為 `portripple client printer-a,printer-b 18631`。新連線會切換至可用端點，不會重送中斷的工作。USB/IP 需重新掛接，Linux 安全金鑰須分別註冊並重新驗證。

若一台 UPS 同時供電給 Mac 和 PC，資料線只接 Mac。使用 [NUT](https://networkupstools.org/docs/man/macosx-ups.html) 提供狀態，讓 Windows 或 Ubuntu 以 netclient 模式監控實際供電的 UPS。確認網路也有備援電力。UPS 不加入切換群組。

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

介面支援 16 種語言，中文與日文依所選語言使用各自的字形。暫不支援阿拉伯文等由右至左的文字。檔名以 Unicode 傳輸，不受 Windows 字碼頁影響。在 Windows 上，JSON 輸出只含 ASCII，其他輸出依主控台字碼頁編碼。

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
portripple storage unmount drop   # macOS
portripple storage put drop report.pdf ./report.pdf
portripple storage get drop report.pdf ./copy.pdf
```

整個磁碟唯讀與可寫入資料夾分別使用獨立的別名。可寫入資料夾僅允許新增檔案和資料夾。需要重新命名或取代原檔的應用程式可能無法儲存。Windows 伺服器的檔案系統須支援硬連結才能接收上傳。

### 在檔案管理員掛載網路磁碟

macOS Finder 使用 `mount_webdav`。Ubuntu 的 GNOME 檔案管理員需要 `gio` 和 GVfs DAV 後端。Windows 檔案總管需要啟用 WebClient 服務並保留可用的磁碟機代號，這項功能仍在測試中。

讀寫卷只允許複製新的非空檔案。空檔案請透過應用程式上傳。無法就地編輯、覆寫或刪除既有檔案。請先確認傳輸結果再處理來源檔案。

WebDAV 僅在用戶端本機執行，檔案經由 SSH 在區域網路傳輸。使用完畢後，請退出網路磁碟或中斷網路磁碟機連線。在 macOS 上，掛載過的共享會在下次登入和程序當機後自動恢復；伺服器離線時會等它上線。在 Finder 中退出只會停到下次登入，`portripple storage unmount 別名` 才會徹底停止。

### 在 Linux 伺服器重新插入隨身碟

新增共享時，PortRipple 會為可辨識的 USB 儲存裝置記錄指紋。若已有共享，請先核對實體裝置，趁兩個共享都能存取時在 Linux 伺服器執行下列指令。

```sh
portripple storage remember archive
portripple storage remember drop
```

將同一顆磁碟重新掛載到原路徑後，PortRipple 會核對 USB 序號、檔案系統 UUID 和資料夾身分，相符後沿用原權限。若缺少識別資訊或核對失敗，請先確認裝置，再重新建立受影響的共享。已暫停的共享維持暫停。必要時在用戶端重新掛載網路磁碟。
