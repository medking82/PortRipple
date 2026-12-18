![PortRipple](docs/guide/hero.svg)

# PortRipple · LAN 経由の USB 共有

[English](README.md) · [简体中文](README.zh-CN.md) · [繁體中文](README.zh-TW.md) · [日本語](README.ja.md) · [한국어](README.ko.md)

セキュリティキー、IPP プリンター、USB/IP デバイスを SSH 経由で複数の端末と共有できます。初期状態では共有は無効です。

[PortRipple をダウンロード](https://github.com/medking82/PortRipple/releases/latest)

## LAN 内のパソコンをつなぐ

macOS、Linux、Windows はいずれもサーバーとクライアントを兼ねることができます。対応機器は環境によって異なり、Windows 版は試験提供です。SSH ホストの指紋を確認し、各鍵のアクセス先をひとつに限定してください。

![LAN 内のパソコンをつなぐ](docs/guide/pair.svg)

<details>
<summary>共有するサービスを選ぶ</summary>

プリンターには専用の IPP ポートを使います。USB/IP には別途ドライバーが必要で、同時に接続できるのは 1 台だけです。

![共有するサービスを選ぶ](docs/guide/ja/add.png)

</details>

<details>
<summary>クライアントをペアリングする</summary>

クライアントと共有先の組み合わせごとに SSH 鍵を作成し、サーバーの指紋を確認して別名を設定します。

![クライアントをペアリングする](docs/guide/ja/guide.png)

</details>

## Mac のセキュリティキーを Ubuntu で使う

YubiKey は Mac に挿したままにします。Ubuntu のブラウザーからは仮想 HID デバイスとして見えます。画面の指示に従って実物のキーに触れてください。

![Mac のセキュリティキーを Ubuntu で使う](docs/guide/auth.svg)

## フォルダーごとに書き込みを許可する

サーバーでドライブをマウントしたまま、`archive` で全体を読み取り専用にし、`drop` では指定フォルダー内の新規作成を許可します。上書きと削除はできません。

![フォルダーごとに書き込みを許可する](docs/guide/perm.svg)

<details>
<summary>サーバーでアクセス権を設定する</summary>

ストレージを選び、フォルダーと権限を指定します。もうひとつの共有先も個別に追加します。

![サーバーでアクセス権を設定する](docs/guide/ja/storage.png)

</details>

<details>
<summary>クライアントからファイルを開く</summary>

リモート接続でストレージ接続を追加し、設定済みの SSH エイリアスを入力して開きます。

![クライアントからファイルを開く](docs/guide/ja/browse.png)

</details>

## 更新を確認する

GitHub Releases の更新情報を Ed25519 署名で検証し、ダウンロード後に SHA-256 でファイルを照合します。

![更新を確認する](docs/guide/upd.svg)

<details>
<summary>外観の設定から更新を確認する</summary>

更新を確認し、ダウンロードを承認します。インストール後はアプリを再起動してください。

![外観の設定から更新を確認する](docs/guide/ja/appearance.png)

</details>

macOS arm64 · Ubuntu 26.04 x64 · Windows x64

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
