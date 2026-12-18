<img src="assets/PortRipple.png" alt="PortRipple" width="88">

# PortRipple · LAN 経由の USB 共有

[English](README.md) · [简体中文](README.zh-CN.md) · [繁體中文](README.zh-TW.md) · [日本語](README.ja.md) · [한국어](README.ko.md)

セキュリティキー、IPP プリンター、USB/IP デバイスを SSH 経由で複数の端末と共有できます。初期状態では共有は無効です。

[ダウンロード](https://github.com/medking82/PortRipple/releases/latest) · macOS arm64 · Ubuntu 26.04 x64 · Windows x64

```sh
chmod +x PortRipple-x86_64.AppImage
./PortRipple-x86_64.AppImage
```

サーバーで共有する機器を選びます。クライアントごとに SSH 鍵を作成し、公開鍵で実行できるコマンドを共有先ごとに制限してください。

ブラウザーでリモートキーを使うには Linux UHID が必要です。USB/IP ドライバーは別途導入してください。Windows 版は試験段階です。

ウィンドウを閉じると最小化されます。0.1.1 以降は「外観 → 更新を確認」からダウンロードできます。署名検証後にインストーラーが開くか、AppImage が置き換わります。更新後は再起動してください。

Ubuntu の「外観」で「ライブ」を選ぶと背後のウィンドウが透けて見えます。すりガラスと屈折には Blur my Shell（バージョン 78 で検証）が必要です。未使用の初期設定に限り PortRipple 専用のルールを設定します。ほかの背景に戻すと初期設定に戻ります。拡張機能がない場合や既存の設定がある場合は透明表示のみです。

[SSH](README.md#pairing) · [MIT](LICENSE)
