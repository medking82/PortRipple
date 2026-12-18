<img src="assets/PortRipple.png" alt="PortRipple" width="88">

# PortRipple · 區域網路 USB 共享

[English](README.md) · [简体中文](README.zh-CN.md) · [繁體中文](README.zh-TW.md) · [日本語](README.ja.md) · [한국어](README.ko.md)

透過 SSH 將安全金鑰、IPP 印表機或 USB/IP 裝置分享給多部電腦。預設不分享任何裝置。

[下載安裝檔](https://github.com/medking82/PortRipple/releases/latest) · macOS arm64 · Ubuntu 26.04 x64 · Windows x64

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

Mac 和 Ubuntu 可同時提供及使用服務。所有端點升級至 0.1.5 後，可在遠端連線依優先順序輸入最多八個已配對的 SSH 別名，以半形逗號分隔。只選擇獲授權且可互換的裝置。列印範例為 `yubiswitch client printer-a,printer-b 18631`。新連線會切換至可用端點，不會重送中斷的工作。USB/IP 需重新掛接，Linux 安全金鑰須分別註冊並重新驗證。

若一台 UPS 同時供電給 Mac 和 PC，資料線只接 Mac。使用 [NUT](https://networkupstools.org/docs/man/macosx-ups.html) 提供狀態，讓 Windows 或 Ubuntu 以 netclient 模式監控實際供電的 UPS。確認網路也有備援電力。UPS 不加入切換群組。

## Rust CLI 與 MCP

使用套件中的 `yubiswitch`，也可直接執行 AppImage。macOS 程式位於 `PortRipple.app/Contents/MacOS`，Windows 使用 `yubiswitch.exe`。

```sh
yubiswitch doctor --json
yubiswitch status --json
yubiswitch devices --json
yubiswitch install --apply --json
yubiswitch mcp
```

`install --apply` 為目前使用者安裝 CLI 與 MCP 副本。將回傳的 `command` 和 `args` 填入代理程式設定。`rollback --apply` 還原前一份副本。Windows 請從另一份發行套件執行。`update` 驗證桌面版更新清單簽章，`update --apply` 開啟安裝程式或替換執行中的 AppImage。

```sh
yubiswitch plan configure printer ipp 631
yubiswitch pool lab primary,backup --apply
yubiswitch pools --json
yubiswitch client @lab 18631
```

新增設定指令預設只預覽，核對後加上 `--apply`。舊指令 `share` 與 `unshare` 仍立即生效。排程集區只填已配對且可互換的裝置別名，下次啟動生效。`key-auto` 需要 Linux HID 通訊端。請勿匯出已掛載的磁碟。

`mcp` 使用標準輸入輸出，十個 `portripple_` 工具預設唯讀或僅預覽。僅在可信任的本機代理程式啟用 `mcp --allow-write`，取得使用者同意後才傳入 `confirm: true`。SSH 配對、驅動程式安裝、PIN 輸入與觸碰由本機使用者完成。

## 儲存共享

磁碟保持掛載於伺服器。在「新增共享 → 儲存共享」選擇目錄和權限，按「已共享」中的 RO 或 RW 調整權限。每個共享分別配對受限的 SSH 金鑰與別名，沿用強制命令。用戶端在遠端連線中新增儲存共享。常用別名可寫入 `~/.yubiswitch/storage-hosts`，每行一個。

```sh
yubiswitch storage share archive ro "/media/usb"
yubiswitch storage share drop rw "/media/usb/PortRipple"
yubiswitch storage access drop ro
yubiswitch storage access drop rw
yubiswitch storage list archive
yubiswitch storage put drop report.pdf ./report.pdf
yubiswitch storage get drop report.pdf ./copy.pdf
```

整個磁碟唯讀與子目錄讀寫使用不同別名。只可新增，拒絕重名、連結及路徑越界，不能覆寫或刪除。Windows 伺服器需要硬連結支援。Linux 綁定目前掛載，重新啟動或掛載後須確認磁碟並重新建立共享。在應用程式內瀏覽檔案。
