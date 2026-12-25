use super::*;
use crate::storage::{self, Job, Listing};
use std::sync::Arc;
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
    pending: Option<Receiver<io::Result<(String, Listing)>>>,
}
/// A download or an upload. It goes on while the user opens another folder.
pub(super) struct Transfer {
    put: bool,
    name: String,
    size: u64,
    host: String,
    folder: String,
    job: Arc<Job>,
    end: Receiver<io::Result<()>>,
}
impl Drop for Transfer {
    /// The app can end with it, so this waits until the thread has removed what
    /// is not complete.
    fn drop(&mut self) {
        self.job.stop();
        let _ = self.end.recv_timeout(Duration::from_secs(2));
    }
}
fn field(ui: &mut Ui, rect: Rect, value: &mut String, hint: &str) {
    ui.put(
        rect,
        TextEdit::singleline(value)
            .font(FontId::proportional(15.))
            .hint_text(RichText::new(hint).size(15.))
            .desired_width(f32::INFINITY)
            .frame(
                Frame::new()
                    .fill(PAPER)
                    .stroke(Stroke::new(1., FIELD))
                    .corner_radius(12)
                    .inner_margin(vec2(11., 6.)),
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
#[cfg(not(test))]
fn ask(dialog: impl FnOnce(rfd::FileDialog) -> Option<PathBuf>) -> Option<PathBuf> {
    dialog(rfd::FileDialog::new())
}
/// A dialog is a real window, which a test must not open. It answers here.
#[cfg(test)]
pub(super) static ANSWER: std::sync::Mutex<Option<PathBuf>> = std::sync::Mutex::new(None);
#[cfg(test)]
fn ask(_: impl FnOnce(rfd::FileDialog) -> Option<PathBuf>) -> Option<PathBuf> {
    ANSWER.lock().unwrap().take()
}
/// The later clicks of a double click can meet what has come in the same place.
fn clicked(response: &Response) -> bool {
    response.clicked() && !response.double_clicked() && !response.triple_clicked()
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
    pub(super) fn demo(&mut self, names: bool) {
        let entries: &[(&str, u64)] = if names {
            super::glyphs::NAMES
        } else {
            &[("raw", 0), ("harbour.jpg", 4_812_330), ("notes.txt", 812)]
        };
        self.active = true;
        self.host = "drop".into();
        self.path = "photos/2026".into();
        self.list = Some(Listing {
            capacity: None,
            writable: true,
            entries: entries
                .iter()
                .map(|&(name, bytes)| storage::Entry {
                    name: name.into(),
                    folder: bytes == 0,
                    bytes,
                    modified: None,
                })
                .collect(),
            ranges: true,
            unreadable: names as u32 * 2,
        });
    }
    pub(super) fn open(&mut self, ctx: &Context, host: &str) {
        self.host = host.into();
        self.start(ctx, String::new(), None);
    }
    fn start(&mut self, ctx: &Context, path: String, action: Option<&'static str>) {
        let (tx, rx) = mpsc::channel();
        self.pending = Some(rx);
        self.notice.clear();
        let host = self.host.trim().to_owned();
        let ctx = ctx.clone();
        let running = update::Running::start();
        std::thread::spawn(move || {
            let result = (|| {
                match action {
                    Some("mount") => crate::mount::start(&host)?,
                    #[cfg(target_os = "macos")]
                    Some(_) => crate::mount::stop(&host)?,
                    _ => {}
                }
                let list = storage::remote(&host, "list", &path, Path::new(""))?
                    .ok_or_else(crate::invalid)?;
                Ok((path, list))
            })();
            drop(running);
            let _ = tx.send(result);
            ctx.request_repaint();
        });
    }
    /// Moves a file between the folder on screen and this computer.
    fn transfer(
        &self,
        ctx: &Context,
        put: bool,
        name: &str,
        size: u64,
        local: PathBuf,
    ) -> Transfer {
        let (tx, end) = mpsc::channel();
        let job = Arc::new(Job::default());
        let transfer = Transfer {
            put,
            name: crate::printable(name),
            size,
            host: self.host.trim().to_owned(),
            folder: self.path.clone(),
            job: job.clone(),
            end,
        };
        let (host, path) = (transfer.host.clone(), join(&self.path, name));
        let ctx = ctx.clone();
        let running = update::Running::start();
        std::thread::spawn(move || {
            let result = if put {
                storage::upload(&host, &path, &local, &job, None)
            } else {
                download(&local, |to| storage::download(&host, &path, to, &job, None))
            };
            drop(running);
            let _ = tx.send(result);
            ctx.request_repaint();
        });
        transfer
    }
}
impl Console {
    /// Takes the result of a transfer on whatever page the user is.
    pub(super) fn transferred(&mut self, ctx: &Context) {
        let Some(t) = &self.transfer else { return };
        let result = match t.end.try_recv() {
            Err(mpsc::TryRecvError::Empty) => {
                ctx.request_repaint_after(Duration::from_millis(250));
                return;
            }
            result => result.unwrap_or_else(|_| Err(io::Error::other(""))),
        };
        let f = &mut self.files;
        f.notice.clear();
        match result {
            Ok(()) => {
                let here = f.host.trim() == t.host && f.path == t.folder;
                if t.put && here && f.list.is_some() && f.pending.is_none() {
                    f.start(ctx, t.folder.clone(), None);
                }
                f.notice = lang::FILES_OK[self.lang.0].into();
            }
            Err(_) if t.job.stopped() => {}
            Err(e) => self.error = format!("{}: {}", t.name, lang::error(&e, self.lang)),
        }
        self.transfer = None;
    }
    /// The line of a transfer. Its Stop is in the place of the upload button.
    pub(super) fn progress(&self, ui: &mut Ui, a: Rect) {
        let Some(t) = &self.transfer else { return };
        let l = self.lang.0;
        let p = ui.painter().clone();
        let (x, y, room) = (a.left(), a.bottom() - 21., a.width() - 160.);
        let (moved, stopped, lost) = (t.job.moved(), t.job.stopped(), t.job.lost());
        let (state, color) = if stopped {
            (lang::STOPPING[l].into(), MUTED)
        } else if lost.is_some() {
            (lang::RECONNECTING[l].into(), AMBER)
        } else {
            (format!("{} / {}", size(moved), size(t.size)), MUTED)
        };
        let words = p.layout_no_wrap(state.clone(), FontId::proportional(14.), color);
        let end = room - words.size().x;
        let op = if t.put {
            lang::FILES_PUT[l]
        } else {
            lang::FILES_GET[l]
        };
        let title = format!("{op}    {}", t.name);
        home::line(&p, x, y, &title, 14., end - 12., INK);
        p.galley(pos2(x + end, y - words.size().y / 2.), words, color);
        let bar = r(x, a.bottom() - 7., room, 4.);
        let part = (moved as f32 / t.size.max(1) as f32).min(1.);
        p.rect_filled(bar, 2, shade(30));
        p.rect_filled(bar.with_max_x(x + room * part), 2, BLUE);
        let line = r(x, a.bottom() - 32., room, 32.);
        let resp = ui.interact(line, ui.scope_id().with("transfer"), Sense::hover());
        resp.widget_info(|| {
            let state = format!("{title} {state}");
            WidgetInfo::labeled(Role::ProgressIndicator, true, state)
        });
        resp.on_hover_text(match lost {
            Some(reason) => format!("{title}\n{}", lang::reason(&reason, self.lang)),
            None => title,
        });
        let at = r(a.right() - 146., a.bottom() - 32., 146., 32.);
        if !stopped && button(ui, at, lang::STOP[l], false) {
            t.job.stop();
        }
    }
    pub(super) fn files_form(&mut self, ui: &mut Ui, a: Rect) {
        let l = self.lang.0;
        let busy = self.transfer.is_some();
        let p = ui.painter().clone();
        let (x, y, w) = (a.left(), a.top() + 48., a.width());
        let f = &mut self.files;
        if self.page == Page::Add {
            field_name(&p, pos2(x, y + 16.), lang::NAME[l], 112.);
            if f.edit {
                label(&p, x + 120., y + 16., &f.name, 16., INK)
            } else {
                field(ui, r(x + 120., y, w - 120., 32.), &mut f.name, "sandisk");
            }
            field_name(&p, pos2(x, y + 58.), lang::FILES_ROOT[l], 112.);
            if f.edit {
                label(&p.with_clip_rect(a), x + 120., y + 58., &f.root, 15., MUTED)
            } else {
                field(ui, r(x + 120., y + 42., w - 240., 32.), &mut f.root, "");
                if button(
                    ui,
                    r(a.right() - 112., y + 42., 112., 32.),
                    lang::FILES_PICK[l],
                    false,
                ) && let Some(path) = rfd::FileDialog::new().pick_folder()
                {
                    f.root = path.display().to_string();
                }
            }
            if let Some(n) = segmented(
                ui,
                r(x, y + 86., 292., 32.),
                &[lang::FILES_RO[l], lang::FILES_RW[l]],
                usize::from(f.rw),
            ) {
                f.rw = n == 1
            }
            let font = FontId::proportional(14.);
            let note = p.layout(lang::FILES_NOTE[l].into(), font, MUTED, w);
            let below = y + 130. + note.size().y + 14.;
            p.galley(pos2(x, y + 130.), note, MUTED);
            let name = f.name.trim().to_owned();
            if self.jobs.running(&name).is_some() {
                label(&p, x, below + 16., lang::CHECKING[l], 14., MUTED);
            } else if button(
                ui,
                r(x, below, 170., 32.),
                if f.edit {
                    lang::FILES_SAVE[l]
                } else {
                    lang::FILES_CREATE[l]
                },
                true,
            ) {
                let mode = if f.rw { "rw" } else { "ro" };
                let root = (!f.edit).then(|| PathBuf::from(&f.root));
                self.change(&name.clone(), true, move |dir| match root {
                    Some(root) => storage::grant(dir, &name, mode, &root),
                    None => storage::access(dir, &name, mode),
                });
            }
            return;
        }
        match f.pending.as_ref().map(Receiver::try_recv) {
            None => {}
            Some(Err(mpsc::TryRecvError::Empty)) if f.list.is_none() => {
                label(&p, x, y + 16., lang::CONNECTING[l], 16., MUTED);
                return;
            }
            // The folder on screen stays in sight until the next one is here.
            Some(Err(mpsc::TryRecvError::Empty)) => ui.disable(),
            Some(result) => {
                f.pending = None;
                match result.unwrap_or_else(|_| Err(io::Error::other(""))) {
                    Ok((path, list)) => (f.path, f.list) = (path, Some(list)),
                    // The folder on screen is still valid after a failed step.
                    Err(e) => self.error = lang::error(&e, self.lang),
                }
            }
        }
        let old = f.host.clone();
        field(ui, r(x, y, w - 212., 32.), &mut f.host, lang::ALIAS[l]);
        if old != f.host {
            f.list = None;
            f.path.clear();
            f.notice.clear();
            self.error.clear()
        }
        if button(
            ui,
            r(a.right() - 112., y, 112., 32.),
            if f.list.is_some() {
                lang::REFRESH[l]
            } else {
                lang::FILES_OPEN[l]
            },
            f.list.is_none(),
        ) {
            self.error.clear();
            f.start(ui.ctx(), f.path.clone(), None);
            return;
        }
        if button(
            ui,
            r(a.right() - 204., y, 84., 32.),
            lang::FILES_MOUNT[l],
            false,
        ) {
            self.error.clear();
            f.start(ui.ctx(), f.path.clone(), Some("mount"));
            return;
        }
        let Some(list) = &f.list else {
            label(&p, x, y + 56., lang::FILES_HINT[l], 14., MUTED);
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
                let top = y + 78. + i as f32 * 44.;
                glyph(&p, pos2(x + 20., top + 18.), Kind::Drive);
                label(
                    // Leave room for the buttons on the right of the row.
                    &p.with_clip_rect(r(
                        x + 48.,
                        top,
                        w - if cfg!(target_os = "macos") {
                            350.
                        } else {
                            260.
                        },
                        36.,
                    )),
                    x + 48.,
                    top + 18.,
                    host,
                    16.,
                    INK,
                );
                if ui
                    .push_id(("mount", host), |ui| {
                        button(
                            ui,
                            r(a.right() - 204., top + 3., 84., 30.),
                            lang::FILES_MOUNT[l],
                            false,
                        )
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
                            r(a.right() - 296., top + 3., 84., 30.),
                            lang::FILES_UNMOUNT[l],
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
                        button(
                            ui,
                            r(a.right() - 112., top + 3., 112., 30.),
                            lang::FILES_OPEN[l],
                            false,
                        )
                    })
                    .inner
                {
                    selected = Some(host.clone())
                }
            }
            if let Some(host) = selected {
                f.host = host;
                self.error.clear();
                f.start(ui.ctx(), String::new(), mount)
            }

            return;
        };
        let up = if f.path.is_empty() { 0. } else { 102. };
        if up > 0. && button(ui, r(x, y + 42., 92., 30.), lang::FILES_UP[l], false) {
            f.start(
                ui.ctx(),
                f.path.rsplit_once('/').map_or("", |v| v.0).into(),
                None,
            );
            return;
        }
        label(
            &p.with_clip_rect(r(x + up, y + 40., w - up - 122., 34.)),
            x + up,
            y + 57.,
            &format!("/{}", f.path),
            14.,
            INK,
        );
        let access = if list.writable {
            lang::FILES_RW[l]
        } else {
            lang::FILES_RO[l]
        };
        let access = p.layout_no_wrap(access.into(), FontId::proportional(14.), LINK);
        let area = access.size();
        let at = pos2(a.right() - area.x.max(103.), y + 57. - area.y / 2.);
        p.galley(at, access, LINK);
        let mut go = None;
        let rows = r(x, y + 80., w, a.bottom() - y - 120.);
        if list.entries.is_empty() {
            p.text(
                rows.center(),
                Align2::CENTER_CENTER,
                lang::FILES_EMPTY[l],
                FontId::proportional(16.),
                MUTED,
            );
        }
        ui.scope_builder(UiBuilder::new().max_rect(rows), |ui| {
            ScrollArea::vertical()
                .id_salt(("files", &f.path))
                .auto_shrink([false, false])
                .show_rows(ui, 36., list.entries.len(), |ui, range| {
                    for i in range {
                        let e = &list.entries[i];
                        // One transfer at a time.
                        let acts = e.folder || !busy;
                        let sense = if acts { Sense::click() } else { Sense::hover() };
                        let (rect, response) =
                            ui.allocate_exact_size(vec2(ui.available_width(), 36.), sense);
                        response.widget_info(|| WidgetInfo::labeled(Role::Button, acts, &e.name));
                        let p = ui.painter();
                        if response.has_focus() {
                            p.rect_stroke(rect, 12, Stroke::new(2., BLUE), StrokeKind::Inside);
                        }
                        if acts && response.hovered() {
                            p.rect_filled(rect, 12, Color32::from_white_alpha(168));
                        }
                        let cy = rect.center().y;
                        entry_glyph(p, pos2(x + 21., cy), e.folder);
                        label(
                            &p.with_clip_rect(
                                r(x, rect.top(), w - 214., 36.).intersect(p.clip_rect()),
                            ),
                            x + 42.,
                            cy,
                            &e.name,
                            15.,
                            INK,
                        );
                        if !e.folder {
                            label(p, rect.right() - 201., cy, &size(e.bytes), 14., MUTED);
                        }
                        if !acts {
                            continue;
                        }
                        label(
                            p,
                            rect.right() - 103.,
                            cy,
                            if e.folder {
                                lang::FILES_OPEN[l]
                            } else {
                                lang::FILES_GET[l]
                            },
                            14.,
                            LINK,
                        );
                        if clicked(&response.on_hover_cursor(CursorIcon::PointingHand)) {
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
                && let Some(local) = ask(|d| d.set_file_name(&e.name).save_file())
            {
                self.transfer = Some(f.transfer(ui.ctx(), false, &e.name, e.bytes, local));
            }
            return;
        }
        if busy {
            return;
        }
        if f.notice.is_empty() && list.unreadable > 0 {
            let text = lang::FILES_UNREADABLE[l].replace("{}", &list.unreadable.to_string());
            label(&p, x, a.bottom() - 16., &text, 14., rgb(0x9b4d05));
        } else {
            label(&p, x, a.bottom() - 16., &f.notice, 14., MUTED);
        }
        let at = r(a.right() - 146., a.bottom() - 32., 146., 32.);
        if list.writable
            && clicked(&press(ui, at, lang::FILES_PUT[l], true))
            && let Some(local) = ask(|d| d.pick_file())
            && let Some(name) = local.file_name().and_then(|s| s.to_str())
        {
            let bytes = local.metadata().map_or(0, |m| m.len());
            self.transfer = Some(f.transfer(ui.ctx(), true, name, bytes, local.clone()));
        }
    }
}

#[cfg(target_os = "macos")]
pub(crate) fn volume_label(profile: &Path, host: &str, rw: bool) -> String {
    let l = Lang::load(profile).0;
    let access = if rw {
        lang::FILES_RW[l]
    } else {
        lang::FILES_RO[l]
    };
    format!("{host} ({access})")
}
