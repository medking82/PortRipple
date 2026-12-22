![PortRipple](docs/guide/hero.svg)

# PortRipple · 區域網路 USB 共享

[English](README.md) · [简体中文](README.zh-CN.md) · [繁體中文](README.zh-TW.md) · [日本語](README.ja.md) · [한국어](README.ko.md)

透過 SSH 將安全金鑰、IPP 印表機或 USB/IP 裝置分享給多部電腦。預設不分享任何裝置。

[下載 PortRipple](https://github.com/medking82/PortRipple/releases/latest)

## 連接區域網路內的電腦

macOS、Linux 和 Windows 都能當伺服器或用戶端，也可同時擔任兩種角色。各平台支援的裝置有別，Windows 仍為實驗版本。請核對 SSH 主機指紋，將每把用戶端金鑰限制在單一共享項目。

![連接區域網路內的電腦](docs/guide/pair.svg)

<details>
<summary>選擇要共享的服務</summary>

為單一印表機指定專用的 IPP 連接埠。USB/IP 需另裝驅動程式，同一裝置一次只能由一部電腦接管。

![選擇要共享的服務](docs/guide/en/add.webp)

</details>

<details>
<summary>配對用戶端</summary>

每部電腦為各個共享項目建立獨立的 SSH 金鑰，核對伺服器指紋後設定別名。

![配對用戶端](docs/guide/en/guide.webp)

</details>

## 在 Ubuntu 使用 Mac 的安全金鑰

將 YubiKey 留在 Mac 上。Ubuntu 透過虛擬 HID 裝置讓瀏覽器進行驗證。出現提示時觸碰實體金鑰。

![在 Ubuntu 使用 Mac 的安全金鑰](docs/guide/auth.svg)

## 整個磁碟唯讀，指定資料夾可寫入

磁碟保持掛載在伺服器上。透過 `archive` 唯讀存取整個磁碟，透過 `drop` 在指定位置新增檔案與資料夾。兩者皆無法覆寫或刪除既有內容。

![整個磁碟唯讀，指定資料夾可寫入](docs/guide/perm.svg)

<details>
<summary>在伺服器設定資料夾權限</summary>

選取儲存共享、資料夾及存取權限，儲存後再建立第二個共享項目。

![在伺服器設定資料夾權限](docs/guide/en/storage.webp)

</details>

<details>
<summary>從用戶端瀏覽檔案</summary>

在「遠端連線」新增儲存共享連線，輸入已配對的 SSH 別名。按「瀏覽」在應用程式內查看檔案，或按「掛載」在系統檔案管理員開啟。

![從用戶端瀏覽檔案](docs/guide/en/browse.webp)

</details>

### 在檔案管理員掛載網路磁碟 · 0.3.3

macOS Finder 使用 `mount_webdav`。Ubuntu 的 GNOME 檔案管理員需要 `gio` 和 GVfs DAV 後端。Windows 檔案總管需要啟用 WebClient 服務並保留可用的磁碟機代號，這項功能仍在測試中。

![在檔案管理員掛載網路磁碟](docs/guide/mount.svg)

讀寫卷只允許複製新的非空檔案。空檔案請透過應用程式上傳。無法就地編輯、覆寫或刪除既有檔案。請先確認傳輸結果再處理來源檔案。

WebDAV 僅在用戶端本機執行，檔案經由 SSH 在區域網路傳輸。使用完畢後，請退出網路磁碟或中斷網路磁碟機連線。在 macOS 上，掛載過的共享會在下次登入和程序當機後自動恢復；伺服器離線時會等它上線。在 Finder 中退出只會停到下次登入，`portripple storage unmount 別名` 才會徹底停止。

## 檢查更新

啟動時與之後每天會自動檢查新版本，側欄出現藍色版本號即表示可更新。確認前不會下載，也可在「外觀」關閉自動檢查。Windows 安裝版與 AppImage 會原地更新，macOS 與 `.deb` 會開啟系統安裝程式。

PortRipple 從 GitHub Releases 取得更新清單，驗證 Ed25519 簽章後，再用 SHA-256 核對下載的安裝檔。

![檢查更新](docs/guide/upd.svg)

<details>
<summary>從外觀頁面檢查更新</summary>

按下檢查更新，確認下載，安裝完成後重新啟動應用程式。

![從外觀頁面檢查更新](docs/guide/en/appearance.webp)

</details>

macOS arm64 · Ubuntu 26.04 x64 · Windows x64

```sh
chmod +x PortRipple-x86_64.AppImage
./PortRipple-x86_64.AppImage
```

在伺服器選擇要分享的裝置，為每個用戶端建立獨立的 SSH 金鑰，將公鑰限制為單一分享指令。

瀏覽器使用遠端安全金鑰需要 Linux UHID。USB/IP 需要另行安裝驅動程式。Windows 仍在測試中。

關閉視窗會最小化。從 0.1.1 起，可在「外觀 → 檢查更新」確認下載。驗證簽章後開啟安裝程式或替換 AppImage。請重新啟動應用程式。

Ubuntu 的「外觀 → 即時背景」可透出後方視窗。即時磨砂與折射需啟用 Blur my Shell（已測試第 78 版）。僅在應用程式規則未使用且為預設值時設定 PortRipple 專用規則，切換至其他背景後會還原。若沒有該擴充功能或已有其他規則，則只啟用透明效果。

[SSH](README.md#pairing) · [MIT](LICENSE)

## 多伺服器與 UPS

Mac 和 Ubuntu 可同時提供及使用服務。所有端點升級至 0.1.5 後，可在遠端連線依優先順序輸入最多八個已配對的 SSH 別名，以半形逗號分隔。只選擇獲授權且可互換的裝置。列印範例為 `portripple client printer-a,printer-b 18631`。新連線會切換至可用端點，不會重送中斷的工作。USB/IP 需重新掛接，Linux 安全金鑰須分別註冊並重新驗證。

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

磁碟保持掛載於伺服器。在「新增共享 → 儲存共享」選擇目錄和權限，按「已共享」中的 RO 或 RW 調整權限。每個共享分別配對受限的 SSH 金鑰與別名，沿用強制命令。用戶端在遠端連線中新增儲存共享。常用別名可寫入 `~/.portripple/storage-hosts`，每行一個。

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

### 在 Linux 伺服器重新插入隨身碟

新增共享時，PortRipple 會為可辨識的 USB 儲存裝置記錄指紋。若已有共享，請先核對實體裝置，趁兩個共享都能存取時在 Linux 伺服器執行下列指令。

```sh
portripple storage remember archive
portripple storage remember drop
```

將同一顆磁碟重新掛載到原路徑後，PortRipple 會核對 USB 序號、檔案系統 UUID 和資料夾身分，相符後沿用原權限。若缺少識別資訊或核對失敗，請先確認裝置，再重新建立受影響的共享。已暫停的共享維持暫停。必要時在用戶端重新掛載網路磁碟。
