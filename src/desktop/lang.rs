use std::path::Path;
pub const NAMES: [&str; 5] = ["简体中文", "繁體中文", "English", "日本語", "한국어"];
const CODES: [&str; 5] = ["zh-Hans", "zh-Hant", "en", "ja", "ko"];
#[derive(Clone, Copy, PartialEq)]
pub struct Lang(pub usize);
impl Lang {
    pub fn detect(tag: &str) -> Self {
        let tag = tag.replace('_', "-").to_lowercase();
        Self(match tag.split('-').next() {
            Some("zh")
                if tag.contains("hant")
                    || tag
                        .split('-')
                        .any(|region| matches!(region, "tw" | "hk" | "mo")) =>
            {
                1
            }
            Some("zh") => 0,
            Some("ja") => 3,
            Some("ko") => 4,
            _ => 2,
        })
    }
    pub fn load(dir: &Path) -> Self {
        let saved = std::fs::read_to_string(dir.join("language")).ok();
        saved
            .and_then(|s| CODES.iter().position(|c| *c == s.trim()))
            .map(Self)
            .unwrap_or_else(|| Self::detect(&sys_locale::get_locale().unwrap_or_default()))
    }
    pub fn save(self, dir: &Path) -> std::io::Result<()> {
        std::fs::write(dir.join("language"), CODES[self.0])
    }
}
#[test]
fn locales() {
    for (s, i) in [
        ("zh_CN", 0),
        ("zh-HK", 1),
        ("zh-Hant-TW", 1),
        ("en-US", 2),
        ("ja-JP", 3),
        ("ko_KR", 4),
        ("fr", 2),
    ] {
        assert_eq!(Lang::detect(s).0, i)
    }
    for (i, c) in CODES.iter().enumerate() {
        assert_eq!(Lang::detect(c).0, i)
    }
}
pub const SERVER: [&str; 5] = ["服务器", "伺服器", "Server", "サーバー", "서버"];
pub const CLIENT: [&str; 5] = ["客户端", "用戶端", "Client", "クライアント", "클라이언트"];
pub const LOCAL: [&str; 5] = ["本机设备", "本機裝置", "Devices", "この端末", "내 장치"];
pub const SHARED: [&str; 5] = ["已共享", "已共享", "Shared", "共有中", "공유 중"];
pub const ADD: [&str; 5] = [
    "添加共享",
    "新增共享",
    "Add share",
    "共有を追加",
    "공유 추가",
];
pub const REMOTE: [&str; 5] = [
    "远程连接",
    "遠端連線",
    "Connections",
    "リモート接続",
    "원격 연결",
];
pub const GUIDE: [&str; 5] = [
    "配对指南",
    "配對指南",
    "Pairing guide",
    "ペアリング",
    "페어링 안내",
];
pub const COUNT: [&str; 5] = [
    "检测到 {} 台 USB 设备",
    "偵測到 {} 台 USB 裝置",
    "USB devices detected: {}",
    "USB デバイス：{} 台",
    "USB 장치 {}개 감지됨",
];
pub const GRANTED: [&str; 5] = [
    "已保存 {} 项共享",
    "已儲存 {} 項共享",
    "Saved shares · {}",
    "保存済みの共有 · {}",
    "저장된 공유 · {}",
];
pub const PAUSE: [&str; 5] = ["暂停", "暫停", "Pause", "一時停止", "일시 중지"];
pub const RESUME: [&str; 5] = ["恢复", "恢復", "Resume", "再開", "재개"];
pub const PAUSED: [&str; 5] = ["已暂停", "已暫停", "Paused", "停止中", "일시 중지됨"];
pub const MISSING: [&str; 5] = ["离线", "離線", "Offline", "オフライン", "오프라인"];
pub const VERIFY_DISK: [&str; 5] = [
    "需重新核对磁盘",
    "需重新核對磁碟",
    "Check volume",
    "ドライブを確認",
    "볼륨 확인",
];
pub const READY_DISK: [&str; 5] = ["可用", "可用", "Available", "利用可能", "사용 가능"];
pub const REMOVE: [&str; 5] = ["移除共享", "移除共享", "Remove", "共有解除", "공유 해제"];
pub const CANCEL_REMOVE: [&str; 5] = ["取消", "取消", "Cancel", "キャンセル", "취소"];
pub const KEEP_FILES: [&str; 5] = [
    "仅移除共享配置，保留磁盘文件和 SSH 配对。",
    "只移除共享設定，保留磁碟檔案與 SSH 配對。",
    "Only the share settings will be removed. Files and SSH pairings stay intact.",
    "共有設定のみ削除します。ファイルと SSH のペアリングは残ります。",
    "공유 설정만 삭제됩니다. 파일과 SSH 페어링은 유지됩니다.",
];

pub const REFRESH: [&str; 5] = ["刷新", "重新整理", "Refresh", "更新", "새로 고침"];
pub const EMPTY: [&str; 5] = [
    "未检测到 USB 设备",
    "未偵測到 USB 裝置",
    "No USB devices found",
    "USB デバイスがありません",
    "USB 장치가 없습니다",
];
pub const NONE: [&str; 5] = [
    "还没有共享设备",
    "尚未共享裝置",
    "No shared devices yet",
    "共有中のデバイスはありません",
    "공유된 장치가 없습니다",
];
pub const RESCAN: [&str; 5] = [
    "重新扫描",
    "重新掃描",
    "Scan again",
    "再スキャン",
    "다시 검색",
];
pub const CHOOSE: [&str; 5] = [
    "选择本机设备",
    "選擇本機裝置",
    "Choose device",
    "デバイスを選択",
    "장치 선택",
];
pub const IPP: [&str; 5] = [
    "配置 IPP",
    "設定 IPP",
    "Set up IPP",
    "IPP を設定",
    "IPP 설정",
];
pub const USB: [&str; 5] = [
    "配置 USB/IP",
    "設定 USB/IP",
    "Set up USB/IP",
    "USB/IP を設定",
    "USB/IP 설정",
];
pub const OFF: [&str; 5] = ["未共享", "未共享", "Private", "非共有", "비공개"];
pub const PLUS: [&str; 5] = [
    "＋ 添加共享",
    "＋ 新增共享",
    "+ Add share",
    "＋ 共有を追加",
    "＋ 공유 추가",
];
pub const COPY: [&str; 5] = [
    "复制目录",
    "複製路徑",
    "Copy path",
    "パスをコピー",
    "경로 복사",
];
pub const COPIED: [&str; 5] = ["已复制", "已複製", "Copied", "コピーしました", "복사됨"];
pub const CONNECTING: [&str; 5] = [
    "正在连接…",
    "正在連線…",
    "Connecting…",
    "接続中…",
    "연결 중…",
];
pub const DAMAGED: [&str; 5] = [
    "无法读取，请移除后重新添加",
    "無法讀取，請移除後重新新增",
    "Cannot be read. Remove it and share again",
    "読み取れません。解除して追加してください",
    "읽을 수 없습니다. 해제한 후 다시 추가하세요",
];
pub const BADNAME: [&str; 5] = [
    "共享名称请使用 1 至 48 位小写英文字母、数字或短横线。",
    "名稱請使用 1 至 48 個小寫英文字母、數字或連字號。",
    "Use 1–48 lowercase letters, digits or hyphens.",
    "名前は半角英小文字、数字、ハイフンで 1～48 文字です。",
    "소문자, 숫자, 하이픈을 사용해 1~48자로 입력하세요.",
];
pub const BADPORT: [&str; 5] = [
    "请输入 1 到 65535 之间的端口。",
    "請輸入 1 到 65535 之間的連接埠。",
    "Enter a port from 1 to 65535.",
    "1～65535 のポートを入力してください。",
    "1~65535 범위의 포트를 입력하세요.",
];
pub const BADBUS: [&str; 5] = [
    "请填写 USB/IP 后端导出的总线 ID。",
    "請填入 USB/IP 匯出的匯流排 ID。",
    "Enter the bus ID exported by USB/IP.",
    "USB/IP のバス ID を入力してください。",
    "USB/IP에서 내보낸 버스 ID를 입력하세요.",
];
pub const PRINTER: [&str; 5] = [
    "打印服务",
    "列印服務",
    "Print service",
    "プリントサービス",
    "인쇄 서비스",
];
pub const ALIAS: [&str; 5] = ["SSH 别名", "SSH 別名", "SSH alias", "SSH 別名", "SSH 별칭"];
pub const LOCALPORT: [&str; 5] = [
    "本机端口",
    "本機連接埠",
    "Local port",
    "ローカルポート",
    "로컬 포트",
];
pub const NAME: [&str; 5] = ["共享名称", "共享名稱", "Share name", "共有名", "공유 이름"];
pub const PORT: [&str; 5] = [
    "服务端口",
    "服務連接埠",
    "Service port",
    "サービスポート",
    "서비스 포트",
];
pub const BUS: [&str; 5] = ["总线 ID", "匯流排 ID", "Bus ID", "バス ID", "버스 ID"];
pub const UHID: [&str; 5] = [
    "需要 UHID。用逗号分隔已配对的备用密钥别名，切换后重新验证。",
    "需有 UHID。用逗號分隔已配對的備用金鑰別名，切換後請重新驗證。",
    "Requires UHID. Separate paired key aliases with commas. Sign in again after switching.",
    "UHID が必要です。登録済みの別名をカンマで区切り、切替後は再認証してください。",
    "UHID가 필요합니다. 등록된 별칭을 쉼표로 구분하세요. 전환 후 다시 인증하세요.",
];
pub const LISTEN: [&str; 5] = [
    "按优先顺序填写同类设备的 SSH 别名，用逗号分隔。断线后新连接自动切换。",
    "依優先順序填入同類裝置的 SSH 別名，以逗號分隔。斷線後新連線會自動切換。",
    "List equivalent SSH aliases in priority order, separated by commas. New connections fail over automatically.",
    "同じ用途の SSH 別名を優先順にカンマで区切ります。切断後は次の接続で切り替わります。",
    "같은 용도의 SSH 별칭을 우선순위대로 쉼표로 구분하세요. 연결이 끊기면 새 연결이 자동 전환됩니다.",
];
pub const EXPORT: [&str; 5] = [
    "只共享指定总线 ID。请先在服务器的 USB/IP 后端导出设备。",
    "僅共享指定匯流排 ID。請先用 USB/IP 匯出裝置。",
    "Export the device with USB/IP first. Only this bus ID is shared.",
    "先に USB/IP で公開してください。指定のバス ID だけを共有します。",
    "먼저 USB/IP에서 장치를 내보내세요. 지정된 버스 ID만 공유합니다.",
];
pub const QUEUES: [&str; 5] = [
    "授权范围包含该端口下的全部队列和管理页面。请使用专用端口。",
    "請用專用連接埠。權限涵蓋此埠的所有佇列及管理頁面。",
    "Use a dedicated port. All queues and admin pages on it will be accessible.",
    "専用ポートを使用してください。すべてのキューと管理画面が共有されます。",
    "이 포트의 모든 대기열과 관리 페이지가 공유됩니다. 전용 포트를 사용하세요.",
];
pub const KEY: [&str; 5] = [
    "连接安全密钥",
    "連接安全金鑰",
    "Connect key",
    "キーを接続",
    "보안 키 연결",
];
pub const START: [&str; 5] = [
    "启动监听",
    "開始監聽",
    "Start listener",
    "待ち受け開始",
    "수신 시작",
];
pub const SAVE: [&str; 5] = [
    "保存共享",
    "儲存共享",
    "Save share",
    "共有を保存",
    "공유 저장",
];
pub const WAIT: [&str; 5] = [
    "正在检查设备…",
    "正在檢查裝置…",
    "Checking devices…",
    "デバイスを確認中…",
    "장치 확인 중…",
];
pub const STOP: [&str; 5] = ["停止", "停止", "Stop", "停止", "중지"];
pub const SELECT: [&str; 5] = [
    "选择设备",
    "選擇裝置",
    "Choose a device",
    "デバイスを選択",
    "장치 선택",
];
pub const SELECTTIP: [&str; 5] = [
    "在服务器上打开安全密钥的共享开关，或添加专用 IPP 和 USB/IP 服务。",
    "在伺服器共享安全金鑰，或新增專用 IPP 或 USB/IP 服務。",
    "On the server, share a security key or add a dedicated IPP or USB/IP service.",
    "サーバーでセキュリティキーを共有するか、専用の IPP または USB/IP サービスを追加します。",
    "서버에서 보안 키를 공유하거나 전용 IPP 또는 USB/IP 서비스를 추가하세요.",
];
pub const AUTHORIZE: [&str; 5] = [
    "授权客户端",
    "授權用戶端",
    "Authorize a client",
    "クライアントを許可",
    "클라이언트 승인",
];
pub const AUTHORTIP: [&str; 5] = [
    "为每台客户端配置独立的 SSH 公钥，用固定命令限制它能访问的共享名称。",
    "每台用戶端使用獨立的 SSH 公鑰，並用固定指令限制可存取的共享名稱。",
    "Use a separate SSH key per client. Restrict each key to a single share with a forced command.",
    "端末ごとに SSH 公開鍵を用意し、強制コマンドで共有先を 1 つに制限します。",
    "클라이언트마다 별도의 SSH 공개 키를 사용하고 강제 명령으로 공유 범위를 제한하세요.",
];
pub const CONNECT: [&str; 5] = ["建立连接", "建立連線", "Connect", "接続", "연결"];
pub const CONNECTTIP: [&str; 5] = [
    "核对服务器指纹，配置 SSH 别名。在远程连接中选择协议并填写本地端口。",
    "核對伺服器指紋並設定 SSH 別名。在遠端連線中選擇協定和本機連接埠。",
    "Verify the host fingerprint and configure an SSH alias. In Connections, choose the protocol and local port.",
    "サーバーの指紋を確認し、SSH 別名を設定します。リモート接続でプロトコルとポートを指定します。",
    "서버 지문을 확인하고 SSH 별칭을 설정하세요. 원격 연결에서 프로토콜과 로컬 포트를 선택하세요.",
];
pub const COPYGUIDE: [&str; 5] = [
    "复制配对文档链接",
    "複製配對文件連結",
    "Copy pairing guide link",
    "ガイドのリンクをコピー",
    "안내 링크 복사",
];
pub const EXISTS: [&str; 5] = [
    "名称已被使用，请换一个名称。",
    "此名稱已被使用，請更換。",
    "That name is in use. Choose another.",
    "この名前は使用済みです。別の名前を入力してください。",
    "이미 사용 중인 이름입니다. 다른 이름을 입력하세요.",
];
pub const ENDED: [&str; 5] = [
    "连接已结束。请检查端口占用、SSH 配置或 UHID 服务。",
    "連線已結束。請檢查連接埠、SSH 設定或 UHID 服務。",
    "Connection ended. Check the port, SSH settings and UHID service.",
    "接続終了。ポート、SSH 設定、UHID サービスを確認してください。",
    "연결이 종료되었습니다. 포트, SSH 설정 및 UHID 서비스를 확인하세요.",
];
pub const CHANGED: [&str; 5] = [
    "共享已更改，请刷新后重试",
    "共享已變更，請重新整理",
    "Share changed. Refresh and try again.",
    "共有が変更されました。更新してください。",
    "공유가 변경되었습니다. 새로 고침하세요.",
];
pub const BADALIAS: [&str; 5] = [
    "请填写 SSH 配置中的主机别名",
    "請填入 SSH 設定中的主機別名",
    "Enter a host alias from your SSH config.",
    "SSH 設定のホスト別名を入力してください。",
    "SSH 설정에 있는 호스트 별칭을 입력하세요.",
];
pub const LINUX: [&str; 5] = [
    "虚拟 FIDO 需要 Linux UHID",
    "虛擬 FIDO 需要 Linux UHID",
    "Virtual FIDO requires Linux UHID.",
    "仮想 FIDO には Linux UHID が必要です。",
    "가상 FIDO에는 Linux UHID가 필요합니다.",
];

pub const HARDWARE: [&str; 5] = [
    "无法读取 USB 设备。",
    "無法讀取 USB 裝置。",
    "USB inventory unavailable.",
    "USB デバイスを取得できません。",
    "USB 장치를 읽을 수 없습니다.",
];
#[test]
fn saves_choice() {
    let p = std::env::temp_dir().join(format!("ys-lang-{}", std::process::id()));
    std::fs::create_dir(&p).unwrap();
    for i in 0..5 {
        Lang(i).save(&p).unwrap();
        assert_eq!(Lang::load(&p).0, i);
    }
    std::fs::remove_file(p.join("language")).unwrap();
    std::fs::remove_dir(p).unwrap();
}
pub const APPEARANCE: [&str; 5] = ["外观", "外觀", "Appearance", "外観", "모양"];
pub const SOURCE: [&str; 5] = ["背景", "背景", "Background", "背景", "배경"];
pub const BUILTIN: [&str; 5] = ["内置光影", "內建光影", "Aurora", "オーロラ", "오로라"];
pub const DESKTOP: [&str; 5] = [
    "桌面背景",
    "桌面背景",
    "Desktop",
    "デスクトップ",
    "바탕 화면",
];
pub const MATERIAL: [&str; 5] = [
    "玻璃材质",
    "玻璃材質",
    "Glass finish",
    "ガラスの質感",
    "유리 재질",
];
pub const FROSTED: [&str; 5] = [
    "磨砂玻璃",
    "磨砂玻璃",
    "Frosted",
    "すりガラス",
    "불투명 유리",
];
pub const LIQUID: [&str; 5] = [
    "液态玻璃",
    "液態玻璃",
    "Liquid",
    "リキッドガラス",
    "리퀴드 글라스",
];
pub const FROSTNOTE: [&str; 5] = [
    "柔化背景，减弱反光和边缘折射。",
    "柔化背景，減少反光與邊緣折射。",
    "Soft diffusion with a matte edge and no moving highlights.",
    "背景をぼかし、反射や縁の屈折を抑えます。",
    "배경을 부드럽게 흐리고 가장자리 반사를 줄입니다.",
];
pub const LENSNOTE: [&str; 5] = [
    "移动指针，玻璃边缘的高光会随之变化。",
    "移動指標時，玻璃邊緣的光澤會跟著變化。",
    "Move the pointer along the glass to shift the highlights.",
    "ポインタに合わせてガラスの縁の輝きが変化します。",
    "포인터를 움직이면 유리 가장자리의 빛이 달라집니다.",
];
#[cfg(not(target_os = "linux"))]
pub const SYSNOTE: [&str; 5] = [
    "由系统模糊窗口后方的内容，不截取屏幕。",
    "由系統模糊視窗後方的內容，不擷取螢幕。",
    "The system softens what is behind this window. No screen capture.",
    "背後の内容はシステムがぼかします。画面の取り込みは行いません。",
    "시스템이 창 뒤를 흐리게 처리합니다. 화면을 캡처하지 않습니다.",
];
#[cfg(target_os = "linux")]
pub const WALLNOTE: [&str; 5] = [
    "使用 GNOME 当前壁纸文件，不读取其他窗口。",
    "使用 GNOME 目前的桌布檔，不讀取其他視窗。",
    "Uses the current GNOME wallpaper file. Other windows stay private.",
    "GNOME の壁紙ファイルだけを使用します。ほかの画面は読み取りません。",
    "GNOME 배경 파일만 사용하며 다른 창을 읽지 않습니다.",
];
pub const UNAVAILABLE: [&str; 5] = [
    "桌面背景不可用，已恢复内置背景。",
    "桌面背景無法使用，已還原內建背景。",
    "Desktop unavailable. Restored Aurora.",
    "デスクトップを利用できないため、オーロラに戻しました。",
    "바탕 화면을 사용할 수 없어 오로라로 복원했습니다.",
];
pub const STRENGTH: [&str; 5] = ["不透明度", "不透明度", "Opacity", "不透明度", "불투명도"];
pub const TITLE: [&str; 5] = [
    "PortRipple · USB 局域网共享",
    "PortRipple · USB 區域網路共享",
    "PortRipple · USB sharing over LAN",
    "PortRipple · LAN 内の USB 共有",
    "PortRipple · LAN USB 공유",
];
pub const CHECK: [&str; 5] = [
    "检查更新",
    "檢查更新",
    "Check for updates",
    "更新を確認",
    "업데이트 확인",
];
pub const CURRENT: [&str; 5] = [
    "已是最新版",
    "已是最新版",
    "Up to date",
    "最新です",
    "최신 버전입니다",
];
pub const UPDATE: [&str; 5] = [
    "下载并安装",
    "下載並安裝",
    "Download and install",
    "ダウンロードして更新",
    "다운로드 및 설치",
];
pub const FAILED: [&str; 5] = [
    "更新失败，点击重试",
    "更新失敗，按一下重試",
    "Update failed. Retry",
    "更新失敗・再試行",
    "업데이트 실패 · 재시도",
];
pub const REOPEN: [&str; 5] = [
    "重启应用以完成更新",
    "重新啟動應用程式以完成更新",
    "Restart to finish updating",
    "再起動して更新を完了",
    "앱을 다시 시작하세요",
];
pub const INSTALLER: [&str; 5] = [
    "请在安装器中继续",
    "請在安裝程式中繼續",
    "Continue in installer",
    "インストーラで続行",
    "설치 프로그램에서 계속",
];
pub const QUIT: [&str; 5] = ["退出应用", "結束應用程式", "Quit app", "終了", "종료"];
pub const CONNECTED: [&str; 5] = ["已连接", "已連線", "Connected", "接続中", "연결됨"];
pub const IDLE: [&str; 5] = ["等待连接", "等待連線", "Waiting", "待機中", "대기 중"];
pub const CLIENTS: [&str; 5] = [
    "已连接客户端",
    "已連線用戶端",
    "Connected clients",
    "接続クライアント",
    "연결된 클라이언트",
];
#[cfg(target_os = "linux")]
pub const OPEN: [&str; 5] = [
    "打开 PortRipple",
    "開啟 PortRipple",
    "Open PortRipple",
    "PortRipple を開く",
    "PortRipple 열기",
];
pub const NEW_LINK: [&str; 5] = [
    "+ 新建连接",
    "+ 新增連線",
    "+ New connection",
    "+ 新規接続",
    "+ 새 연결",
];
pub const BACK_LINK: [&str; 5] = [
    "返回列表",
    "返回列表",
    "Back to list",
    "一覧に戻る",
    "목록으로",
];
pub const NO_LINKS: [&str; 5] = [
    "暂无连接",
    "尚無連線",
    "No connections",
    "接続なし",
    "연결 없음",
];
pub const OFFLINE: [&str; 5] = ["已断开", "已中斷", "Disconnected", "切断済み", "연결 끊김"];
pub const REMOTE_KEYS: [&str; 5] = [
    "已连接的安全密钥",
    "已連線的安全金鑰",
    "Connected security keys",
    "接続中のセキュリティキー",
    "연결된 보안 키",
];
#[cfg(target_os = "linux")]
pub const LIVE: [&str; 5] = ["实时背景", "即時背景", "Live", "ライブ", "실시간"];
#[cfg(target_os = "linux")]
pub const LIVE_NOTE: [&str; 5] = [
    "通过 Blur my Shell 实时处理窗口后方的内容，仅应用于 PortRipple。",
    "透過 Blur my Shell 即時處理視窗後方的內容，僅套用於 PortRipple。",
    "Blur my Shell processes the background in real time for PortRipple only.",
    "Blur my Shell で PortRipple の背景だけをリアルタイムに処理します。",
    "Blur my Shell이 PortRipple 창 뒤의 배경만 실시간으로 처리합니다.",
];
#[cfg(target_os = "linux")]
pub const CLEAR_NOTE: [&str; 5] = [
    "仅透明。实时玻璃需要启用 Blur my Shell 且应用规则未被占用。",
    "僅透明。即時玻璃需要啟用 Blur my Shell 且應用程式規則未被占用。",
    "Transparency only. Live glass requires Blur my Shell with unused app rules.",
    "透明のみ。ライブ効果には Blur my Shell と未使用のアプリ設定が必要です。",
    "투명 효과만 적용됩니다. Blur my Shell과 비어 있는 앱 규칙이 필요합니다.",
];
