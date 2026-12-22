use super::*;
use crate::storage::{self, Listing};
pub const FILES: [&str; 5] = ["存储共享", "儲存共享", "Storage", "ストレージ", "저장소"];
const ROOT: [&str; 5] = ["共享目录", "共享目錄", "Folder", "フォルダー", "폴더"];
const PICK: [&str; 5] = ["选择目录", "選擇目錄", "Choose folder", "選択", "폴더 선택"];
pub(super) const RO: [&str; 5] = ["只读", "唯讀", "Read only", "読み取り専用", "읽기 전용"];
pub(super) const RW: [&str; 5] = ["读写", "讀寫", "Read & write", "読み書き", "읽기 및 쓰기"];
const SAVE: [&str; 5] = [
    "保存权限",
    "儲存權限",
    "Save access",
    "権限を保存",
    "권한 저장",
];
const CREATE: [&str; 5] = ["共享目录", "共享目錄", "Share folder", "共有する", "공유"];
const MOUNT: [&str; 5] = ["挂载", "掛載", "Mount", "マウント", "마운트"];
#[cfg(target_os = "macos")]
const UNMOUNT: [&str; 5] = ["取消挂载", "取消掛載", "Unmount", "解除", "해제"];
const OPEN: [&str; 5] = ["浏览", "瀏覽", "Browse", "開く", "열기"];
const UP: [&str; 5] = ["上一级", "上一層", "Up", "上へ", "상위 폴더"];
const GET: [&str; 5] = ["下载", "下載", "Download", "保存", "다운로드"];
const PUT: [&str; 5] = [
    "上传文件",
    "上傳檔案",
    "Upload file",
    "アップロード",
    "파일 업로드",
];
const OK: [&str; 5] = [
    "传输完成",
    "傳輸完成",
    "Transfer complete",
    "転送完了",
    "전송 완료",
];
const EMPTY: [&str; 5] = [
    "此目录为空",
    "此目錄為空",
    "This folder is empty",
    "フォルダーは空です",
    "폴더가 비어 있습니다",
];
const NOTE: [&str; 5] = [
    "仅共享所选目录。读写允许新建文件和文件夹，不能覆盖或删除。请为该共享单独配对 SSH 密钥。",
    "僅共享所選目錄。讀寫允許新增檔案和資料夾，不能覆寫或刪除。請為此共享單獨配對 SSH 金鑰。",
    "Only this folder is shared. Write access allows new files and folders. Existing files cannot be replaced or deleted. Pair a dedicated SSH key for this share.",
    "選択したフォルダーだけを共有します。書き込みは新規作成のみで、上書きや削除はできません。専用の SSH 鍵をペアリングしてください。",
    "선택한 폴더만 공유합니다. 쓰기 권한으로 새 파일과 폴더만 만들 수 있습니다. 전용 SSH 키를 페어링하세요.",
];
const HINT: [&str; 5] = [
    "输入存储共享专用的 SSH 别名。",
    "輸入儲存共享專用的 SSH 別名。",
    "Enter the SSH alias paired with the storage share.",
    "ストレージ共有用の SSH 別名を入力してください。",
    "저장소 공유용 SSH 별칭을 입력하세요.",
];
#[derive(Default)]
pub(super) struct Files {
    pub active: bool,
    pub edit: bool,
    pub rw: bool,
    pub name: String,
    pub root: String,
    host: String,
    profiles: Option<Vec<String>>,
    path: String,
    notice: String,
    list: Option<Listing>,
    pending: Option<Receiver<io::Result<(String, Listing, bool)>>>,
}
fn field(ui: &mut Ui, rect: Rect, value: &mut String, hint: &str) {
    ui.put(
        rect,
        TextEdit::singleline(value)
            .font(FontId::proportional(15.))
            .hint_text(hint)
            .desired_width(f32::INFINITY)
            .frame(
                Frame::new()
                    .fill(PAPER)
                    .stroke(Stroke::new(1., rgb(0xb7cbe0)))
                    .corner_radius(12)
                    .inner_margin(vec2(11., 9.)),
            ),
    );
}
fn size(bytes: u64) -> String {
    let mut value = bytes as f64;
    for unit in ["B", "KB", "MB", "GB"] {
        if value < 1000. {
            return if unit == "B" || value >= 100. {
                format!("{value:.0} {unit}")
            } else {
                format!("{value:.1} {unit}")
            };
        }
        value /= 1000.;
    }
    format!("{value:.1} TB")
}
/// Downloads to `local`. The save dialog has already asked before replacing a
/// file, so the old copy goes only once the new one is complete.
fn download(local: &Path, get: impl FnOnce(&Path) -> io::Result<()>) -> io::Result<()> {
    if !local.try_exists()? {
        return get(local);
    }
    let parent = local.parent().ok_or_else(crate::invalid)?;
    let temp = tempfile::Builder::new()
        .prefix(".portripple-")
        .tempdir_in(parent)?;
    let next = temp.path().join("data");
    get(&next)?;
    fs::rename(next, local)
}
#[test]
fn download_replaces_only_after_success() {
    let t = tempfile::tempdir().unwrap();
    let file = t.path().join("a.txt");
    let put =
        |text: &'static str| move |p: &Path| fs::File::create_new(p)?.write_all(text.as_bytes());
    use std::io::Write;
    download(&file, put("one")).unwrap();
    assert!(download(&file, |_| Err(crate::invalid())).is_err());
    assert_eq!(fs::read_to_string(&file).unwrap(), "one");
    download(&file, put("two")).unwrap();
    assert_eq!(fs::read_to_string(&file).unwrap(), "two");
    assert_eq!(fs::read_dir(t.path()).unwrap().count(), 1);
}
#[test]
fn readable_sizes() {
    for (n, s) in [
        (0, "0 B"),
        (999, "999 B"),
        (1500, "1.5 KB"),
        (4_700_000_000, "4.7 GB"),
    ] {
        assert_eq!(size(n), s);
    }
}
fn join(path: &str, name: &str) -> String {
    if path.is_empty() {
        name.to_owned()
    } else {
        format!("{path}/{name}")
    }
}
impl Files {
    #[cfg(feature = "visual-tests")]
    pub(super) fn demo(&mut self) {
        self.active = true;
        self.host = "archive".into();
        self.path = "photos/2026".into();
        self.list = Some(Listing {
            capacity: None,
            writable: true,
            entries: [("raw", 0), ("harbour.jpg", 4_812_330), ("notes.txt", 812)]
                .map(|(name, bytes)| storage::Entry {
                    name: name.into(),
                    folder: bytes == 0,
                    bytes,
                })
                .into(),
        });
    }
    fn start(
        &mut self,
        ctx: &Context,
        path: String,
        action: Option<(&'static str, String, PathBuf)>,
    ) {
        let (tx, rx) = mpsc::channel();
        self.pending = Some(rx);
        self.notice.clear();
        let host = self.host.trim().to_owned();
        let ctx = ctx.clone();
        std::thread::spawn(move || {
            let result = (|| {
                let changed = action
                    .as_ref()
                    .is_some_and(|a| !matches!(a.0, "mount" | "unmount"));
                if let Some((op, target, local)) = action {
                    if op == "mount" {
                        crate::mount::start(&host)?;
                    } else if op == "unmount" {
                        #[cfg(target_os = "macos")]
                        crate::mount::stop(&host)?;
                    } else if op == "get" {
                        download(&local, |to| {
                            storage::remote(&host, op, &target, to).map(|_| ())
                        })?;
                    } else {
                        storage::remote(&host, op, &target, &local)?;
                    }
                }
                let list = storage::remote(&host, "list", &path, Path::new(""))?
                    .ok_or_else(crate::invalid)?;
                Ok((path, list, changed))
            })();
            let _ = tx.send(result);
            ctx.request_repaint();
        });
    }
}
impl Console {
    pub(super) fn files_form(&mut self, ui: &mut Ui, a: Rect) {
        file_fonts(ui.ctx());
        let l = self.lang.0;
        let p = ui.painter().clone();
        let (x, y, w) = (a.left(), a.top() + 58., a.width());
        let f = &mut self.files;
        if self.page == Page::Add {
            label(&p, x, y + 18., lang::NAME[l], 15., INK);
            if f.edit {
                label(&p, x + 120., y + 18., &f.name, 16., INK)
            } else {
                field(ui, r(x + 120., y, w - 120., 38.), &mut f.name, "sandisk");
            }
            label(&p, x, y + 72., ROOT[l], 15., INK);
            if f.edit {
                label(&p.with_clip_rect(a), x + 120., y + 72., &f.root, 15., MUTED)
            } else {
                field(ui, r(x + 120., y + 53., w - 250., 38.), &mut f.root, "");
                if button(ui, r(a.right() - 122., y + 53., 122., 37.), PICK[l], false)
                    && let Some(path) = rfd::FileDialog::new().pick_folder()
                {
                    f.root = path.display().to_string();
                }
            }
            if let Some(n) = segmented(
                ui,
                r(x, y + 115., 316., 38.),
                &[RO[l], RW[l]],
                usize::from(f.rw),
            ) {
                f.rw = n == 1
            }
            p.galley(
                pos2(x, y + 174.),
                p.layout(NOTE[l].into(), FontId::proportional(14.), MUTED, w),
                MUTED,
            );
            if button(
                ui,
                r(x, y + 258., 170., 38.),
                if f.edit { SAVE[l] } else { CREATE[l] },
                true,
            ) {
                let mode = if f.rw { "rw" } else { "ro" };
                let result = if f.edit {
                    storage::access(&self.dir, &f.name, mode)
                } else {
                    storage::grant(&self.dir, f.name.trim(), mode, Path::new(&f.root))
                };
                match result {
                    Ok(()) => {
                        *f = Files::default();
                        self.navigate(Page::Shared)
                    }
                    Err(e) => self.error = e.to_string(),
                }
            }
            return;
        }
        if let Some(rx) = &f.pending {
            match rx.try_recv() {
                Ok(Ok((path, list, changed))) => {
                    f.path = path;
                    f.list = Some(list);
                    if changed {
                        f.notice = OK[l].into()
                    }
                }
                // The folder on screen is still valid after a failed step.
                Ok(Err(e)) => self.error = crate::printable(&e.to_string()),
                Err(mpsc::TryRecvError::Empty) => {
                    label(&p, x, y + 18., lang::CONNECTING[l], 16., MUTED);
                    return;
                }
                Err(_) => self.error = lang::ENDED[l].into(),
            }
            f.pending = None;
        }
        let old = f.host.clone();
        field(ui, r(x, y, w - 232., 38.), &mut f.host, lang::ALIAS[l]);
        if old != f.host {
            f.list = None;
            f.path.clear();
            f.notice.clear();
            self.error.clear()
        }
        if button(
            ui,
            r(a.right() - 125., y, 125., 37.),
            if f.list.is_some() {
                lang::REFRESH[l]
            } else {
                OPEN[l]
            },
            f.list.is_none(),
        ) {
            self.error.clear();
            f.start(ui.ctx(), f.path.clone(), None);
            return;
        }
        if button(ui, r(a.right() - 222., y, 89., 37.), MOUNT[l], false) {
            self.error.clear();
            f.start(
                ui.ctx(),
                f.path.clone(),
                Some(("mount", String::new(), PathBuf::new())),
            );
            return;
        }
        let Some(list) = &f.list else {
            label(&p, x, y + 76., HINT[l], 14., MUTED);
            let profiles = f.profiles.get_or_insert_with(|| {
                fs::read_to_string(self.dir.join("storage-hosts"))
                    .unwrap_or_default()
                    .lines()
                    .filter(|s| s.len() <= 48 && crate::alias(s).is_ok())
                    .take(4)
                    .map(str::to_owned)
                    .collect()
            });
            let mut selected = None;
            let mut mount = None;
            for (i, host) in profiles.iter().enumerate() {
                let top = y + 104. + i as f32 * 55.;
                glyph(&p, pos2(x + 24., top + 22.), Kind::Drive);
                label(
                    // Leave room for the buttons on the right of the row.
                    &p.with_clip_rect(r(
                        x + 58.,
                        top,
                        w - if cfg!(target_os = "macos") {
                            383.
                        } else {
                            286.
                        },
                        44.,
                    )),
                    x + 58.,
                    top + 22.,
                    host,
                    16.,
                    INK,
                );
                if ui
                    .push_id(("mount", host), |ui| {
                        button(ui, r(a.right() - 222., top + 4., 89., 36.), MOUNT[l], false)
                    })
                    .inner
                {
                    selected = Some(host.clone());
                    mount = Some("mount");
                }
                #[cfg(target_os = "macos")]
                if ui
                    .push_id(("unmount", host), |ui| {
                        button(
                            ui,
                            r(a.right() - 319., top + 4., 89., 36.),
                            UNMOUNT[l],
                            false,
                        )
                    })
                    .inner
                {
                    selected = Some(host.clone());
                    mount = Some("unmount");
                }
                if ui
                    .push_id(host, |ui| {
                        button(ui, r(a.right() - 125., top + 4., 125., 36.), OPEN[l], false)
                    })
                    .inner
                {
                    selected = Some(host.clone())
                }
            }
            if let Some(host) = selected {
                f.host = host;
                self.error.clear();
                f.start(
                    ui.ctx(),
                    String::new(),
                    mount.map(|op| (op, String::new(), PathBuf::new())),
                )
            }

            return;
        };
        let up = if f.path.is_empty() { 0. } else { 112. };
        if up > 0. && button(ui, r(x, y + 53., 100., 34.), UP[l], false) {
            f.start(
                ui.ctx(),
                f.path.rsplit_once('/').map_or("", |v| v.0).into(),
                None,
            );
            return;
        }
        label(
            &p.with_clip_rect(r(x + up, y + 52., w - up - 122., 37.)),
            x + up,
            y + 70.,
            &format!("/{}", f.path),
            14.,
            INK,
        );
        label(
            &p,
            a.right() - 103.,
            y + 70.,
            if list.writable { RW[l] } else { RO[l] },
            14.,
            BLUE,
        );
        let mut go = None;
        let rows = r(x, y + 99., w, a.bottom() - y - 154.);
        if list.entries.is_empty() {
            p.text(
                rows.center(),
                Align2::CENTER_CENTER,
                EMPTY[l],
                FontId::proportional(16.),
                MUTED,
            );
        }
        ui.scope_builder(UiBuilder::new().max_rect(rows), |ui| {
            ScrollArea::vertical()
                .id_salt(("files", &f.path))
                .auto_shrink([false, false])
                .show_rows(ui, 44., list.entries.len(), |ui, range| {
                    for i in range {
                        let e = &list.entries[i];
                        let (rect, response) =
                            ui.allocate_exact_size(vec2(ui.available_width(), 44.), Sense::click());
                        response.widget_info(|| WidgetInfo::labeled(Role::Button, true, &e.name));
                        let p = ui.painter();
                        if response.has_focus() {
                            p.rect_stroke(rect, 12, Stroke::new(2., BLUE), StrokeKind::Inside);
                        }
                        if response.hovered() {
                            p.rect_filled(rect, 12, Color32::from_white_alpha(168));
                        }
                        let cy = rect.center().y;
                        entry_glyph(p, pos2(x + 21., cy), e.folder);
                        label(
                            &p.with_clip_rect(
                                r(x, rect.top(), w - 214., 44.).intersect(p.clip_rect()),
                            ),
                            x + 42.,
                            cy,
                            &e.name,
                            15.,
                            INK,
                        );
                        if !e.folder {
                            label(p, rect.right() - 201., cy, &size(e.bytes), 13., MUTED);
                        }
                        label(
                            p,
                            rect.right() - 103.,
                            cy,
                            if e.folder { OPEN[l] } else { GET[l] },
                            14.,
                            BLUE,
                        );
                        if response.on_hover_cursor(CursorIcon::PointingHand).clicked() {
                            go = Some(i)
                        }
                    }
                });
        });
        if let Some(i) = go {
            let e = &list.entries[i];
            let target = join(&f.path, &e.name);
            if e.folder {
                f.start(ui.ctx(), target, None);
            } else if storage::safe_name(&e.name)
                && let Some(local) = rfd::FileDialog::new().set_file_name(&e.name).save_file()
            {
                f.start(ui.ctx(), f.path.clone(), Some(("get", target, local)))
            }
            return;
        }
        label(&p, x, a.bottom() - 17., &f.notice, 14., MUTED);
        if list.writable
            && button(
                ui,
                r(a.right() - 156., a.bottom() - 36., 156., 36.),
                PUT[l],
                true,
            )
            && let Some(local) = rfd::FileDialog::new().pick_file()
            && let Some(name) = local.file_name().and_then(|s| s.to_str())
        {
            f.start(
                ui.ctx(),
                f.path.clone(),
                Some(("put", join(&f.path, name), local)),
            )
        }
    }
}

// A subset covers the interface. User filenames need a broader, local fallback.
fn file_fonts(ctx: &Context) {
    use eframe::egui::epaint::text::{FontInsert, FontPriority, InsertFontFamily};
    if ctx.data_mut(|data| {
        let key = Id::unique("storage-fonts");
        let seen = data.get_temp::<bool>(key).is_some();
        data.insert_temp(key, true);
        seen
    }) {
        return;
    }
    let paths: &[(&str, u32)] = if cfg!(windows) {
        &[
            ("C:/Windows/Fonts/msyh.ttc", 0),
            ("C:/Windows/Fonts/malgun.ttf", 0),
        ]
    } else if cfg!(target_os = "macos") {
        &[
            ("/System/Library/Fonts/STHeiti Light.ttc", 0),
            ("/System/Library/Fonts/AppleSDGothicNeo.ttc", 0),
        ]
    } else {
        &[
            ("/usr/share/fonts/opentype/noto/NotoSansCJK-Regular.ttc", 2),
            (
                "/usr/share/fonts/truetype/droid/DroidSansFallbackFull.ttf",
                0,
            ),
        ]
    };
    for (name, index) in paths {
        if let Ok(bytes) = fs::read(name) {
            let mut data = FontData::from_owned(bytes);
            data.index = *index;
            ctx.add_font(FontInsert::new(
                name,
                data,
                vec![InsertFontFamily {
                    family: FontFamily::Proportional,
                    priority: FontPriority::Lowest,
                }],
            ));
            if cfg!(target_os = "linux") {
                break;
            }
        }
    }
}

#[cfg(target_os = "macos")]
pub(crate) fn volume_label(profile: &Path, host: &str, rw: bool) -> String {
    let l = Lang::load(profile).0;
    let access = if rw { RW[l] } else { RO[l] };
    format!("{host} ({access})")
}
