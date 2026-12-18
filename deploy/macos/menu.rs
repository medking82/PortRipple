//! Separate from the SSH service and desktop window so neither owns the other.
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
        #[unsafe(method(openConsole:))]
        fn open_console(&self, _button: &NSStatusBarButton) {
            // Use Launch Services to raise an existing window on repeated clicks.
            match Command::new("/usr/bin/open").arg(self.ivars()).status() {
                Ok(status) if status.success() => (),
                result => eprintln!("PortRipple console: {result:?}"),
            }
        }
    }
);

fn main() {
    let path = PathBuf::from(std::env::args_os().nth(1).expect("PortRipple.app path"));
    assert!(path.is_absolute() && path.join("Contents/MacOS/yubiswitch").is_file());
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
    button.setTitle(&name);
    button.setToolTip(Some(&name));
    let obj = Launcher::alloc(mt).set_ivars(path);
    // The target stays alive throughout the main run loop.
    unsafe {
        let launcher: Retained<Launcher> = msg_send![super(obj), init];
        button.setTarget(Some(&launcher));
        button.setAction(Some(sel!(openConsole:)));
        app.run();
    }
}
