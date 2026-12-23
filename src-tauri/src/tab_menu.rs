use tauri::{
    menu::{Menu, MenuItem, MenuItemKind},
    AppHandle, Emitter, Wry,
};

// macOS 的默认 File 和 Window 菜单都绑定了 ⌘W。保留原生编辑和系统菜单。
pub fn build(app: &AppHandle<Wry>) -> tauri::Result<Menu<Wry>> {
    let menu = Menu::default(app)?;
    for item in menu.items()? {
        let MenuItemKind::Submenu(sub) = item else {
            continue;
        };
        let name = sub.text()?;
        if !matches!(name.as_str(), "Window" | "File") {
            continue;
        }
        for child in sub.items()? {
            if let MenuItemKind::Predefined(item) = child {
                if matches!(
                    item.text()?.replace('&', "").as_str(),
                    "Close" | "Close Window"
                ) {
                    sub.remove(&item)?;
                }
            }
        }
        if name == "File" {
            for (id, label, key) in [
                ("tab-current", "关闭当前标签", "Cmd+W"),
                ("tab-all", "关闭全部标签", "Cmd+Shift+W"),
                ("tab-restore", "重新打开关闭的标签", "Cmd+Shift+T"),
            ] {
                sub.append(&MenuItem::with_id(app, id, label, true, Some(key))?)?;
            }
        }
    }
    Ok(menu)
}
pub fn handle(app: &AppHandle<Wry>, event: tauri::menu::MenuEvent) {
    if let Some(action) = event.id().as_ref().strip_prefix("tab-") {
        let _ = app.emit("tab-action", action);
    }
}
