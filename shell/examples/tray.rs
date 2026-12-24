//! An app with a tray icon and a menu, for testing. Prints what gets clicked.

use ksni::{
    Icon, MenuItem, Tray,
    blocking::TrayMethods,
    menu::{CheckmarkItem, StandardItem, SubMenu},
};

struct Test {
    checked: bool,
}

fn item(label: &str) -> MenuItem<Test> {
    let name = label.to_owned();
    StandardItem {
        label: label.into(),
        activate: Box::new(move |_| println!("clicked {name}")),
        ..Default::default()
    }
    .into()
}

impl Tray for Test {
    fn id(&self) -> String {
        "tezzeret-test".into()
    }

    fn title(&self) -> String {
        "Test app".into()
    }

    fn icon_pixmap(&self) -> Vec<Icon> {
        // Orange, so it can be found in a screenshot.
        vec![Icon {
            width: 32,
            height: 32,
            data: [255, 255, 128, 0].repeat(32 * 32),
        }]
    }

    fn activate(&mut self, _: i32, _: i32) {
        println!("activated");
    }

    fn menu(&self) -> Vec<MenuItem<Self>> {
        vec![
            item("Open"),
            CheckmarkItem {
                label: "Checked".into(),
                checked: self.checked,
                activate: Box::new(|tray: &mut Self| {
                    tray.checked = !tray.checked;
                    println!("checked {}", tray.checked);
                }),
                ..Default::default()
            }
            .into(),
            SubMenu {
                label: "More".into(),
                submenu: vec![item("Deeper")],
                ..Default::default()
            }
            .into(),
            MenuItem::Separator,
            item("Quit"),
        ]
    }
}

fn main() {
    let _tray = Test { checked: true }.spawn().expect("no tray");
    loop {
        std::thread::park();
    }
}
