//! The signs of the interface: one family, drawn as round lines on 24 × 24
//! with a light tone in the shapes that have an inside. They go by the names
//! of the freedesktop icons, so that one that is not here comes from the theme.

/// `~` stands for the light tone.
pub fn body(name: &str) -> Option<&'static str> {
    Some(match name {
        // Places
        "go-home-symbolic" => r#"<circle ~ cx="12" cy="12" r="8.500"/><path d="m15.700 8.300-2.200 5.200-5.200 2.200 2.200-5.200z"/>"#,
        "user-home-symbolic" => {
            r#"<path ~ d="M4 11.200a2 2 0 0 1 .7-1.500l6-5a2 2 0 0 1 2.600 0l6 5a2 2 0 0 1 .7 1.500v7.300a2 2 0 0 1-2 2H6a2 2 0 0 1-2-2z"/><path d="M9.500 20.300v-5.300h5v5.300"/>"#
        }
        "document-open-recent-symbolic" => r#"<circle ~ cx="12" cy="12" r="8.500"/><path d="M12 7.200V12l3.200 2"/>"#,
        "user-trash-symbolic" => {
            r#"<path ~ d="m6 7 .8 11.600a2 2 0 0 0 2 1.900h6.400a2 2 0 0 0 2-1.900L18 7"/><path d="M4 7h16M9 6.800V5.300a1.800 1.800 0 0 1 1.800-1.800h2.400A1.800 1.800 0 0 1 15 5.300v1.500"/>"#
        }
        "user-trash-full-symbolic" => {
            r#"<path ~ d="m6 7 .8 11.600a2 2 0 0 0 2 1.900h6.400a2 2 0 0 0 2-1.900L18 7"/><path d="M4 7h16M9 6.800V5.300a1.800 1.800 0 0 1 1.800-1.800h2.400A1.800 1.800 0 0 1 15 5.300v1.500M10.200 11v5.500M13.800 11v5.500"/>"#
        }
        "edit-delete-symbolic" => {
            r#"<path ~ d="m6 7 .8 11.600a2 2 0 0 0 2 1.900h6.400a2 2 0 0 0 2-1.900L18 7"/><path d="M4 7h16M9 6.800V5.300a1.800 1.800 0 0 1 1.800-1.800h2.400A1.800 1.800 0 0 1 15 5.300v1.500M10 11.700l4 4M14 11.700l-4 4"/>"#
        }
        "video-display-symbolic" => {
            r#"<rect ~ x="3" y="4.500" width="18" height="12.500" rx="2.700"/><path d="M8.500 20.500h7M12 17v3.500"/>"#
        }
        "folder-documents-symbolic" => {
            r#"<path ~ d="M7.500 3.500h5.700a2 2 0 0 1 1.400.6l3.800 3.800a2 2 0 0 1 .6 1.400V18a2.500 2.500 0 0 1-2.500 2.500h-9A2.500 2.500 0 0 1 5 18V6a2.500 2.500 0 0 1 2.500-2.500z"/><path d="M9 12.500h6M9 16.200h3.700"/>"#
        }
        "folder-download-symbolic" => {
            r#"<path d="M12 3.700v11M7.500 10.500l4.500 4.500 4.500-4.500"/><path d="M4 15.500v2.300a2.700 2.700 0 0 0 2.700 2.700h10.600a2.700 2.700 0 0 0 2.700-2.700v-2.300"/>"#
        }
        "folder-pictures-symbolic" => {
            r#"<rect ~ x="3.500" y="4" width="17" height="16" rx="3.200"/><circle cx="9" cy="9.200" r="1.500"/><path d="m4 17.300 4.300-3.900a1.500 1.500 0 0 1 2 0l2 1.900 2.300-2a1.500 1.500 0 0 1 2 0l3.700 3.300"/>"#
        }
        "folder-music-symbolic" => {
            r#"<path d="M9 17.300V6.700a1.500 1.500 0 0 1 1.200-1.500l7-1.500A1.500 1.500 0 0 1 19 5.200v10.100"/><circle ~ cx="6.500" cy="17.500" r="2.700"/><circle ~ cx="16.500" cy="15.500" r="2.700"/>"#
        }
        "folder-videos-symbolic" => {
            r#"<rect ~ x="3" y="5" width="18" height="14" rx="3.200"/><path d="M10.200 9.300v5.400l4.600-2.700z" fill="currentColor"/>"#
        }
        "folder-publicshare-symbolic" => {
            r#"<circle ~ cx="9.500" cy="8" r="3.500"/><path d="M3.500 19.500c0-3.300 2.500-5 6-5s6 1.700 6 5M16 4.900a3.300 3.300 0 0 1 0 6.200M18 14.700c1.700.7 2.700 2.300 2.700 4.800"/>"#
        }
        "folder-templates-symbolic" => {
            r#"<rect ~ x="3.500" y="4" width="17" height="5.200" rx="1.800"/><rect x="3.500" y="13" width="7.500" height="7" rx="1.800"/><path d="M15 14h5.500M15 19h5.500"/>"#
        }
        "folder-symbolic" => {
            r#"<path ~ d="M3.500 7.200a2.700 2.700 0 0 1 2.700-2.700h2.900a2.500 2.500 0 0 1 1.800.8l1.400 1.500h5.500a2.700 2.700 0 0 1 2.700 2.700v7.300a2.700 2.700 0 0 1-2.700 2.700H6.200a2.700 2.700 0 0 1-2.700-2.700z"/>"#
        }
        "folder-new-symbolic" => {
            r#"<path ~ d="M3.500 7.200a2.700 2.700 0 0 1 2.700-2.700h2.900a2.500 2.500 0 0 1 1.800.8l1.400 1.500h5.500a2.700 2.700 0 0 1 2.700 2.700v7.300a2.700 2.700 0 0 1-2.700 2.700H6.200a2.700 2.700 0 0 1-2.700-2.700z"/><path d="M12 10.500v5.400M9.300 13.200h5.400"/>"#
        }
        "folder-visiting-symbolic" => {
            r#"<path ~ d="M3.500 7.200a2.700 2.700 0 0 1 2.700-2.700h2.900a2.500 2.500 0 0 1 1.800.8l1.400 1.500h5.500a2.700 2.700 0 0 1 2.700 2.700v7.300a2.700 2.700 0 0 1-2.700 2.700H6.200a2.700 2.700 0 0 1-2.700-2.700z"/><path d="M8.700 13.200h6M12.500 10.800l2.400 2.400-2.400 2.400"/>"#
        }
        "folder-open-symbolic" => {
            r#"<path d="M19.500 10V9.500a2.700 2.700 0 0 0-2.700-2.700h-4.500l-1.400-1.500a2.500 2.500 0 0 0-1.800-.8H6.200a2.700 2.700 0 0 0-2.700 2.700v10.300"/><path ~ d="m3.700 17.300 2-5.700A2.300 2.300 0 0 1 7.900 10h11.700a1.700 1.700 0 0 1 1.600 2.200l-1.800 5.700a2.300 2.300 0 0 1-2.200 1.600H5.300a1.700 1.700 0 0 1-1.600-2.200z"/>"#
        }
        "folder-remote-symbolic" => {
            r#"<circle ~ cx="12" cy="12" r="8.500"/><path d="M3.700 12h16.600M12 3.500c4.300 4.800 4.300 12.200 0 17M12 3.500c-4.300 4.800-4.300 12.200 0 17"/>"#
        }
        "drive-harddisk-system-symbolic" | "drive-harddisk-symbolic" => {
            r#"<rect ~ x="3.500" y="13" width="17" height="7" rx="2.500"/><path d="m3.900 14.300 2-7.800A2.700 2.700 0 0 1 8.500 4.500h7a2.700 2.700 0 0 1 2.600 2l2 7.800M7.500 16.500h4M16.700 16.500h.01"/>"#
        }
        "drive-removable-media-symbolic" => {
            r#"<rect ~ x="6.500" y="9" width="11" height="11.500" rx="2.700"/><path d="M8.700 9V4.500a1 1 0 0 1 1-1h4.600a1 1 0 0 1 1 1V9M12 13.200v3"/>"#
        }
        // What is done with files
        "edit-copy-symbolic" => {
            r#"<rect ~ x="8.500" y="8.500" width="12" height="12" rx="2.700"/><path d="M15.500 8.300V6.200a2.700 2.700 0 0 0-2.700-2.700H6.200a2.700 2.700 0 0 0-2.700 2.700v6.600a2.700 2.700 0 0 0 2.700 2.700h2.100"/>"#
        }
        "edit-cut-symbolic" => {
            r#"<circle ~ cx="6.500" cy="6.700" r="2.800"/><circle ~ cx="6.500" cy="17.300" r="2.800"/><path d="M20 5 8.700 15.500M8.700 8.500 20 19"/>"#
        }
        "edit-paste-symbolic" => {
            r#"<path ~ d="M8.500 5H7.700A2.700 2.700 0 0 0 5 7.700v10.100a2.700 2.700 0 0 0 2.700 2.700h8.600a2.700 2.700 0 0 0 2.700-2.700V7.700A2.700 2.700 0 0 0 16.300 5h-.8"/><rect x="8.500" y="3.300" width="7" height="3.700" rx="1.400"/><path d="M9.200 12h5.600M9.200 15.700h3.300"/>"#
        }
        "edit-symbolic" => {
            r#"<path ~ d="m4.200 19.800.9-4.200a2 2 0 0 1 .5-1L15.800 4.500a2.300 2.300 0 0 1 3.300 0l.4.400a2.300 2.300 0 0 1 0 3.300L9.400 18.400a2 2 0 0 1-1 .5z"/><path d="m13.700 6.700 3.600 3.600"/>"#
        }
        "edit-undo-symbolic" => r#"<path d="M4.500 9.300h9.700a5.200 5.200 0 0 1 0 10.400H9M8.500 5.200 4.400 9.300l4.100 4.100"/>"#,
        "edit-redo-symbolic" => r#"<path d="M19.500 9.300H9.800a5.200 5.200 0 0 0 0 10.400H15M15.500 5.200l4.100 4.100-4.100 4.100"/>"#,
        "edit-select-all-symbolic" => {
            r#"<rect ~ x="4" y="4" width="16" height="16" rx="3.500" stroke-dasharray="3.100 3.300"/><path d="m8.500 12.300 2.400 2.400 4.600-5"/>"#
        }
        "edit-clear-symbolic" => r#"<circle ~ cx="12" cy="12" r="8.500"/><path d="m9.300 9.300 5.400 5.400M14.700 9.300l-5.400 5.400"/>"#,
        "edit-find-symbolic" | "system-search-symbolic" => {
            r#"<circle ~ cx="10.700" cy="10.700" r="6.700"/><path d="m15.700 15.700 4.600 4.600"/>"#
        }
        "document-new-symbolic" => {
            r#"<path ~ d="M7.500 3.500h5.700a2 2 0 0 1 1.400.6l3.800 3.800a2 2 0 0 1 .6 1.400V18a2.500 2.500 0 0 1-2.500 2.500h-9A2.500 2.500 0 0 1 5 18V6a2.500 2.500 0 0 1 2.500-2.500z"/><path d="M12 10.300v5.400M9.300 13h5.400"/>"#
        }
        "document-properties-symbolic" => r#"<circle ~ cx="12" cy="12" r="8.500"/><path d="M12 11.300v4.700M12 8h.01"/>"#,
        "image-red-eye-symbolic" => {
            r#"<path ~ d="M2.900 12.900a2 2 0 0 1 0-1.800C4.700 7.700 8 5.500 12 5.500s7.300 2.200 9.100 5.600a2 2 0 0 1 0 1.800c-1.800 3.400-5.100 5.600-9.100 5.600s-7.300-2.200-9.100-5.600z"/><circle cx="12" cy="12" r="2.700"/>"#
        }
        "insert-link-symbolic" => {
            r#"<path d="M10 13.700a4.300 4.300 0 0 0 6.300.3l2.700-2.700a4.300 4.300 0 0 0-6.100-6.100l-1.300 1.200M14 10.300a4.300 4.300 0 0 0-6.300-.3L5 12.700a4.300 4.300 0 0 0 6.100 6.100l1.300-1.200"/>"#
        }
        "insert-text-symbolic" => {
            r#"<path d="M5 7.200V6a1.300 1.300 0 0 1 1.300-1.300h11.400A1.300 1.300 0 0 1 19 6v1.200M12 4.700v14.600M9.300 19.300h5.400"/>"#
        }
        "package-x-generic-symbolic" => {
            r#"<path ~ d="M11 3.700a2 2 0 0 1 2 0l6 3.400a2 2 0 0 1 1 1.700v6.400a2 2 0 0 1-1 1.700l-6 3.400a2 2 0 0 1-2 0l-6-3.400a2 2 0 0 1-1-1.700V8.800a2 2 0 0 1 1-1.700z"/><path d="m4.400 7.900 7.600 4.300 7.600-4.300M12 12.200v8.200"/>"#
        }
        "pin-symbolic" => {
            r#"<path ~ d="M9.300 3.700h5.400l-.6 5.700a2 2 0 0 0 .5 1.500l1.900 2.300a.8.8 0 0 1-.6 1.300H8.100a.8.8 0 0 1-.6-1.300l1.900-2.300a2 2 0 0 0 .5-1.500z"/><path d="M12 14.700v5.800"/>"#
        }
        "emblem-favorite-symbolic" => {
            r#"<path ~ d="M11.100 4.300a1 1 0 0 1 1.800 0l2 4 4.400.7a1 1 0 0 1 .6 1.700l-3.200 3.100.8 4.400a1 1 0 0 1-1.500 1.100l-4-2.100-4 2.100a1 1 0 0 1-1.500-1.100l.8-4.400-3.200-3.100a1 1 0 0 1 .6-1.700l4.400-.7z"/>"#
        }
        "media-eject-symbolic" => {
            r#"<path ~ d="M11.200 5a1 1 0 0 1 1.600 0l5.500 7a1 1 0 0 1-.8 1.600h-11A1 1 0 0 1 5.700 12z"/><path d="M5.500 18.500h13"/>"#
        }
        "media-playback-start-symbolic" => {
            r#"<path d="M8 6.300v11.400a1 1 0 0 0 1.500.9l9.300-5.700a1 1 0 0 0 0-1.700L9.500 5.400a1 1 0 0 0-1.500.9z" fill="currentColor"/>"#
        }
        "object-flip-horizontal-symbolic" => {
            r#"<path ~ d="M9 6.500v11H3.700a.7.700 0 0 1-.6-1L8 6.300a.5.500 0 0 1 1 .2z"/><path d="M15 6.500v11h5.300a.7.700 0 0 0 .6-1L16 6.300a.5.500 0 0 0-1 .2zM12 4v16"/>"#
        }
        "application-x-addon-symbolic" => {
            r#"<path ~ d="M6.500 8.500h2.400a2.300 2.300 0 1 1 4.200 0h2.400A1.500 1.500 0 0 1 17 10v2.400a2.300 2.300 0 1 1 0 4.200V19a1.500 1.500 0 0 1-1.500 1.500h-9A1.500 1.500 0 0 1 5 19v-9a1.500 1.500 0 0 1 1.500-1.500z"/>"#
        }
        "preferences-default-applications-symbolic" => {
            r#"<rect ~ x="4" y="4" width="6.700" height="6.700" rx="1.900"/><rect x="13.300" y="4" width="6.700" height="6.700" rx="3.300"/><rect x="4" y="13.300" width="6.700" height="6.700" rx="1.900"/><rect ~ x="13.300" y="13.300" width="6.700" height="6.700" rx="1.900"/>"#
        }
        "system-lock-screen-symbolic" => {
            r#"<rect ~ x="5" y="10.500" width="14" height="10" rx="2.700"/><path d="M8 10.300V8a4 4 0 0 1 8 0v2.300M12 14.500v2"/>"#
        }
        "system-run-symbolic" => r#"<circle ~ cx="12" cy="12" r="8.500"/><path d="M10.300 9.200v5.600l4.700-2.800z" fill="currentColor"/>"#,
        "utilities-terminal-symbolic" => {
            r#"<rect ~ x="3" y="4.500" width="18" height="15" rx="3"/><path d="m7.300 9.500 2.700 2.500-2.700 2.500M12.700 15h4"/>"#
        }
        "input-keyboard-symbolic" => {
            r#"<rect ~ x="2.500" y="6" width="19" height="12.500" rx="2.900"/><path d="M6.700 10.200h.01M10.200 10.200h.01M13.800 10.200h.01M17.300 10.200h.01M8.500 14.500h7"/>"#
        }
        "emblem-system-symbolic" => {
            r#"<path d="M4 7.500h8M17.700 7.500H20M4 16.500h2.300M12 16.500h8"/><circle ~ cx="15" cy="7.500" r="2.700"/><circle ~ cx="9" cy="16.500" r="2.700"/>"#
        }
        "dialog-warning-symbolic" => {
            r#"<path ~ d="M10.300 4.700 3 17.400a2 2 0 0 0 1.700 3h14.600a2 2 0 0 0 1.700-3L13.700 4.700a2 2 0 0 0-3.400 0z"/><path d="M12 9.700v4M12 17h.01"/>"#
        }
        // Arrows and marks
        "go-next-symbolic" => r#"<path d="m9.500 5.500 6.500 6.500-6.500 6.500"/>"#,
        "go-previous-symbolic" => r#"<path d="M14.500 5.500 8 12l6.500 6.500"/>"#,
        "go-up-symbolic" => r#"<path d="M12 19.300V5M6 10.800 12 4.800l6 6"/>"#,
        "go-jump-symbolic" => r#"<path d="M4.700 12h14.300M13.200 6l6 6-6 6"/>"#,
        "pan-down-symbolic" => r#"<path d="m5.500 9 6.500 6.500L18.500 9"/>"#,
        "pan-up-symbolic" => r#"<path d="m5.500 15 6.500-6.500 6.500 6.500"/>"#,
        "list-add-symbolic" => r#"<path d="M12 5v14M5 12h14"/>"#,
        "list-remove-symbolic" => r#"<path d="M5 12h14"/>"#,
        "object-select-symbolic" => r#"<path stroke-width="2.900" d="m5.500 12.700 4.300 4.300 8.900-9.700"/>"#,
        "window-close-symbolic" => r#"<path d="m6.300 6.300 11.400 11.400M17.700 6.300 6.300 17.700"/>"#,
        "open-menu-symbolic" => r#"<path d="M4.500 7h15M4.500 12h15M4.500 17h15"/>"#,
        "view-sort-ascending-symbolic" => r#"<path d="M4 6.500h16M7 12h10M10 17.500h4"/>"#,
        "view-sort-descending-symbolic" => r#"<path d="M10 6.500h4M7 12h10M4 17.500h16"/>"#,
        "view-refresh-symbolic" => r#"<path d="M19.500 12.500a7.500 7.500 0 1 1-2.300-6L19.500 8.700M19.700 4.300v4.500h-4.500"/>"#,
        "view-fullscreen-symbolic" => {
            r#"<path d="M4 9V6.700A2.700 2.700 0 0 1 6.700 4H9M15 4h2.300A2.700 2.700 0 0 1 20 6.700V9M20 15v2.300a2.700 2.700 0 0 1-2.700 2.700H15M9 20H6.700A2.700 2.700 0 0 1 4 17.300V15"/>"#
        }
        "window-new-symbolic" => r#"<rect ~ x="3.500" y="4" width="17" height="16" rx="3.200"/><path d="M12 8.700v6.600M8.700 12h6.600"/>"#,
        "window-pop-out-symbolic" => {
            r#"<path d="M14 4h6v6M19.700 4.300 11.500 12.500M18.500 14v3.300a2.700 2.700 0 0 1-2.700 2.700H6.700A2.700 2.700 0 0 1 4 17.300V8.200a2.700 2.700 0 0 1 2.700-2.700H10"/>"#
        }
        "window-swap-symbolic" => {
            r#"<path d="M4.500 8.500h14.300M15 4.700l3.800 3.800-3.800 3.800M19.500 15.500H5.200M9 11.700l-3.800 3.800L9 19.300"/>"#
        }
        "zoom-in-symbolic" => {
            r#"<circle ~ cx="10.700" cy="10.700" r="6.700"/><path d="m15.700 15.700 4.600 4.600M10.700 8v5.400M8 10.700h5.400"/>"#
        }
        "zoom-out-symbolic" => r#"<circle ~ cx="10.700" cy="10.700" r="6.700"/><path d="m15.700 15.700 4.600 4.600M8 10.700h5.400"/>"#,
        // Stowfold's own
        "stowfold:grid" => {
            r#"<rect ~ x="4" y="4" width="6.700" height="6.700" rx="1.900"/><rect ~ x="13.300" y="4" width="6.700" height="6.700" rx="1.900"/><rect ~ x="4" y="13.300" width="6.700" height="6.700" rx="1.900"/><rect ~ x="13.300" y="13.300" width="6.700" height="6.700" rx="1.900"/>"#
        }
        "stowfold:list" => r#"<path d="M9 6.500h11M9 12h11M9 17.500h11M4.500 6.500h.01M4.500 12h.01M4.500 17.500h.01"/>"#,
        "stowfold:columns" => {
            r#"<rect ~ x="3.500" y="4.500" width="17" height="15" rx="3.200"/><path d="M9.200 4.500v15M14.800 4.500v15"/>"#
        }
        "stowfold:map" => r#"<rect ~ x="3.500" y="4.500" width="17" height="15" rx="3.200"/><path d="M12.500 4.500v15M12.500 12.500h8"/>"#,
        "stowfold:split" => r#"<rect ~ x="3.500" y="4.500" width="17" height="15" rx="3.200"/><path d="M12 4.500v15"/>"#,
        "stowfold:preview" => {
            r#"<path ~ stroke="none" d="M14.500 4.500h2.800a3.200 3.200 0 0 1 3.200 3.200v8.600a3.200 3.200 0 0 1-3.200 3.200h-2.800z"/><rect x="3.500" y="4.500" width="17" height="15" rx="3.200"/><path d="M14.500 4.500v15"/>"#
        }
        "stowfold:sidebar" => {
            r#"<path ~ stroke="none" d="M9.500 4.500H6.700a3.200 3.200 0 0 0-3.200 3.200v8.600a3.200 3.200 0 0 0 3.200 3.200h2.800z"/><rect x="3.500" y="4.500" width="17" height="15" rx="3.200"/><path d="M9.500 4.500v15"/>"#
        }
        "stowfold:shelf" => {
            r#"<path d="M3 20h18"/><rect ~ x="4.700" y="5" width="4" height="11.700" rx="1.200"/><rect ~ x="8.700" y="7.500" width="4" height="9.200" rx="1.200"/><path ~ d="m15 6.200 2.600-.7a1 1 0 0 1 1.200.7l2.200 8.700a1 1 0 0 1-.7 1.200l-2.100.5a1 1 0 0 1-1.200-.7L14.300 7.400a1 1 0 0 1 .7-1.200z"/>"#
        }
        "stowfold:branch" => {
            r#"<path d="M6.500 8.700v6.600M17.500 8.700c0 4.300-11 2.500-11 6.600"/><circle ~ cx="6.500" cy="6" r="2.700"/><circle ~ cx="6.500" cy="18" r="2.700"/><circle ~ cx="17.500" cy="6" r="2.700"/>"#
        }
        "stowfold:agent" => {
            r#"<path ~ d="M10.500 4.200c.8 4.300 2.500 6 6.800 6.800-4.300.8-6 2.500-6.800 6.800-.8-4.300-2.500-6-6.800-6.800 4.300-.8 6-2.500 6.800-6.800z"/><path d="M18.200 15.700v4.600M15.900 18h4.600M18.700 4v3.200M17.100 5.600h3.200"/>"#
        }
        "media-playback-stop-symbolic" => r#"<rect ~ x="6" y="6" width="12" height="12" rx="2.600"/>"#,
        "stowfold:dot" => r#"<circle cx="12" cy="12" r="6" fill="currentColor"/>"#,
        _ => return None,
    })
}

pub fn svg(name: &str) -> Option<String> {
    let body = body(name)?.replace('~', r#"fill="currentColor" fill-opacity=".2""#);
    Some(format!(
        r#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.900" stroke-linecap="round" stroke-linejoin="round">{body}</svg>"#
    ))
}

#[cfg(test)]
mod tests {
    /// Every icon that the program asks for by name is one of the family.
    #[test]
    fn all_are_drawn() {
        let src = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("src");
        let mut n = 0;
        for f in std::fs::read_dir(src).unwrap().flatten() {
            let s = std::fs::read_to_string(f.path()).unwrap();
            for name in s.split('"').filter(|w| w.ends_with("-symbolic") || (w.starts_with("stowfold:") && w.len() > 9)) {
                if name.contains(|c: char| c.is_whitespace()) || name.len() < 10 {
                    continue;
                }
                assert!(super::svg(name).is_some(), "{name}");
                n += 1;
            }
        }
        assert!(n > 80);
    }
}
