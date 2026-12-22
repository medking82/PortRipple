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

![共有するサービスを選ぶ](docs/guide/en/add.webp)

</details>

<details>
<summary>クライアントをペアリングする</summary>

クライアントと共有先の組み合わせごとに SSH 鍵を作成し、サーバーの指紋を確認して別名を設定します。

![クライアントをペアリングする](docs/guide/en/guide.webp)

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

![サーバーでアクセス権を設定する](docs/guide/en/storage.webp)

</details>

<details>
<summary>クライアントからファイルを開く</summary>

リモート接続でストレージ接続を追加し、ペアリング済みの SSH エイリアスを入力します。アプリ内でファイルを確認するか、「マウント」を選んでファイルマネージャーで開きます。

![クライアントからファイルを開く](docs/guide/en/browse.webp)

</details>

### ファイルマネージャーでネットワークドライブを開く · 0.3.3

macOS の Finder は `mount_webdav` を使用します。Ubuntu の GNOME ファイルには `gio` と GVfs DAV バックエンドが必要です。Windows のエクスプローラーでは WebClient サービスを有効にし、空きドライブ文字を用意してください。Windows 版は試験段階です。

![ファイルマネージャーでネットワークドライブを開く](docs/guide/mount.svg)

書き込み可能なボリュームには空でない新規ファイルをコピーできます。空ファイルはアプリからアップロードしてください。既存のファイルは編集、上書き、削除できません。転送を確認するまでは元のファイルを保管してください。

WebDAV はクライアントのループバックでのみ動作し、LAN 上では SSH でファイルを転送します。作業後はネットワークドライブを取り出すか、接続を切断してください。macOS では、マウントした共有は次回ログイン時とプロセスのクラッシュ後に自動で戻り、サーバーがオフラインなら復帰を待ちます。Finder で取り出すと次回ログインまで停止し、`portripple storage unmount エイリアス` で完全に停止します。

## 更新を確認する

起動時と 1 日 1 回、新しいバージョンを自動で確認します。サイドバーに青いバージョン番号が出たら更新できます。選択するまでダウンロードせず、自動確認は「外観」でオフにできます。Windows のインストール版と AppImage はその場で更新し、macOS と `.deb` はシステムのインストーラーを開きます。

GitHub Releases の更新情報を Ed25519 署名で検証し、ダウンロード後に SHA-256 でファイルを照合します。

![更新を確認する](docs/guide/upd.svg)

<details>
<summary>外観の設定から更新を確認する</summary>

更新を確認し、ダウンロードを承認します。インストール後はアプリを再起動してください。

![外観の設定から更新を確認する](docs/guide/en/appearance.webp)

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

Mac と Ubuntu は共有と接続を同時に実行できます。全端末を 0.1.5 以降に更新し、同じ用途で使用を許可した SSH 別名を優先順にカンマで区切って最大 8 件指定します。印刷の例は `portripple client printer-a,printer-b 18631` です。新規接続で切り替え、中断した処理は再送しません。USB/IP は再接続が必要です。Linux の予備キーは個別に登録し、切替後に再認証してください。

Mac と PC が同じ UPS から給電される場合、データケーブルは Mac に接続し、[NUT](https://networkupstools.org/docs/man/macosx-ups.html) を使います。Windows または Ubuntu では netclient で実際の給電元を監視します。ネットワーク機器の電源も確保し、UPS を切替対象から除外してください。

## Rust CLI と MCP

同梱の `portripple` または AppImage を使います。macOS では `PortRipple.app/Contents/MacOS` にあります。Windows では `portripple.exe` を使います。

```sh
portripple doctor --json
portripple status --json
portripple devices --json
portripple install --apply --json
portripple mcp
```

`install --apply` でユーザー専用の CLI と MCP をインストールし、出力された `command` と `args` をエージェントに登録します。`rollback --apply` で以前のコピーに戻せます。Windows では別の配布コピーから実行します。`update` は署名を検証し、`update --apply` はインストーラーを開くか AppImage を置き換えます。

```sh
portripple plan configure printer ipp 631
portripple pool lab primary,backup --apply
portripple pools --json
portripple client @lab 18631
```

新しい設定コマンドは確認後に `--apply` を付けて適用します。従来の `share` と `unshare` は即時適用です。プールにはペアリング済みで代替可能な機器の別名だけを指定します。次回起動時に反映されます。`key-auto` には Linux HID ソケットが必要です。マウント中のドライブは公開しないでください。

画面は 16 言語に対応し、中国語と日本語は選択した言語の字形で表示します。アラビア語など右から左に書く文字には未対応です。ファイル名は Unicode で送るため、Windows のコードページの影響を受けません。Windows では JSON 出力は ASCII のみで、ほかの出力はコンソールのコードページに従います。

`mcp` は標準入出力を使います。10 個の `portripple_` ツールは既定で読み取りとプレビューのみです。信頼できるローカル環境でのみ `mcp --allow-write` を有効にし、ユーザーの承認後に `confirm: true` を渡します。SSH ペアリング、ドライバーの導入、PIN 入力とタッチは端末で行います。

## ストレージ共有

サーバー側でディスクをマウントしたまま、共有の追加でフォルダーと権限を選びます。共有一覧の RO または RW で変更できます。共有ごとに強制コマンド付きの SSH 鍵と別名を設定します。クライアント側では新規接続からストレージを選択します。`~/.portripple/storage-hosts` に別名を 1 行ずつ登録できます。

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

読み取り専用のディスクと書き込み可能なフォルダーには個別のエイリアスを使用します。書き込みはファイルとフォルダーの新規作成に限ります。保存時にファイル名を変更したり、既存のファイルを置き換えたりするアプリでは保存に失敗する場合があります。Windows サーバーへのアップロードにはハードリンクが必要です。

### Linux サーバーに USB ドライブを再接続する

共有を新しく作成すると、PortRipple は識別可能な USB ドライブのフィンガープリントを記録します。既存の共有では実機を確認し、両方の共有が利用できる状態で Linux サーバー上で次のコマンドを実行します。

```sh
portripple storage remember archive
portripple storage remember drop
```

同じドライブを元のパスにマウントすると、USB シリアル番号、ファイルシステムの UUID、フォルダーの識別情報を照合し、一致すれば元の権限で利用できます。識別情報が不足している場合や照合に失敗した場合は、実機を確認して対象の共有を作り直してください。一時停止中の共有は自動で再開しません。必要に応じてクライアント側でも再マウントしてください。
