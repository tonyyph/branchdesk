//! The macOS menu bar. Standard items (Edit, Window, Quit) are native; every
//! Branch Desk item is sent to the WebView as `branchdesk://menu` with its id,
//! where one action list runs it (the same list the action palette shows).
//! The WebView decides whether an action is possible right now.

use tauri::menu::{Menu, MenuBuilder, MenuItemBuilder, SubmenuBuilder};
use tauri::{Emitter, Runtime};

pub const MENU_EVENT: &str = "branchdesk://menu";

/// (id, title, accelerator) of every Branch Desk menu item, in menu order.
pub const VIEW_ITEMS: &[(&str, &str, &str)] = &[
    ("view:compare", "Compare", "CmdOrCtrl+1"),
    ("view:runs", "Runs", "CmdOrCtrl+2"),
    ("view:notes", "Notes", "CmdOrCtrl+3"),
    ("view:git", "Git", "CmdOrCtrl+4"),
    ("view:review", "Review", "CmdOrCtrl+Shift+R"),
    ("view:live", "Live", "CmdOrCtrl+5"),
    ("view:http", "HTTP", "CmdOrCtrl+6"),
    ("view:db", "Databases", "CmdOrCtrl+7"),
    ("view:retest", "Retest", "CmdOrCtrl+8"),
    ("view:export", "Export", "CmdOrCtrl+9"),
];

/// Ids the WebView may receive; anything else from the menu is ignored.
pub fn is_app_item(id: &str) -> bool {
    VIEW_ITEMS.iter().any(|(i, _, _)| *i == id)
        || matches!(
            id,
            "new_investigation"
                | "open_settings"
                | "open_repository"
                | "import_run"
                | "export_markdown"
                | "find"
                | "palette"
                | "jump_first_difference"
                | "toggle_sidebar"
                | "zoom_in"
                | "zoom_out"
                | "zoom_reset"
                | "shortcuts"
                | "guide"
                | "export_diagnostics"
        )
}

pub fn build<R: Runtime, M: tauri::Manager<R>>(app: &M) -> tauri::Result<Menu<R>> {
    let item = |id: &str, title: &str, accel: Option<&str>| {
        let b = MenuItemBuilder::with_id(id, title);
        match accel {
            Some(a) => b.accelerator(a).build(app),
            None => b.build(app),
        }
    };
    let app_menu = SubmenuBuilder::new(app, "Branch Desk")
        .about(None)
        .separator()
        .item(&item(
            "open_settings",
            "Settings…",
            Some("CmdOrCtrl+Comma"),
        )?)
        .separator()
        .services()
        .separator()
        .hide()
        .hide_others()
        .show_all()
        .separator()
        .quit()
        .build()?;
    let file = SubmenuBuilder::new(app, "File")
        .item(&item(
            "new_investigation",
            "New Investigation",
            Some("CmdOrCtrl+N"),
        )?)
        .item(&item(
            "open_repository",
            "Open Repository…",
            Some("CmdOrCtrl+O"),
        )?)
        .separator()
        .item(&item(
            "import_run",
            "Import a Run File…",
            Some("CmdOrCtrl+Shift+O"),
        )?)
        .item(&item(
            "export_markdown",
            "Export as Markdown…",
            Some("CmdOrCtrl+Shift+E"),
        )?)
        .separator()
        .close_window()
        .build()?;
    let edit = SubmenuBuilder::new(app, "Edit")
        .undo()
        .redo()
        .separator()
        .cut()
        .copy()
        .paste()
        .select_all()
        .separator()
        .item(&item("find", "Find…", Some("CmdOrCtrl+F"))?)
        .build()?;
    let mut view = SubmenuBuilder::new(app, "View")
        .item(&item("palette", "Action Palette…", Some("CmdOrCtrl+K"))?)
        .separator();
    for (id, title, accel) in VIEW_ITEMS {
        view = view.item(&item(id, title, Some(accel))?);
    }
    let view = view
        .separator()
        .item(&item(
            "jump_first_difference",
            "Jump to First Difference",
            Some("CmdOrCtrl+J"),
        )?)
        .separator()
        .item(&item(
            "toggle_sidebar",
            "Toggle Sidebar",
            Some("CmdOrCtrl+Backslash"),
        )?)
        .separator()
        .item(&item("zoom_in", "Zoom In", Some("CmdOrCtrl+Equal"))?)
        .item(&item("zoom_out", "Zoom Out", Some("CmdOrCtrl+Minus"))?)
        .item(&item("zoom_reset", "Actual Size", Some("CmdOrCtrl+0"))?)
        .separator()
        .fullscreen()
        .build()?;
    let window = SubmenuBuilder::new(app, "Window")
        .minimize()
        .maximize()
        .separator()
        .close_window()
        .build()?;
    let help = SubmenuBuilder::new(app, "Help")
        .item(&item(
            "guide",
            "Branch Desk Guide",
            Some("CmdOrCtrl+Shift+Slash"),
        )?)
        .item(&item(
            "shortcuts",
            "Keyboard Shortcuts",
            Some("CmdOrCtrl+/"),
        )?)
        .separator()
        .item(&item("export_diagnostics", "Export Diagnostics…", None)?)
        .build()?;
    MenuBuilder::new(app)
        .items(&[&app_menu, &file, &edit, &view, &window, &help])
        .build()
}

pub fn on_event<R: Runtime>(app: &tauri::AppHandle<R>, id: &str) {
    if is_app_item(id) {
        let _ = app.emit(MENU_EVENT, id);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn view_items_cover_every_view_once_with_distinct_shortcuts() {
        let ids: Vec<&str> = VIEW_ITEMS.iter().map(|v| v.0).collect();
        assert_eq!(ids.len(), 10);
        let mut accels: Vec<&str> = VIEW_ITEMS.iter().map(|v| v.2).collect();
        accels.sort();
        accels.dedup();
        assert_eq!(accels.len(), 10);
        assert!(
            is_app_item("palette")
                && is_app_item("view:db")
                && is_app_item("guide")
                && !is_app_item("quit")
                && !is_app_item("view:nope")
        );
    }
}
