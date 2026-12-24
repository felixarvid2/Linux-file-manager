//! Stowfold: a file manager for the COSMIC desktop.

mod acp;
mod agent;
mod app;
mod area;
mod art;
mod cmd;
mod data;
mod dialogs;
mod geometry;
mod icons;
mod menu;
mod palette;
mod past;
mod pictures;
mod probe;
mod show;
mod style;
mod tab;
mod udisks;
mod view;

use std::path::PathBuf;

use cosmic::iced::{Limits, Size};
use stowfold_core::{tr, uri};

use app::{App, Flags};
use tab::Location;

fn main() -> cosmic::iced::Result {
    let mut flags = Flags { locations: vec![], select: vec![] };
    for a in std::env::args_os().skip(1) {
        match a.to_str() {
            Some("--help" | "-h") => {
                println!(
                    "{}",
                    tr(
                        "Användning: stowfold [--trash | --recent | MAPP eller FIL …]\n\nMappar öppnas i var sin flik. En fil visas markerad i sin mapp.",
                        "Usage: stowfold [--trash | --recent | FOLDER or FILE …]\n\nEach folder opens in a tab. A file is shown selected in its folder."
                    )
                );
                return Ok(());
            }
            Some("--version" | "-V") => {
                println!("stowfold {}", env!("CARGO_PKG_VERSION"));
                return Ok(());
            }
            Some("--trash" | "trash:///" | "trash:") => flags.locations.push(Location::Trash),
            Some("--recent" | "recent:///" | "recent:") => flags.locations.push(Location::Recent),
            s => {
                let path = s.and_then(uri::decode).unwrap_or_else(|| PathBuf::from(&a));
                match path.canonicalize() {
                    Ok(p) if p.is_dir() => flags.locations.push(Location::Dir(p)),
                    Ok(p) => {
                        // The link itself, not what it points to
                        let p = std::path::absolute(&path).unwrap_or(p);
                        if let Some(d) = p.parent() {
                            let l = Location::Dir(d.into());
                            if !flags.locations.contains(&l) {
                                flags.locations.push(l);
                            }
                        }
                        flags.select.push(p);
                    }
                    Err(e) => eprintln!("stowfold: {}: {}", path.display(), stowfold_core::ops::explain(&e)),
                }
            }
        }
    }
    stowfold_core::config::take_over_old_name();
    let settings =
        cosmic::app::Settings::default().size(Size::new(1180.0, 760.0)).size_limits(Limits::NONE.min_width(420.0).min_height(320.0));
    cosmic::app::run::<App>(settings, flags)
}
