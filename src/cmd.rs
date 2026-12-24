//! Everything that can be done, with its name, icon and keys. The menus, the
//! keyboard and the palette all use this list.

use cosmic::iced::keyboard::key::Named;
use cosmic::iced::keyboard::{Key, Modifiers};
use stowfold_core::entry::SortBy;
use stowfold_core::tr;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Cmd {
    Open,
    OpenTab,
    OpenOther,
    OpenWith,
    Run,
    Back,
    Forward,
    Up,
    Home,
    Reload,
    Palette,
    Path,
    Find,
    Filter,
    NewFolder,
    NewFile,
    Gather,
    Rename,
    Cut,
    Copy,
    Paste,
    PasteLink,
    CopyPath,
    Trash,
    Delete,
    Undo,
    Redo,
    SelectAll,
    Invert,
    Compress,
    Extract,
    Properties,
    Past,
    QuickLook,
    Terminal,
    Bookmark,
    Shelve,
    ShelfCopy,
    ShelfMove,
    ShelfClear,
    NewTab,
    CloseTab,
    NextTab,
    PrevTab,
    NewWindow,
    Split,
    SwitchPane,
    CopyOther,
    MoveOther,
    Grid,
    List,
    Columns,
    Map,
    ZoomIn,
    ZoomOut,
    Sort(SortBy),
    Hidden,
    Sidebar,
    Preview,
    Restore,
    EmptyTrash,
    Actions,
    Agent,
    Settings,
    Shortcuts,
}

impl Cmd {
    /// Swedish, English, icon, keys.
    fn info(self) -> (&'static str, &'static str, &'static str, &'static str) {
        match self {
            Cmd::Open => ("Öppna", "Open", "window-pop-out-symbolic", "Enter"),
            Cmd::OpenTab => ("Öppna i ny flik", "Open in new tab", "window-new-symbolic", "Ctrl+Enter"),
            Cmd::OpenOther => ("Öppna i andra panelen", "Open in other pane", "window-swap-symbolic", ""),
            Cmd::OpenWith => ("Annat program…", "Other program…", "preferences-default-applications-symbolic", ""),
            Cmd::Run => ("Kör som program", "Run as a program", "system-run-symbolic", ""),
            Cmd::Back => ("Bakåt", "Back", "go-previous-symbolic", "Alt+←"),
            Cmd::Forward => ("Framåt", "Forward", "go-next-symbolic", "Alt+→"),
            Cmd::Up => ("Mappen ovanför", "Parent folder", "go-up-symbolic", "Alt+↑"),
            Cmd::Home => ("Översikt", "Overview", "go-home-symbolic", "Alt+Home"),
            Cmd::Reload => ("Läs om", "Reload", "view-refresh-symbolic", "Ctrl+R"),
            Cmd::Palette => ("Gå till och gör…", "Go to and do…", "system-search-symbolic", "Ctrl+K"),
            Cmd::Path => ("Skriv en sökväg", "Type a path", "edit-symbolic", "Ctrl+L"),
            Cmd::Find => ("Sök här och i undermappar", "Search here and below", "edit-find-symbolic", "Ctrl+F"),
            Cmd::Filter => ("Filtrera mappen", "Filter the folder", "view-sort-ascending-symbolic", "/"),
            Cmd::NewFolder => ("Ny mapp", "New folder", "folder-new-symbolic", "Ctrl+Shift+N"),
            Cmd::NewFile => ("Ny fil", "New file", "document-new-symbolic", ""),
            Cmd::Gather => ("Samla i ny mapp", "Gather in new folder", "folder-visiting-symbolic", "Ctrl+G"),
            Cmd::Rename => ("Byt namn", "Rename", "edit-symbolic", "F2"),
            Cmd::Cut => ("Klipp ut", "Cut", "edit-cut-symbolic", "Ctrl+X"),
            Cmd::Copy => ("Kopiera", "Copy", "edit-copy-symbolic", "Ctrl+C"),
            Cmd::Paste => ("Klistra in", "Paste", "edit-paste-symbolic", "Ctrl+V"),
            Cmd::PasteLink => ("Klistra in som länk", "Paste as link", "insert-link-symbolic", "Ctrl+Shift+V"),
            Cmd::CopyPath => ("Kopiera sökväg", "Copy path", "insert-text-symbolic", "Ctrl+Shift+C"),
            Cmd::Trash => ("Lägg i papperskorgen", "Move to trash", "user-trash-symbolic", "Delete"),
            Cmd::Delete => ("Radera för alltid…", "Delete forever…", "edit-delete-symbolic", "Shift+Delete"),
            Cmd::Undo => ("Ångra", "Undo", "edit-undo-symbolic", "Ctrl+Z"),
            Cmd::Redo => ("Gör om", "Redo", "edit-redo-symbolic", "Ctrl+Shift+Z"),
            Cmd::SelectAll => ("Markera allt", "Select all", "edit-select-all-symbolic", "Ctrl+A"),
            Cmd::Invert => ("Invertera markeringen", "Invert selection", "object-flip-horizontal-symbolic", "Ctrl+I"),
            Cmd::Compress => ("Komprimera…", "Compress…", "package-x-generic-symbolic", ""),
            Cmd::Extract => ("Packa upp här", "Extract here", "folder-open-symbolic", "Ctrl+E"),
            Cmd::Properties => ("Egenskaper", "Properties", "document-properties-symbolic", "Alt+Enter"),
            Cmd::Past => ("Tidigare versioner…", "Earlier versions…", "document-open-recent-symbolic", "Ctrl+Shift+H"),
            Cmd::QuickLook => ("Titta snabbt", "Quick look", "view-fullscreen-symbolic", tr("Mellanslag", "Space")),
            Cmd::Terminal => ("Öppna terminal här", "Open terminal here", "utilities-terminal-symbolic", "F4"),
            Cmd::Bookmark => ("Fäst i sidofältet", "Pin to sidebar", "pin-symbolic", "Ctrl+D"),
            Cmd::Shelve => ("Lägg på hyllan", "Put on the shelf", "stowfold:shelf", "Ctrl+S"),
            Cmd::ShelfCopy => ("Kopiera hyllan hit", "Copy the shelf here", "edit-copy-symbolic", ""),
            Cmd::ShelfMove => ("Flytta hyllan hit", "Move the shelf here", "edit-cut-symbolic", ""),
            Cmd::ShelfClear => ("Töm hyllan", "Clear the shelf", "edit-clear-symbolic", ""),
            Cmd::NewTab => ("Ny flik", "New tab", "list-add-symbolic", "Ctrl+T"),
            Cmd::CloseTab => ("Stäng fliken", "Close tab", "window-close-symbolic", "Ctrl+W"),
            Cmd::NextTab => ("Nästa flik", "Next tab", "go-next-symbolic", "Ctrl+Tab"),
            Cmd::PrevTab => ("Förra fliken", "Previous tab", "go-previous-symbolic", "Ctrl+Shift+Tab"),
            Cmd::NewWindow => ("Nytt fönster", "New window", "window-new-symbolic", "Ctrl+N"),
            Cmd::Split => ("Delad vy", "Split view", "stowfold:split", "F3"),
            Cmd::SwitchPane => ("Byt panel", "Switch pane", "window-swap-symbolic", "Tab"),
            Cmd::CopyOther => ("Kopiera till andra panelen", "Copy to other pane", "edit-copy-symbolic", "F5"),
            Cmd::MoveOther => ("Flytta till andra panelen", "Move to other pane", "edit-cut-symbolic", "F6"),
            Cmd::Grid => ("Rutnät", "Grid", "stowfold:grid", "Ctrl+1"),
            Cmd::List => ("Lista", "List", "stowfold:list", "Ctrl+2"),
            Cmd::Columns => ("Kolumner", "Columns", "stowfold:columns", "Ctrl+3"),
            Cmd::Map => ("Diskanvändning", "Disk usage", "stowfold:map", "Ctrl+4"),
            Cmd::ZoomIn => ("Större ikoner", "Larger icons", "zoom-in-symbolic", "Ctrl++"),
            Cmd::ZoomOut => ("Mindre ikoner", "Smaller icons", "zoom-out-symbolic", "Ctrl+-"),
            Cmd::Sort(SortBy::Name) => ("Sortera efter namn", "Sort by name", "view-sort-ascending-symbolic", ""),
            Cmd::Sort(SortBy::Size) => ("Sortera efter storlek", "Sort by size", "view-sort-ascending-symbolic", ""),
            Cmd::Sort(SortBy::Modified) => ("Sortera efter ändrad", "Sort by modified", "view-sort-ascending-symbolic", ""),
            Cmd::Sort(SortBy::Kind) => ("Sortera efter typ", "Sort by type", "view-sort-ascending-symbolic", ""),
            Cmd::Hidden => ("Visa dolda filer", "Show hidden files", "image-red-eye-symbolic", "Ctrl+H"),
            Cmd::Sidebar => ("Sidofältet", "Sidebar", "stowfold:sidebar", "F9"),
            Cmd::Preview => ("Förhandsvisning", "Preview panel", "stowfold:preview", "F11"),
            Cmd::Restore => ("Återställ", "Restore", "edit-undo-symbolic", ""),
            Cmd::EmptyTrash => ("Töm papperskorgen…", "Empty the trash…", "user-trash-full-symbolic", ""),
            Cmd::Actions => ("Egna menyval…", "Own menu entries…", "application-x-addon-symbolic", ""),
            Cmd::Agent => ("Fråga agenten", "Ask the agent", "stowfold:agent", "Ctrl+J"),
            Cmd::Settings => ("Inställningar", "Settings", "emblem-system-symbolic", "Ctrl+,"),
            Cmd::Shortcuts => ("Kortkommandon", "Keyboard shortcuts", "input-keyboard-symbolic", "F1"),
        }
    }

    /// Does nothing with the files that are shown or chosen.
    pub fn without_files(self) -> bool {
        use Cmd::*;
        matches!(
            self,
            Back | Forward
                | Up
                | Home
                | Palette
                | Path
                | Undo
                | Redo
                | NewTab
                | CloseTab
                | NextTab
                | PrevTab
                | NewWindow
                | Sidebar
                | Agent
                | Settings
                | Shortcuts
        )
    }

    pub fn label(self) -> &'static str {
        let i = self.info();
        tr(i.0, i.1)
    }

    pub fn icon(self) -> &'static str {
        self.info().2
    }

    pub fn keys(self) -> &'static str {
        self.info().3
    }

    /// All of them, in the order the help shows them.
    pub const ALL: [Cmd; 67] = [
        Cmd::Palette,
        Cmd::Agent,
        Cmd::Path,
        Cmd::Find,
        Cmd::Filter,
        Cmd::Back,
        Cmd::Forward,
        Cmd::Up,
        Cmd::Home,
        Cmd::Open,
        Cmd::OpenTab,
        Cmd::OpenOther,
        Cmd::OpenWith,
        Cmd::Run,
        Cmd::QuickLook,
        Cmd::Properties,
        Cmd::Past,
        Cmd::NewFolder,
        Cmd::NewFile,
        Cmd::Gather,
        Cmd::Rename,
        Cmd::Cut,
        Cmd::Copy,
        Cmd::Paste,
        Cmd::PasteLink,
        Cmd::CopyPath,
        Cmd::Trash,
        Cmd::Delete,
        Cmd::Undo,
        Cmd::Redo,
        Cmd::SelectAll,
        Cmd::Invert,
        Cmd::Compress,
        Cmd::Extract,
        Cmd::Terminal,
        Cmd::Bookmark,
        Cmd::Shelve,
        Cmd::ShelfCopy,
        Cmd::ShelfMove,
        Cmd::ShelfClear,
        Cmd::Split,
        Cmd::SwitchPane,
        Cmd::CopyOther,
        Cmd::MoveOther,
        Cmd::NewTab,
        Cmd::CloseTab,
        Cmd::NextTab,
        Cmd::PrevTab,
        Cmd::NewWindow,
        Cmd::Grid,
        Cmd::List,
        Cmd::Columns,
        Cmd::Map,
        Cmd::ZoomIn,
        Cmd::ZoomOut,
        Cmd::Sort(SortBy::Name),
        Cmd::Sort(SortBy::Size),
        Cmd::Sort(SortBy::Modified),
        Cmd::Sort(SortBy::Kind),
        Cmd::Hidden,
        Cmd::Sidebar,
        Cmd::Preview,
        Cmd::Reload,
        Cmd::Restore,
        Cmd::EmptyTrash,
        Cmd::Actions,
        Cmd::Settings,
    ];
}

/// The command for a key. `split`: two panes are shown, so F5 and F6 copy and
/// move between them, as in Midnight Commander; otherwise F5 reloads.
pub fn for_key(key: &Key, m: Modifiers, split: bool) -> Option<Cmd> {
    let (ctrl, shift, alt) = (m.control(), m.shift(), m.alt());
    if m.logo() {
        return None;
    }
    Some(match key {
        Key::Named(n) => match (n, ctrl, shift, alt) {
            (Named::Enter, false, false, false) => Cmd::Open,
            (Named::Enter, true, false, false) => Cmd::OpenTab,
            (Named::Enter, false, false, true) => Cmd::Properties,
            (Named::ArrowLeft, false, false, true) | (Named::BrowserBack, ..) => Cmd::Back,
            (Named::ArrowRight, false, false, true) | (Named::BrowserForward, ..) => Cmd::Forward,
            (Named::ArrowUp, false, false, true) | (Named::Backspace, false, false, false) => Cmd::Up,
            (Named::Home, false, false, true) => Cmd::Home,
            (Named::Delete, false, false, false) => Cmd::Trash,
            (Named::Delete, false, true, false) => Cmd::Delete,
            (Named::Tab, true, false, false) | (Named::PageDown, true, false, false) => Cmd::NextTab,
            (Named::Tab, true, true, false) | (Named::PageUp, true, false, false) => Cmd::PrevTab,
            (Named::Tab, false, _, false) => Cmd::SwitchPane,
            (Named::F1, ..) => Cmd::Shortcuts,
            (Named::F2, ..) => Cmd::Rename,
            (Named::F3, ..) => Cmd::Split,
            (Named::F4, ..) => Cmd::Terminal,
            (Named::F5, ..) if split => Cmd::CopyOther,
            (Named::F5, ..) => Cmd::Reload,
            (Named::F6, ..) if split => Cmd::MoveOther,
            (Named::F9, ..) => Cmd::Sidebar,
            (Named::F11, ..) => Cmd::Preview,
            (Named::Copy, ..) => Cmd::Copy,
            (Named::Cut, ..) => Cmd::Cut,
            (Named::Paste, ..) => Cmd::Paste,
            _ => return None,
        },
        Key::Character(c) if ctrl && !alt => match (c.to_lowercase().as_str(), shift) {
            ("k" | "p", false) => Cmd::Palette,
            ("j", false) => Cmd::Agent,
            ("l", false) => Cmd::Path,
            ("f", false) => Cmd::Find,
            ("n", true) => Cmd::NewFolder,
            ("n", false) => Cmd::NewWindow,
            ("g", false) => Cmd::Gather,
            ("x", false) => Cmd::Cut,
            ("c", false) => Cmd::Copy,
            ("c", true) => Cmd::CopyPath,
            ("v", false) => Cmd::Paste,
            ("v", true) => Cmd::PasteLink,
            ("z", false) => Cmd::Undo,
            ("z", true) | ("y", false) => Cmd::Redo,
            ("a", false) => Cmd::SelectAll,
            ("i", false) => Cmd::Invert,
            ("e", false) => Cmd::Extract,
            ("d", false) => Cmd::Bookmark,
            ("s", false) => Cmd::Shelve,
            ("t", false) => Cmd::NewTab,
            ("w", false) => Cmd::CloseTab,
            ("h", false) => Cmd::Hidden,
            ("h", true) => Cmd::Past,
            ("r", false) => Cmd::Reload,
            ("1", false) => Cmd::Grid,
            ("2", false) => Cmd::List,
            ("3", false) => Cmd::Columns,
            ("4", false) => Cmd::Map,
            ("+" | "=" | "?", _) => Cmd::ZoomIn,
            ("-", _) => Cmd::ZoomOut,
            (",", false) => Cmd::Settings,
            _ => return None,
        },
        Key::Character(c) if c == " " && !ctrl && !alt => Cmd::QuickLook,
        Key::Character(c) if c == "/" && !alt => Cmd::Filter,
        _ => return None,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    /// What the menus say about keys must be what the keys do.
    #[test]
    fn keys_do_what_the_menus_say() {
        let mut seen = std::collections::HashSet::new();
        for c in Cmd::ALL.into_iter().chain([Cmd::Shortcuts]) {
            assert!(seen.insert(format!("{c:?}")), "{c:?} twice");
            assert!(!c.label().is_empty());
            let text = c.keys();
            if text.is_empty() {
                continue;
            }
            let mut m = Modifiers::empty();
            let mut rest = text;
            for (name, flag) in [("Ctrl+", Modifiers::CTRL), ("Alt+", Modifiers::ALT), ("Shift+", Modifiers::SHIFT)] {
                if let Some(r) = rest.strip_prefix(name) {
                    rest = r;
                    m |= flag;
                }
            }
            let key = match rest {
                "Enter" => Key::Named(Named::Enter),
                "←" => Key::Named(Named::ArrowLeft),
                "→" => Key::Named(Named::ArrowRight),
                "↑" => Key::Named(Named::ArrowUp),
                "Home" => Key::Named(Named::Home),
                "Mellanslag" | "Space" => Key::Character(" ".into()),
                "Delete" => Key::Named(Named::Delete),
                "Tab" => Key::Named(Named::Tab),
                "F1" => Key::Named(Named::F1),
                "F2" => Key::Named(Named::F2),
                "F3" => Key::Named(Named::F3),
                "F4" => Key::Named(Named::F4),
                "F5" => Key::Named(Named::F5),
                "F6" => Key::Named(Named::F6),
                "F9" => Key::Named(Named::F9),
                "F11" => Key::Named(Named::F11),
                c => Key::Character(c.to_lowercase().into()),
            };
            assert_eq!(for_key(&key, m, true), Some(c), "{text}");
        }
    }
}
