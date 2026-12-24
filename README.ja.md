![PortRipple。USB の抜き差しはもう要らない。macOS、Linux、Windows で機器を共有できます。](docs/guide/ja/hero.webp)

# PortRipple

[English](README.md) · [简体中文](README.zh-CN.md) · [繁體中文](README.zh-TW.md) · [日本語](README.ja.md) · [한국어](README.ko.md) · [MIT](LICENSE)

macOS、Linux、Windows を使い分けていると、同じセキュリティキーや USB メモリーを何度も差し替えることになります。手間がかかり、抜き差しのたびにポートも傷みます。PortRipple なら機器は挿したまま、ほかのパソコンから LAN 経由で使えます。

**[PortRipple をダウンロード](https://github.com/medking82/PortRipple/releases/latest)**

## どのパソコンも共有でき、使える

すべてのパソコンで同じアプリを使い、決まったサーバーはありません。自分の機器を共有しながら、ほかのパソコンの機器も同時に使えます。下の例では、Mac がセキュリティキーを Linux PC と共有し、その PC のドライブを使っています。

![Mac はセキュリティキーを共有してドライブを利用し、Linux PC はドライブを共有してセキュリティキーを利用する](docs/guide/ja/both.svg)

「ホーム」には、このパソコンが共有しているものと、ほかのパソコンから使っているものが並びます。

![左に 3 つの共有、右に利用中のセキュリティキーとフォルダーがあるホーム](docs/guide/ja/home.webp)

## 別のパソコンに挿したセキュリティキーでサインイン

YubiKey は Mac に挿したままです。Linux のブラウザーには仮想のキーとして見えます。サイトに求められたら、実物のキーにタッチします。複数のパソコンが同時に接続でき、キーは要求をひとつずつ処理します。

![Linux でサインインし、Mac のキーにタッチする](docs/guide/ja/key.svg)

## ドライブを共有しても、元のファイルは変わらない

ドライブ全体は読み取り専用にし、新しいファイルを受け取るフォルダーをひとつ決めます。どの共有でも、既存のファイルの変更や削除はできません。PortRipple で開くことも、ファイルマネージャーにマウントすることもできます。

![archive はドライブ全体を読み取り、drop は新規ファイルも追加できる。どちらも変更と削除はできない](docs/guide/ja/folder.svg)

## 印刷やほかの USB 機器

プリントサービス（IPP）を使えば、複数のパソコンで 1 台のプリンターを使えます。スキャナーなどほかの USB 機器には USB/IP を使います。別途ドライバーが必要で、同時に使えるのは 1 台だけです。

## 許可したものだけを使える

インストール直後は何も共有しません。共有するものは自分で選び、パソコンと共有の組み合わせごとに SSH 鍵を用意します。接続には OpenSSH を使い、通信は LAN 内だけです。クラウドもアカウントも要りません。

![SSH 鍵ひとつで開ける共有はひとつ。鍵がなければ接続できない](docs/guide/ja/pair.svg)

## はじめかた

**1. 共有するものを選ぶ。** 機器を接続したパソコンで「共有を追加」を開き、プリントサービス、USB 機器、フォルダーから選びます。セキュリティキーのスイッチは「この端末」にあります。

![共有を追加でフォルダーと読み書きの権限を選ぶ](docs/guide/ja/add.webp)

**2. もう 1 台とペアリングする。** ペアリングの画面で共有を選び、「コードを作成」を押します。もう 1 台で「ほかのパソコンを使う」を開き、その短いコードを入力します。コードは 1 回だけ使え、10 分で無効になります。共有側では SSH サーバーを有効にしてください。macOS は「リモートログイン」、Linux は openssh-server、Windows は「設定 → システム → オプション機能」で追加して開始する OpenSSH サーバーです。Windows から短いコードで共有するには 0.4.3 が必要です。

![ペアリング画面に表示されたコード](docs/guide/ja/pair.webp)

**3. 使う。** ペアリングが済むとそのまま開きます。次からは「ほかのパソコン」にあります。フォルダーは一覧で開くか、「マウント」を選びます。

![ほかのパソコンの共有フォルダーのファイルを見る](docs/guide/ja/open.webp)

「共有中」には、このパソコンが提供しているものがすべて表示されます。フォルダーの一時停止もここでできます。ここかホームのごみ箱アイコンを押して確認すると、共有を解除できます。ほかのパソコンから使っている項目のごみ箱アイコンは、このパソコンから接続を削除します。

![共有中にフォルダー 2 件とプリンター 1 台が並ぶ](docs/guide/ja/shared.webp)

### AI エージェントに設定を任せる

Claude Code や Codex など、パソコンでコマンドを実行できるエージェントに次の文を渡します。

```text
このパソコンに PortRipple の最新版を入れて設定してください。先に README を読んでください。
https://github.com/medking82/PortRipple/blob/main/README.ja.md

1. このパソコンは機器を共有する側か、使う側か、どの機器かを最初に聞いてください。
2. GitHub Releases からこの OS 用のパッケージをダウンロードし、SHA256SUMS で確認してからインストールしてください。
3. 共有する側なら SSH サーバーを有効にし、ローカルネットワークからの接続だけを許可してください。
4. sudo や管理者権限の使用、ドライバーのインストール、システム設定の変更の前に、内容を説明して返事を待ってください。
5. PortRipple を MCP サーバーに追加してください（portripple mcp）。--allow-write は付けず、読み取り専用のままにしてください。
6. ペアリングコードの作り方と入力する場所を教えてください。コードは公開しないでください。
7. 共有が使えることを確認し、変更した内容と元に戻す方法を一覧にしてください。
```

## OS ごとの対応状況

|  | macOS | Linux | Windows |
| --- | --- | --- | --- |
| プリンターの共有と利用 | 対応 | 対応 | 対応 |
| フォルダーの共有と閲覧 | 対応 | 対応 | 対応 |
| ファイルマネージャーへのマウント | Finder | GNOME ファイル | エクスプローラー（試験的） |
| セキュリティキーの共有 | 対応（YubiKey で確認） | HID デバイスの権限が必要 | 未確認 |
| 共有キーをブラウザーで使う | 非対応 | 対応 | 非対応 |
| ほかの USB 機器 | 別途ドライバーが必要 | 別途ドライバーが必要 | 別途ドライバーが必要 |

Apple シリコン搭載 Mac、Ubuntu 26.04 x64、Windows x64 用を配布しています。まだ初期の版で、Windows 対応は試験段階です。Windows 版は Windows 11 の実機でテストしています。

## デスクトップアプリ

PortRipple を開くか、`portripple gui [DIR]` を実行します。新規インストールの設定は `~/.portripple` に入り、既存の設定は自動で検出します。SSH の強制コマンドでは、これまでの設定パスをそのまま使ってください。macOS では `portripple native DIR` で以前の中国語版 AppKit コンソールを開けます。CLI だけが必要なら `--no-default-features` を付けてビルドします。

画面は 16 言語に対応しています。簡体字中国語、繁体字中国語、英語、日本語、韓国語、スペイン語、フランス語、ドイツ語、ポルトガル語、ロシア語、イタリア語、インドネシア語、ベトナム語、タイ語、トルコ語、ヒンディー語です。中国語と日本語は選択した言語の字形で表示します。アラビア語など右から左に書く文字には未対応です。

「外観」では「オーロラ」と「デスクトップ」の背景を切り替え、「すりガラス」か「リキッドガラス」を選び、不透明度を調整できます。macOS ではシステムのぼかしと利用可能な Liquid Glass、Windows では Acrylic を使います。Ubuntu の「デスクトップ」は壁紙だけを表示します。

Ubuntu で「ライブ」を選ぶと、背後のウィンドウが透けて見えます。リアルタイムのすりガラスとリキッドガラスには Blur my Shell（バージョン 78 で検証）が必要です。アプリの規則が未使用の初期状態のときだけ、PortRipple 専用の規則を設定します。ほかの背景に戻すと初期設定に戻ります。拡張機能がない場合や既存の規則がある場合は、透明表示だけになります。画面収録の許可は不要です。同梱の CJK フォントのサブセットは [SIL Open Font License](src/desktop/fonts/OFL.txt) で配布しています。

## インストールと更新

[ダウンロードページ](https://github.com/medking82/PortRipple/releases/latest)に Apple シリコン搭載 Mac、Ubuntu 26.04 x64、Windows x64 用があります。Ubuntu では AppImage をダウンロードし、実行権限を付けて起動できます。AppImage には FUSE が必要で、ドライバーはインストールしません。

```sh
chmod +x PortRipple-x86_64.AppImage
./PortRipple-x86_64.AppImage
```

ウィンドウを閉じるとアプリが終了します。ほかのパソコンの機器を使っているときや転送中は、先に確認します。このパソコンが共有している機器には影響しません。Windows と Linux では、「外観」の「閉じると最小化」をオンにできます。

起動時と 1 日 1 回、GitHub で新しいバージョンを確認します。サイドバーに青いバージョン番号が出たら更新できます。選択するまでダウンロードせず、確認は「外観」でオフにできます。Windows のインストール版と AppImage はその場で更新し、macOS と `.deb` はシステムのインストーラーを開きます。更新情報の Ed25519 署名を検証してから、ダウンロードしたファイルを SHA-256 で照合します。

更新が終わると、ウィンドウは自動で再起動します。使用中の接続があるときは、再起動ボタンを押すまで待ちます。0.4.6 より前の版は手動で再起動してください。別に動かしているバックグラウンドのクライアントは、使っていないときに再起動します。0.1.0 からは一度だけ手動で更新する必要があります。パッケージに発行元の署名はありません。

## ビルド

Rust 安定版 1.95 以降が必要です。実行する OS の上でビルドしてください。

```sh
cargo test --locked
cargo build --release --locked
```

`target/release/portripple`（Windows では `portripple.exe`）を信頼できる実行ファイル用のディレクトリに置きます。引数なしで実行すると `~/.portripple` を管理します。`portripple gui /absolute/private/directory` で場所を指定することもできます。Mac でアプリにまとめるには次のようにします。

```sh
mkdir -p PortRipple.app/Contents/MacOS PortRipple.app/Contents/Resources
cp LICENSE src/desktop/fonts/OFL.txt PortRipple.app/Contents/Resources/
cp deploy/Info.plist PortRipple.app/Contents/
cp target/release/portripple PortRipple.app/Contents/MacOS/
codesign --force --sign - PortRipple.app
```

## 共有する機器を選ぶ

専用のサービスアカウントだけがアクセスできるディレクトリを 1 つ作ります。同じ機器を使うクライアントはすべてこのディレクトリを使います。Windows では絶対パスを使い、所有者だけにアクセスを許可してください。ID とポートは自分の環境の値に置き換え、必要な行だけを実行します。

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

共有名は 1～48 文字の英小文字、数字、ハイフンです。既存の名前は上書きできません。設定を作っただけでは、ネットワークからはアクセスできません。

## ペアリング

両方のパソコンが 0.4.0 以降なら、アプリと CLI のどちらでも短いコードでペアリングできます。Windows から共有する場合、Windows 側は 0.4.3 が必要です。Windows のアカウント名に空白や英字以外の文字があるときは、もう一方も 0.4.3 が必要です。

```sh
portripple pair invite printer                       # on the computer that shares
portripple pair join me@192.168.1.20/K7QF-29XM-4TRA  # on the computer that uses it
```

コードにはアドレスと 60 ビットの乱数が入っています。両方のパソコンはここから一時的な SSH 鍵を作ります。OpenSSH がこの鍵に許可する操作は、今後使う公開鍵と共有名の交換だけです。応答には SSH ホスト鍵による証明が付くため、ネットワーク上の別の機器が共有側になりすますことはできません。コードは 1 回だけ使え、10 分で無効になります。その間にコードを知った人は誰でもこの共有とペアリングできるので、公開しないでください。

共有側の `~/.ssh/authorized_keys` には、制限付きの行が 1 行追加されます。もう一方には、鍵、固定したホスト鍵、`printer-studio` のような別名が `~/.ssh/portripple` に保存され、`~/.ssh/config` に `Include` が 1 行追加されます。アクセスを止めるには、そのパソコンの行を削除します。

Windows のアカウントが管理者の場合、OpenSSH は `C:\ProgramData\ssh\administrators_authorized_keys` を読みます。コードの作成時に Windows が許可を求め、ペアリングしたパソコンからのコマンドは管理者権限で動きます。標準アカウントで共有すれば、どちらも避けられます。SSH サーバーのシェルは既定の `cmd.exe` にしてください。

### 手動でペアリングする

管理者権限のない専用アカウントを使い、クライアントと共有の組み合わせごとに別の鍵を用意し、ホストのフィンガープリントを確認します。サービスアカウントの `authorized_keys` で、公開鍵ごとに実行できるコマンドを 1 つに固定します。パスと鍵は自分のものに置き換えてください。シェル、転送、設定ディレクトリへのアクセスは許可しないでください。機器をつなぐ前に、OpenSSH で制限が効いていることを確認します。

```text
restrict,command="/usr/local/bin/portripple serve /home/share/.portripple printer" ssh-ed25519 REPLACE_WITH_CLIENT_PUBLIC_KEY
```

パソコンを追加するときは、そのパソコンの鍵で行を増やします。別の機器を共有するときは `printer` をその共有名に変えます。クライアントの SSH 設定に別名を書き、`known_hosts` は別途用意します。

```text
Host lab-printer
    HostName printer-host.local
    User share
    IdentityFile ~/.ssh/lab-printer
    IdentitiesOnly yes
```

`RemoteCommand` は設定せず、標準出力にメッセージを出さないでください。クライアントには対話なしの認証と厳密なホスト鍵の確認が必要です。クライアントは Ctrl+C で止めます。`portripple unshare "$D" printer` を実行すると、以後の接続を拒否します。すぐにアクセスを取り消すには、対応する SSH 鍵を削除し、既存のセッションも終了してください。同じ共有名を再び使うと、残っている古い鍵でもアクセスできるようになります。

### プリンター

ローカルの印刷キューで共有済みの USB プリンターなど、1 台のプリンター専用のローカル IPP サービスを使います。許可の対象は、ほかのキューや管理画面を含む**ポート全体**です。制限のないプリントサーバーは公開しないでください。

`portripple client lab-printer 18631` を実行し、`ipp://127.0.0.1:18631/ipp/print` のような実際のキューのパスでプリンターを追加します。複数のクライアントが同じキューを使えます。ローカルの待ち受けごとに最大 16 接続です。

### セキュリティキー

共有キーを使う側には、リトルエンディアンの Linux、OpenFile に対応した systemd、UHID（デバイス番号 10:239）が必要です。

1. 実行ファイルを `/usr/local/bin/portripple` に置き、`uhid` を読み込みます。
2. `deploy` にある 2 つの systemd ユニットを `/etc/systemd/system` にコピーし、ソケットユニットの `SocketUser` を信頼できるデスクトップユーザーにします。初期設定では root だけが使えます。
3. 管理者として `systemctl daemon-reload` と `systemctl enable --now portripple-fido.socket` を実行します。`/dev/uhid` の制限はそのままにします。
4. デスクトップユーザーで `portripple key lab-key` を実行します。`lab-key` はキーの共有とペアリングした別名です。

アンインストールする前に、このソケットを停止して無効にしてください。

複数のクライアントを接続したままにできます。共有側はロックを使って要求を 1 つずつ処理し、使用中は `CHANNEL_BUSY` を返します。サインインの処理は、応答の間に最長 30 秒ロックを保持します。PIN の確認は複数の操作に分かれます。同時にサインインすると、キーが別のクライアントの操作を無効にすることがあるので避けてください。PIN の確認は自動で再試行しません。タッチは待機中の要求を承認します。心当たりのある要求だけにタッチしてください。

ほかのプログラムと連携する場合、`portripple key-stdio lab-key` は 64 バイトの CTAPHID レポートを標準入出力でやり取りします。ブラウザーから見えるデバイスは作りません。

### ほかの USB 機器

まず、分離した互換性のある [USB/IP 1.1.1 バックエンド](https://docs.kernel.org/usb/usbip_protocol.html)で機器をエクスポートします。ループバックだけで待ち受けるか、ネットワークからの直接アクセスを遮断してください。クライアントで `portripple client lab-scanner 13240` を実行し、このポートに対応したインポートツールを使います。Linux で `vhci_hcd` を読み込んだ場合の例です。

```sh
usbip --tcp-port 13240 list -r 127.0.0.1
sudo usbip --tcp-port 13240 attach -r 127.0.0.1 -b 1-2
usbip port
```

トンネルを止める前に、インポートツールで割り当てられた仮想ポートを切り離します。1 台の機器を同時に使えるクライアントは 1 台です。共有側は、許可したバス ID だけに一覧表示とインポートを認め、デバイス番号を含む USB/IP 記述子を確認します。変更があれば許可し直してください。同一の機器に差し替えた場合は、区別できないことがあります。ドライバーとカーネルモジュールは含まれず、ホストからの自動切り離しも行いません。

## 検証

`cargo clippy --locked --all-targets -- -D warnings` と `cargo test --locked` を実行します。次のテストは任意です。使っていない実物のキーに INIT と GetInfo だけを送り、最初のセッションを接続したまま 2 つ目を開きます。

```sh
PORTRIPPLE_TEST_VID=1050 PORTRIPPLE_TEST_PID=0406 cargo test --locked --test discovery -- --ignored
```

これまでに確認したのは、macOS と Ubuntu でのビルド、Mac につないだ実物のキー、SSH 経由で同時に行う 2 件の IPP 属性の問い合わせ、USB/IP プロトコルのテストデータです。用紙への印刷、実機での USB/IP インポート、この単体版によるブラウザーでのサインインは、実機での検証が必要です。この独立したプロジェクトには、個人用の配備スクリプト、アカウント設定、第三者の USB サーバーは含まれません。

## 複数のサーバー

Mac と Ubuntu は、自分の機器を共有しながらほかのサーバーにも接続できます。プールを使うには、すべての端末を 0.1.5 以降にします。「ほかのパソコン → 新規接続」で、個別にペアリングした SSH 別名を優先順にカンマで区切り、最大 8 件入力します。同じデータを送ってよい、代替可能な機器だけを指定してください。LAN 内の探索は行いません。

- 印刷キューは `portripple client printer-a,printer-b 18631` を使います。両方のサーバーでキューのパスを同じにします。USB/IP では、バス ID が同じ同等の機器と対応するドライバーを使い、切断後はインポートし直します。
- Linux UHID では、上記の標準ソケットを使って `portripple key key-a,key-b` を実行します。`key-auto` は既存の /run/portripple-hid.sock を使う構成向けです。仮想デバイスごとに中継は 1 つだけ動かします。どのキーも、使うアカウントに個別に登録しておく必要があります。macOS は実物のキーを共有できますが、このビルドにはブラウザー用の仮想 HID クライアントがありません。
- データを送る前に準備完了の応答を待ちます。動いている接続先を優先し、失敗したホストは 10 秒間優先度を下げます。通信中の接続は同じホストにとどまり、切断されても最後の要求は再送しません。印刷し直す前にキューを確認してください。キーが切り替わったら、どのキーが有効かを確認して認証をやり直します。認証情報をキーの間でコピーすることはありません。

## 1 台の UPS で Mac と PC に給電する

UPS のデータケーブルは Mac につなぎます。両方のパソコンと、通信に必要なネットワーク機器にも予備電源を用意します。対応する UPS では [macosx-ups](https://networkupstools.org/docs/man/macosx-ups.html) と [upsd](https://networkupstools.org/docs/man/upsd.conf.html) を使います。TCP 3493 は信頼できる監視クライアントだけに許可し、クライアントが終了するまで Mac を動かしておきます。

Windows で表示するだけなら [WinNUT](https://github.com/nutdotnet/WinNUT-Client) が使えます。無人で終了させるには、互換性のある [Windows 用 NUT サービス](https://networkupstools.org/docs/man/nut.exe.html)か Ubuntu の nut-monitor を netclient モードで使い、専用の secondary アカウントを設定します。使い始める前に、UPS 名、状態、通信が切れたときの動作、終了の設定を確認してください。監視する UPS は、実際に給電しているものにします。PortRipple の切り替え対象に入れたり、USB/IP で公開したりしないでください。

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

Windows では JSON 出力は ASCII のみで、ほかの出力はコンソールのコードページに従います。

`mcp` は標準入出力を使います。10 個の `portripple_` ツールは既定で読み取りとプレビューのみです。信頼できるローカル環境でのみ `mcp --allow-write` を有効にし、ユーザーの承認後に `confirm: true` を渡します。SSH ペアリング、ドライバーの導入、PIN 入力とタッチは端末で行います。

## ストレージ共有

サーバー側でディスクをマウントしたまま、共有の追加でフォルダーと権限を選びます。「共有中」の「読み取り専用」または「読み書き」ボタンで変更できます。共有ごとに強制コマンド付きの SSH 鍵と別名を設定します。クライアント側では「ほかのパソコン → 新規接続」でフォルダーを選択します。`~/.portripple/storage-hosts` に別名を 1 行ずつ登録できます。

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

読み取り専用のディスクと書き込み可能なフォルダーには個別のエイリアスを使用します。書き込みはファイルとフォルダーの新規作成に限ります。保存時にファイル名を変更したり、既存のファイルを置き換えたりするアプリでは保存に失敗する場合があります。Windows サーバーへのアップロードにはハードリンクが必要です。

### ファイルマネージャーでネットワークドライブを開く

macOS の Finder は `mount_webdav` を使用します。Ubuntu の GNOME ファイルには `gio` と GVfs DAV バックエンドが必要です。Windows のエクスプローラーでは WebClient サービスを有効にし、空きドライブ文字を用意してください。Windows 版は試験段階です。

フォルダーの一覧は 2 秒間保持し、大きなファイルは最大 8 MB ずつ読み込みます。分割読み込みには、両方のパソコンに 0.3.6 以降が必要です。ファイル名は Unicode で送るため、Windows のコードページの影響を受けません。古い GBK や Shift-JIS など、Unicode ではない Linux のファイル名は PortRipple の件数には入りますが、開けません。

書き込み可能なボリュームには空でない新規ファイルをコピーできます。空ファイルはアプリからアップロードしてください。既存のファイルは編集、上書き、削除できません。転送を確認するまでは元のファイルを保管してください。

WebDAV はクライアントのループバックでのみ動作し、LAN 上では SSH でファイルを転送します。作業後はネットワークドライブを取り出すか、接続を切断してください。macOS では、マウントした共有は次回ログイン時とプロセスのクラッシュ後に自動で戻り、サーバーがオフラインなら復帰を待ちます。Finder で取り出すと次回ログインまで停止し、`portripple storage unmount エイリアス` で完全に停止します。

### Linux サーバーに USB ドライブを再接続する

共有を新しく作成すると、PortRipple は識別可能な USB ドライブのフィンガープリントを記録します。既存の共有では実機を確認し、両方の共有が利用できる状態で Linux サーバー上で次のコマンドを実行します。

```sh
portripple storage remember archive
portripple storage remember drop
```

同じドライブを元のパスにマウントすると、USB シリアル番号、ファイルシステムの UUID、フォルダーの識別情報を照合し、一致すれば元の権限で利用できます。識別情報が不足している場合や照合に失敗した場合は、実機を確認して対象の共有を作り直してください。一時停止中の共有は自動で再開しません。必要に応じてクライアント側でも再マウントしてください。
