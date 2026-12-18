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
