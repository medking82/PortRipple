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

[SSH](README.md#pairing) · [MIT](LICENSE)
