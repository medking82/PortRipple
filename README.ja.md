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

## 複数サーバーと UPS

Mac と Ubuntu は共有と接続を同時に実行できます。全端末を 0.1.5 以降に更新し、同じ用途で使用を許可した SSH 別名を優先順にカンマで区切って最大 8 件指定します。印刷の例は `yubiswitch client printer-a,printer-b 18631` です。新規接続で切り替え、中断した処理は再送しません。USB/IP は再接続が必要です。Linux の予備キーは個別に登録し、切替後に再認証してください。

Mac と PC が同じ UPS から給電される場合、データケーブルは Mac に接続し、[NUT](https://networkupstools.org/docs/man/macosx-ups.html) を使います。Windows または Ubuntu では netclient で実際の給電元を監視します。ネットワーク機器の電源も確保し、UPS を切替対象から除外してください。

## Rust CLI と MCP

同梱の `yubiswitch` または AppImage を使います。macOS では `PortRipple.app/Contents/MacOS` にあります。Windows では `yubiswitch.exe` を使います。

```sh
yubiswitch doctor --json
yubiswitch status --json
yubiswitch devices --json
yubiswitch install --apply --json
yubiswitch mcp
```

`install --apply` でユーザー専用の CLI と MCP をインストールし、出力された `command` と `args` をエージェントに登録します。`rollback --apply` で以前のコピーに戻せます。Windows では別の配布コピーから実行します。`update` は署名を検証し、`update --apply` はインストーラーを開くか AppImage を置き換えます。

```sh
yubiswitch plan configure printer ipp 631
yubiswitch pool lab primary,backup --apply
yubiswitch pools --json
yubiswitch client @lab 18631
```

新しい設定コマンドは確認後に `--apply` を付けて適用します。従来の `share` と `unshare` は即時適用です。プールにはペアリング済みで代替可能な機器の別名だけを指定します。次回起動時に反映されます。`key-auto` には Linux HID ソケットが必要です。マウント中のドライブは公開しないでください。

`mcp` は標準入出力を使います。10 個の `portripple_` ツールは既定で読み取りとプレビューのみです。信頼できるローカル環境でのみ `mcp --allow-write` を有効にし、ユーザーの承認後に `confirm: true` を渡します。SSH ペアリング、ドライバーの導入、PIN 入力とタッチは端末で行います。

## ストレージ共有

サーバー側でディスクをマウントしたまま、共有の追加でフォルダーと権限を選びます。共有一覧の RO または RW で変更できます。共有ごとに強制コマンド付きの SSH 鍵と別名を設定します。クライアント側では新規接続からストレージを選択します。`~/.yubiswitch/storage-hosts` に別名を 1 行ずつ登録できます。

```sh
yubiswitch storage share archive ro "/media/usb"
yubiswitch storage share drop rw "/media/usb/PortRipple"
yubiswitch storage access drop ro
yubiswitch storage access drop rw
yubiswitch storage list archive
yubiswitch storage put drop report.pdf ./report.pdf
yubiswitch storage get drop report.pdf ./copy.pdf
```

読み取り専用のディスクと書き込み可能なフォルダーには別の別名を使います。アプリ内での新規作成のみ許可し、上書き、削除、リンク、範囲外へのアクセスを拒否します。Windows サーバーにはハードリンクが必要です。Linux はマウントを識別するため、再起動または再マウント後にディスクを確認して共有を作り直してください。
