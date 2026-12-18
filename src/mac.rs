//! Native server console. All AppKit objects stay on the main thread.
use crate::{invalid, shares};
use nusb::MaybeFuture;
use objc2::{
    DefinedClass, MainThreadOnly, define_class, msg_send, rc::Retained, runtime::NSObject, sel,
};
use objc2_app_kit::*;
use objc2_foundation::{MainThreadMarker, NSPoint, NSRect, NSSize, NSString};
use std::{
    cell::{Cell, RefCell},
    fs, io,
    os::unix::fs::DirBuilderExt,
    path::{Path, PathBuf},
};
type R<T> = Retained<T>;
fn s(t: &str) -> R<NSString> {
    NSString::from_str(t)
}
fn mt() -> MainThreadMarker {
    MainThreadMarker::new().unwrap()
}
fn rect(x: f64, y: f64, w: f64, h: f64) -> NSRect {
    NSRect::new(NSPoint::new(x, y), NSSize::new(w, h))
}
fn panel(p: &NSView, r: NSRect, c: &NSColor, radius: f64) -> R<NSView> {
    let v = NSView::initWithFrame(NSView::alloc(mt()), r);
    v.setWantsLayer(true);
    if let Some(l) = v.layer() {
        l.setCornerRadius(radius);
        l.setBackgroundColor(Some(&c.CGColor()))
    }
    p.addSubview(&v);
    v
}
fn text(p: &NSView, r: NSRect, t: &str, size: f64, weight: f64, c: &NSColor) {
    let v = NSTextField::labelWithString(&s(t), mt());
    v.setFont(Some(&NSFont::systemFontOfSize_weight(size, weight)));
    v.setTextColor(Some(c));
    v.setFrame(r);
    v.setToolTip(Some(&s(t)));
    v.setLineBreakMode(NSLineBreakMode::ByTruncatingTail);
    p.addSubview(&v);
}
fn icon(p: &NSView, r: NSRect, n: &str, c: &NSColor) {
    let v = NSImageView::initWithFrame(NSImageView::alloc(mt()), r);
    let image = NSImage::imageWithSystemSymbolName_accessibilityDescription(&s(n), None);
    v.setImage(image.as_deref());
    v.setImageScaling(NSImageScaling::ScaleProportionallyUpOrDown);
    v.setContentTintColor(Some(c));
    p.addSubview(&v);
}
struct Row {
    title: String,
    detail: String,
    symbol: &'static str,
    name: String,
    spec: Vec<String>,
    shared: bool,
}
struct State {
    win: R<NSWindow>,
    dir: PathBuf,
    tab: Cell<isize>,
    page: Cell<usize>,
    rows: RefCell<Vec<Row>>,
}
define_class!(
 #[unsafe(super=NSObject)]
 #[thread_kind=MainThreadOnly]
 #[ivars=State]
 struct Controller;
 impl Controller{
 #[unsafe(method(press:))]
 fn press(&self,sender:&NSControl){
 let tag=sender.tag();
 if let Err(e)=self.change(tag){self.notice("操作未完成",&e.to_string());}
 self.render();
 }
 #[unsafe(method(windowWillClose:))]
 fn close(&self,_note:&NSObject){NSApplication::sharedApplication(mt()).terminate(None);}
 }
);
impl Controller {
    fn notice(&self, title: &str, body: &str) {
        let a = NSAlert::new(mt());
        a.setMessageText(&s(title));
        a.setInformativeText(&s(body));
        a.addButtonWithTitle(&s("好"));
        a.runModal();
    }
    fn button(&self, p: &NSView, r: NSRect, t: &str, tag: isize) -> R<NSButton> {
        let b = unsafe {
            NSButton::buttonWithTitle_target_action(&s(t), Some(self), Some(sel!(press:)), mt())
        };
        b.setTag(tag);
        b.setFrame(r);
        p.addSubview(&b);
        b
    }
    fn add(&self, usb: bool) -> io::Result<()> {
        let a = NSAlert::new(mt());
        a.setMessageText(&s(if usb {
            "共享 USB/IP 设备"
        } else {
            "共享打印服务"
        }));
        a.setInformativeText(&s(if usb {
            "输入本机 USB/IP 服务端口和总线 ID，用空格分隔。只允许已导出的设备。"
        } else {
            "输入本机专用 IPP 服务的端口。客户端可访问这个端口下的所有队列和管理页面。"
        }));
        let field = NSTextField::initWithFrame(NSTextField::alloc(mt()), rect(0., 0., 315., 26.));
        field.setPlaceholderString(Some(&s(if usb { "3240 1-2" } else { "8631" })));
        a.setAccessoryView(Some(&field));
        a.addButtonWithTitle(&s("添加共享"));
        a.addButtonWithTitle(&s("取消"));
        if a.runModal() != 1000 {
            return Ok(());
        }
        let input = field.stringValue().to_string();
        let parts = input.split_whitespace().collect::<Vec<_>>();
        let dir = &self.ivars().dir;
        match (usb, parts.as_slice()) {
            (false, [port]) => shares::add(dir, &format!("printer-{port}"), &["ipp", port])?,
            (true, [port, bus]) => shares::add(
                dir,
                &format!("usb-{port}-{}", bus.replace('.', "-")),
                &["usbip", port, bus],
            )?,
            _ => return Err(io::Error::other("请按示例填写端口和设备信息。")),
        }
        self.ivars().tab.set(1);
        self.ivars().page.set(0);
        Ok(())
    }
    fn change(&self, tag: isize) -> io::Result<()> {
        let st = self.ivars();
        match tag {
            0..=2 => {
                st.tab.set(tag);
                st.page.set(0)
            }
            3 => {}
            4 => st.page.set(st.page.get().saturating_sub(1)),
            5 => st.page.set(st.page.get() + 1),
            6 | 7 => return self.add(tag == 7),
            8 => {
                let p = st.dir.to_string_lossy();
                let a = NSAlert::new(mt());
                a.setMessageText(&s("共享目录"));
                a.setInformativeText(&s(&p));
                a.runModal();
            }
            9 => {
                std::process::Command::new("/usr/bin/open")
                    .arg("https://github.com/medking82/PortRipple#pairing")
                    .status()?;
            }
            10.. => {
                let rows = st.rows.borrow();
                let row = rows.get((tag - 10) as usize).ok_or_else(invalid)?;
                if row.shared {
                    shares::remove(&st.dir, &row.name)?
                } else if !row.spec.is_empty() {
                    shares::add(
                        &st.dir,
                        &row.name,
                        &row.spec.iter().map(String::as_str).collect::<Vec<_>>(),
                    )?
                }
            }
            _ => return Err(invalid()),
        }
        Ok(())
    }
    fn scan(&self) -> io::Result<Vec<Row>> {
        let st = self.ivars();
        let mut grants = vec![];
        for e in fs::read_dir(&st.dir)? {
            let file = e?;
            let fname = file.file_name();
            if let Some(name) = fname
                .to_str()
                .and_then(|x| x.strip_prefix("share-"))
                .and_then(|x| x.strip_suffix(".conf"))
            {
                let content = fs::read_to_string(file.path())?;
                let parts = content.split_whitespace().collect::<Vec<_>>();
                let (sym, kind) = match parts.first().copied() {
                    Some("ipp") => ("printer.fill", "打印服务"),
                    Some("usbip") => ("cable.connector", "USB/IP"),
                    Some("fido") => ("key.fill", "安全密钥"),
                    _ => continue,
                };
                grants.push(Row {
                    title: name.to_string(),
                    detail: format!(
                        "{}   ·   {}",
                        kind,
                        parts
                            .iter()
                            .skip(1)
                            .take(2)
                            .copied()
                            .collect::<Vec<_>>()
                            .join("  ")
                    ),
                    symbol: sym,
                    name: name.to_string(),
                    spec: parts.into_iter().map(String::from).collect(),
                    shared: true,
                });
            }
        }
        grants.sort_by(|a, b| a.name.cmp(&b.name));
        if st.tab.get() != 0 {
            return Ok(grants);
        }
        let api = hidapi::HidApi::new().map_err(io::Error::other)?;
        let mut rows = vec![];
        for d in nusb::list_devices().wait().map_err(io::Error::other)? {
            if d.class() == 9 {
                continue;
            }
            let v = d.vendor_id();
            let p = d.product_id();
            let title = d.product_string().unwrap_or("USB Device").to_string();
            let lower = title.to_lowercase();
            let key = api.device_list().any(|i| {
                i.vendor_id() == v
                    && i.product_id() == p
                    && i.usage_page() == 0xf1d0
                    && i.usage() == 1
            });
            let hid_protocol = |proto| {
                d.interfaces()
                    .any(|i| i.class() == 3 && i.protocol() == proto)
            };
            let symbol = if key {
                "key.fill"
            } else if lower.contains("ups") {
                "bolt.fill"
            } else if lower.contains("mouse") || (hid_protocol(2) && !hid_protocol(1)) {
                "computermouse.fill"
            } else if lower.contains("keyboard") || hid_protocol(1) {
                "keyboard.fill"
            } else if lower.contains("disk") || lower.contains("storage") {
                "externaldrive.fill"
            } else {
                "cable.connector"
            };
            let spec = if key {
                vec!["fido".to_string(), format!("{v:04x}"), format!("{p:04x}")]
            } else {
                vec![]
            };
            let found = grants.iter().find(|g| g.spec == spec);
            let name = found.map_or_else(|| format!("key-{v:04x}-{p:04x}"), |g| g.name.clone());
            let detail = format!(
                "{}   ·   {v:04X}:{p:04X}",
                if key { "FIDO2" } else { "USB" }
            );
            rows.push(Row {
                title,
                detail,
                symbol,
                name,
                spec,
                shared: found.is_some(),
            });
        }
        rows.sort_by_key(|r| (r.spec.is_empty(), r.title.clone()));
        Ok(rows)
    }
    fn render(&self) {
        let st = self.ivars();
        let tab = st.tab.get();
        let root = NSView::initWithFrame(NSView::alloc(mt()), rect(0., 0., 820., 550.));
        st.win.setContentView(Some(&root));
        let fg = NSColor::labelColor();
        let sub = NSColor::secondaryLabelColor();
        let blue = NSColor::systemBlueColor();
        let side = NSView::initWithFrame(NSView::alloc(mt()), rect(0., 0., 202., 498.));
        if objc2::runtime::AnyClass::get(c"NSGlassEffectView").is_some() {
            let glass = NSGlassEffectView::initWithFrame(
                NSGlassEffectView::alloc(mt()),
                rect(12., 12., 202., 498.),
            );
            glass.setCornerRadius(25.);
            unsafe {
                let supported: bool =
                    msg_send![&*glass, respondsToSelector:sel!(setEffectIsInteractive:)];
                if supported {
                    let _: () = msg_send![&*glass, setEffectIsInteractive:true];
                }
            }
            glass.setContentView(Some(&side));
            root.addSubview(&glass);
        } else {
            side.setFrameOrigin(NSPoint::new(12., 12.));
            root.addSubview(&side)
        }
        let mark = panel(&side, rect(18., 424., 38., 38.), &blue, 12.);
        icon(
            &mark,
            rect(7., 7., 24., 24.),
            "point.3.connected.trianglepath.dotted",
            &NSColor::whiteColor(),
        );
        text(
            &side,
            rect(66., 430., 132., 26.),
            "PortRipple",
            18.,
            0.42,
            &fg,
        );
        text(&side, rect(22., 389., 155., 20.), "服务器", 12., 0.27, &sub);
        for (i, (name, sym, y)) in [
            ("本机设备", "macmini", 345.),
            ("已共享", "square.and.arrow.up", 302.),
            ("配对指南", "laptopcomputer", 192.),
        ]
        .iter()
        .enumerate()
        {
            let selected = i as isize == tab;
            if selected {
                panel(&side, rect(10., *y, 182., 38.), &blue, 13.);
            }
            let white = NSColor::whiteColor();
            icon(
                &side,
                rect(22., y + 10., 19., 19.),
                sym,
                if selected { &white } else { &blue },
            );
            text(
                &side,
                rect(51., y + 7., 134., 23.),
                name,
                14.,
                0.22,
                if selected { &white } else { &fg },
            );
            let b = self.button(&side, rect(10., *y, 182., 38.), name, i as isize);
            b.setTransparent(true);
            b.setBordered(false);
        }
        text(&side, rect(22., 235., 155., 20.), "连接", 12., 0.27, &sub);
        let info = self.button(&side, rect(14., 15., 172., 32.), "共享目录…", 8);
        info.setBordered(false);
        text(
            &root,
            rect(242., 478., 380., 40.),
            ["本机设备", "已共享", "配对指南"][tab as usize],
            26.,
            0.44,
            &fg,
        );
        let refresh = self.button(&root, rect(740., 481., 48., 34.), "刷新", 3);
        refresh.setImage(
            NSImage::imageWithSystemSymbolName_accessibilityDescription(
                &s("arrow.clockwise"),
                Some(&s("刷新")),
            )
            .as_deref(),
        );
        refresh.setImagePosition(NSCellImagePosition::ImageOnly);
        if tab == 2 {
            text(
                &root,
                rect(242., 436., 543., 28.),
                "每台客户端使用独立的 SSH 密钥。",
                15.,
                0.,
                &sub,
            );
            for (i, (title, body)) in [
                (
                    "1    授权设备",
                    "在服务器的 authorized_keys 中将客户端公钥限定到一个共享名称。",
                ),
                (
                    "2    配置客户端",
                    "核对服务器指纹，为这台设备配置 SSH 别名，例如 lab-key。",
                ),
                ("3    连接设备", "Ubuntu 安全密钥    yubiswitch key lab-key"),
                ("打印机或 USB/IP", "yubiswitch client lab-printer 18631"),
            ]
            .iter()
            .enumerate()
            {
                let y = 368. - i as f64 * 82.;
                text(&root, rect(242., y, 530., 25.), title, 16., 0.35, &fg);
                text(&root, rect(242., y - 26., 545., 23.), body, 13., 0., &sub);
            }
            self.button(&root, rect(240., 33., 165., 34.), "查看配对文档 ↗", 9);

            return;
        }
        let rows = match self.scan() {
            Ok(v) => v,
            Err(e) => {
                text(
                    &root,
                    rect(242., 400., 540., 32.),
                    &e.to_string(),
                    14.,
                    0.,
                    &sub,
                );
                return;
            }
        };
        let page = st.page.get().min(rows.len().saturating_sub(1) / 5);
        st.page.set(page);
        let desc = if tab == 0 {
            format!(
                "检测到 {} 台设备。开启共享后，已配对的客户端即可连接。",
                rows.len()
            )
        } else {
            format!(
                "共 {} 项共享。关闭后不再接受新连接，已有会话将继续。",
                rows.len()
            )
        };
        text(&root, rect(242., 450., 545., 24.), &desc, 14., 0., &sub);
        if rows.is_empty() {
            icon(
                &root,
                rect(490., 270., 54., 54.),
                "square.and.arrow.up",
                &sub,
            );
            text(
                &root,
                rect(451., 222., 200., 28.),
                if tab == 0 {
                    "未找到 USB 设备"
                } else {
                    "还没有共享设备"
                },
                17.,
                0.25,
                &fg,
            );
        }
        for (i, row) in rows.iter().enumerate().skip(page * 5).take(5) {
            let y = 376. - (i % 5) as f64 * 70.;
            if i % 5 > 0 {
                panel(
                    &root,
                    rect(298., y + 64., 486., 1.),
                    &NSColor::separatorColor(),
                    0.,
                );
            }
            let tint = match row.symbol {
                "key.fill" => NSColor::systemBlueColor(),
                "bolt.fill" => NSColor::systemOrangeColor(),
                "externaldrive.fill" => NSColor::systemIndigoColor(),
                "keyboard.fill" => NSColor::systemPurpleColor(),
                _ => NSColor::systemTealColor(),
            };
            let tile = panel(&root, rect(242., y + 9., 42., 42.), &tint, 12.);
            icon(
                &tile,
                rect(10., 10., 22., 22.),
                row.symbol,
                &NSColor::whiteColor(),
            );
            text(
                &root,
                rect(298., y + 29., 365., 23.),
                &row.title,
                15.,
                0.3,
                &fg,
            );
            text(
                &root,
                rect(298., y + 8., 365., 19.),
                &row.detail,
                12.,
                0.,
                &sub,
            );
            if !row.spec.is_empty() {
                let status = if row.shared { "已共享" } else { "未共享" };
                let color = if row.shared {
                    NSColor::systemGreenColor()
                } else {
                    NSColor::secondaryLabelColor()
                };
                text(
                    &root,
                    rect(677., y + 18., 58., 22.),
                    status,
                    13.,
                    0.18,
                    &color,
                );
                let sw =
                    NSSwitch::initWithFrame(NSSwitch::alloc(mt()), rect(736., y + 17., 49., 27.));
                sw.setState(row.shared as isize);
                sw.setTag(i as isize + 10);
                unsafe {
                    sw.setTarget(Some(self));
                    sw.setAction(Some(sel!(press:)));
                }
                sw.setToolTip(Some(&s(&format!("共享名称：{}", row.name))));
                root.addSubview(&sw);
            } else {
                text(
                    &root,
                    rect(684., y + 18., 110., 22.),
                    "需 USB/IP",
                    13.,
                    0.,
                    &sub,
                );
            }
        }
        self.button(&root, rect(237., 28., 123., 35.), "＋ 打印服务", 6);
        self.button(&root, rect(365., 28., 120., 35.), "＋ USB/IP", 7);
        if rows.len() > 5 {
            let prev = self.button(&root, rect(641., 29., 43., 33.), "‹", 4);
            prev.setEnabled(page > 0);
            text(
                &root,
                rect(699., 34., 54., 22.),
                &format!("{} / {}", page + 1, rows.len().div_ceil(5)),
                13.,
                0.,
                &sub,
            );
            let next = self.button(&root, rect(742., 29., 43., 33.), "›", 5);
            next.setEnabled((page + 1) * 5 < rows.len());
        }
        st.rows.replace(rows);
    }
}
pub fn run(dir: Option<&Path>) -> io::Result<()> {
    let dir = match dir {
        Some(p) => p.to_path_buf(),
        None => PathBuf::from(std::env::var_os("HOME").ok_or_else(invalid)?).join(".yubiswitch"),
    };
    if !dir.is_absolute() {
        return Err(invalid());
    }
    fs::DirBuilder::new()
        .recursive(true)
        .mode(0o700)
        .create(&dir)?;
    let app = NSApplication::sharedApplication(mt());
    app.setActivationPolicy(NSApplicationActivationPolicy::Regular);
    let bar = NSMenu::new(mt());
    for (title, items) in [
        (
            "PortRipple",
            vec![("退出 PortRipple", sel!(terminate:), "q")],
        ),
        (
            "编辑",
            vec![
                ("全选", sel!(selectAll:), "a"),
                ("剪切", sel!(cut:), "x"),
                ("复制", sel!(copy:), "c"),
                ("粘贴", sel!(paste:), "v"),
            ],
        ),
        ("窗口", vec![("关闭", sel!(performClose:), "w")]),
    ] {
        let top = NSMenuItem::new(mt());
        let menu = NSMenu::initWithTitle(NSMenu::alloc(mt()), &s(title));
        for (label, action, key) in items {
            unsafe {
                menu.addItemWithTitle_action_keyEquivalent(&s(label), Some(action), &s(key));
            }
        }
        top.setSubmenu(Some(&menu));
        bar.addItem(&top);
    }
    app.setMainMenu(Some(&bar));
    let win = unsafe {
        NSWindow::initWithContentRect_styleMask_backing_defer(
            NSWindow::alloc(mt()),
            rect(0., 0., 820., 550.),
            NSWindowStyleMask::Titled
                | NSWindowStyleMask::Closable
                | NSWindowStyleMask::Miniaturizable
                | NSWindowStyleMask::FullSizeContentView,
            NSBackingStoreType::Buffered,
            false,
        )
    };
    win.setTitle(&s("PortRipple · USB 局域网共享"));
    win.setTitleVisibility(NSWindowTitleVisibility::Hidden);
    win.setTitlebarAppearsTransparent(true);
    win.setMovableByWindowBackground(false);
    let obj = Controller::alloc(mt()).set_ivars(State {
        win: win.clone(),
        dir,
        tab: Cell::new(0),
        page: Cell::new(0),
        rows: RefCell::default(),
    });
    unsafe {
        let controller: R<Controller> = msg_send![super(obj), init];
        win.setReleasedWhenClosed(false);
        let _: () = msg_send![&*win,setDelegate:&*controller];
        controller.render();
        win.center();
        win.makeKeyAndOrderFront(None);
        app.activate();
        #[cfg(debug_assertions)]
        eprintln!("window {}", win.windowNumber());
        app.run();
    }
    Ok(())
}
