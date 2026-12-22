#[path = "../../src/profile.rs"]
mod profile;
// Separate from the SSH service and desktop window so neither owns the other.
use objc2::AnyThread;
use objc2::{
    DefinedClass, MainThreadOnly, define_class, msg_send, rc::Retained, runtime::NSObject, sel,
};
use objc2_app_kit::*;
use objc2_foundation::{MainThreadMarker, NSString};
use std::{path::PathBuf, process::Command};

define_class!(
    #[unsafe(super=NSObject)]
    #[thread_kind=MainThreadOnly]
    #[ivars=PathBuf]
    struct Launcher;
    impl Launcher {
        #[unsafe(method(quitConsole:))]
        fn quit_console(&self, _sender:&NSMenuItem){
            let id=NSString::from_str("io.github.medking82.PortRipple");
            let apps=NSRunningApplication::runningApplicationsWithBundleIdentifier(&id);for i in 0..apps.count(){let gui=apps.objectAtIndex(i);
                if gui.activationPolicy()==NSApplicationActivationPolicy::Regular {gui.terminate();}
            }
            NSApplication::sharedApplication(self.mtm()).terminate(None);
        }
        #[unsafe(method(openConsole:))]
        fn open_console(&self, _button: &NSMenuItem) {
            // Use Launch Services to raise an existing window on repeated clicks.
            match Command::new("/usr/bin/open").arg(self.ivars()).status() {
                Ok(status) if status.success() => (),
                result => eprintln!("PortRipple console: {result:?}"),
            }
        }
    }
);

/// The texts of the main program in the language it saved.
fn titles(code: &str) -> (&'static str, &'static str) {
    let texts = match code {
        "zh-Hans" => include_str!("../../src/desktop/lang/zh-Hans.txt"),
        "zh-Hant" => include_str!("../../src/desktop/lang/zh-Hant.txt"),
        "ja" => include_str!("../../src/desktop/lang/ja.txt"),
        "ko" => include_str!("../../src/desktop/lang/ko.txt"),
        "es" => include_str!("../../src/desktop/lang/es.txt"),
        "fr" => include_str!("../../src/desktop/lang/fr.txt"),
        "de" => include_str!("../../src/desktop/lang/de.txt"),
        "pt-BR" => include_str!("../../src/desktop/lang/pt-BR.txt"),
        "ru" => include_str!("../../src/desktop/lang/ru.txt"),
        "it" => include_str!("../../src/desktop/lang/it.txt"),
        "id" => include_str!("../../src/desktop/lang/id.txt"),
        "vi" => include_str!("../../src/desktop/lang/vi.txt"),
        "th" => include_str!("../../src/desktop/lang/th.txt"),
        "tr" => include_str!("../../src/desktop/lang/tr.txt"),
        "hi" => include_str!("../../src/desktop/lang/hi.txt"),
        _ => include_str!("../../src/desktop/lang/en.txt"),
    };
    let find = |key| {
        let mut lines = texts.lines().filter_map(|line| line.split_once(" = "));
        lines.find(|(k, _)| *k == key).map_or("PortRipple", |t| t.1)
    };
    (find("OPEN"), find("QUIT"))
}
fn main() {
    let path = PathBuf::from(std::env::args_os().nth(1).expect("PortRipple.app path"));
    assert!(path.is_absolute() && path.join("Contents/MacOS/portripple").is_file());
    let mt = MainThreadMarker::new().unwrap();
    let app = NSApplication::sharedApplication(mt);
    app.setActivationPolicy(NSApplicationActivationPolicy::Accessory);
    let item = NSStatusBar::systemStatusBar().statusItemWithLength(-1.);
    let button = item.button(mt).unwrap();
    let name = NSString::from_str("PortRipple");
    let data =
        objc2_foundation::NSData::with_bytes(include_bytes!("../../assets/PortRipple-mono.png"));
    let icon = NSImage::initWithData(NSImage::alloc(), &data).unwrap();
    icon.setSize(objc2_foundation::NSSize::new(20., 20.));
    icon.setTemplate(true);
    button.setImage(Some(&icon));
    button.setImagePosition(NSCellImagePosition::ImageOnly);
    button.setToolTip(Some(&name));
    let obj = Launcher::alloc(mt).set_ivars(path);
    // The target stays alive throughout the main run loop.
    unsafe {
        let launcher: Retained<Launcher> = msg_send![super(obj), init];
        let menu = NSMenu::new(mt);
        let code = profile::default_dir()
            .ok()
            .and_then(|dir| std::fs::read_to_string(dir.join("language")).ok())
            .unwrap_or_default();
        let (open, quit) = titles(code.trim());
        for (title, action) in [(open, sel!(openConsole:)), (quit, sel!(quitConsole:))] {
            let entry = NSMenuItem::new(mt);
            entry.setTitle(&NSString::from_str(title));
            entry.setTarget(Some(&launcher));
            entry.setAction(Some(action));
            menu.addItem(&entry);
        }
        item.setMenu(Some(&menu));
        app.run();
    }
}
