//! Stowfold's own icons for folders and files, drawn as SVG in the colours they
//! need: folders take the accent colour of the desktop, or that of their tag.

use std::collections::HashMap;
use std::sync::{LazyLock, Mutex};

use cosmic::iced::core::svg::Handle;
use stowfold_core::Kind;
use stowfold_core::places::Role;

pub type Rgb = [u8; 3];

fn hex(c: Rgb) -> String {
    format!("#{:02x}{:02x}{:02x}", c[0], c[1], c[2])
}

/// Towards white (t > 0) or black (t < 0).
pub fn tone(c: Rgb, t: f32) -> Rgb {
    let to = if t > 0.0 { 255.0 } else { 0.0 };
    c.map(|v| (f32::from(v) + (to - f32::from(v)) * t.abs()).round() as u8)
}

pub fn kind_color(kind: Kind) -> Rgb {
    match kind {
        Kind::Folder => [0x5A, 0xB4, 0xC8],
        Kind::Image => [0xDB, 0x5F, 0x98],
        Kind::Video => [0x8A, 0x6C, 0xE8],
        Kind::Audio => [0xEE, 0x82, 0x4A],
        Kind::Pdf => [0xDF, 0x4F, 0x4F],
        Kind::Document => [0x46, 0x86, 0xEA],
        Kind::Sheet => [0x33, 0xA5, 0x6C],
        Kind::Slides => [0xE8, 0x9C, 0x2F],
        Kind::Archive => [0xA9, 0x86, 0x5E],
        Kind::Code => [0x55, 0x68, 0xA6],
        Kind::Text => [0x80, 0x8D, 0xA3],
        Kind::Font => [0x5C, 0x66, 0xCF],
        Kind::Disk => [0x4C, 0x82, 0xA8],
        Kind::Package => [0xBD, 0x73, 0x46],
        Kind::Program => [0x2B, 0x9B, 0x9F],
        Kind::Other => [0x93, 0x9D, 0xAE],
    }
}

fn cached(key: String, make: impl FnOnce() -> String) -> Handle {
    static CACHE: LazyLock<Mutex<HashMap<String, Handle>>> = LazyLock::new(Mutex::default);
    let mut c = CACHE.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
    c.entry(key).or_insert_with(|| Handle::from_memory(make().into_bytes())).clone()
}

const OPEN: &str = r#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 96 96">"#;

/// The back of a folder, behind the pictures that stick out of it.
pub fn folder_back(color: Rgb) -> Handle {
    cached(format!("back{color:?}"), || {
        let (top, low) = (hex(tone(color, -0.18)), hex(tone(color, -0.32)));
        format!(
            r#"{OPEN}<defs><linearGradient id="g" x1="0" y1="0" x2="0" y2="1"><stop offset="0" stop-color="{top}"/><stop offset="1" stop-color="{low}"/></linearGradient></defs>
<path d="M8 26a9 9 0 0 1 9-9h18.5a9 9 0 0 1 6.4 2.7l4.2 4.3a6 6 0 0 0 4.3 1.8H79a9 9 0 0 1 9 9V72a9 9 0 0 1-9 9H17a9 9 0 0 1-9-9z" fill="url(#g)"/></svg>"#
        )
    })
}

/// The front of a folder, with a sign for the standard folders. `low` leaves
/// room for pictures above it.
pub fn folder_front(color: Rgb, role: Option<Role>, low: bool) -> Handle {
    cached(format!("front{color:?}{role:?}{low}"), || {
        let (light, base) = (hex(tone(color, 0.26)), hex(tone(color, 0.02)));
        let edge = hex(tone(color, 0.5));
        let y = if low { 46.0 } else { 36.0 };
        let sign = role.map_or("", glyph_role);
        let ink = hex(tone(color, -0.42));
        // Centred on the front
        let sign_y = f64::midpoint(y, 82.0) - 12.0;
        format!(
            r#"{OPEN}<defs><linearGradient id="g" x1="0" y1="0" x2="0.25" y2="1"><stop offset="0" stop-color="{light}"/><stop offset="1" stop-color="{base}"/></linearGradient></defs>
<path d="M8 {a}a9 9 0 0 1 9-9H79a9 9 0 0 1 9 9V73a9 9 0 0 1-9 9H17a9 9 0 0 1-9-9z" fill="url(#g)"/>
<path d="M9 {a}a8 8 0 0 1 8-8.2H79a8 8 0 0 1 8 8.2" fill="none" stroke="{edge}" stroke-width="1.3" stroke-opacity=".75"/>
<g transform="translate(36 {sign_y})" fill="none" stroke="{ink}" stroke-width="2.6" stroke-linecap="round" stroke-linejoin="round" opacity=".62">{sign}</g></svg>"#,
            a = y + 9.0,
        )
    })
}

/// Drawn in a 24 × 24 box.
fn glyph_role(role: Role) -> &'static str {
    match role {
        Role::Home => r#"<path d="M3 11.5 12 4l9 7.5M5.5 10v9.5h13V10"/>"#,
        Role::Desktop => r#"<rect x="3" y="4.5" width="18" height="12" rx="2"/><path d="M9 20.5h6M12 16.5v4"/>"#,
        Role::Documents => r#"<path d="M6 3h8.5L19 7.5V21H6zM9.5 12h6M9.5 16h6"/>"#,
        Role::Downloads => r#"<path d="M12 3.5v12M7 11l5 5 5-5M4.5 20.5h15"/>"#,
        Role::Music => r#"<path d="M9 18V5.5l11-2V16"/><circle cx="6.3" cy="18" r="2.7"/><circle cx="17.3" cy="16" r="2.7"/>"#,
        Role::Pictures => {
            r#"<rect x="3" y="4.5" width="18" height="15" rx="2.2"/><path d="m4 17 5-5.5 4 4 2.6-2.6L20.500 17.500"/><circle cx="15.7" cy="9" r="1.3"/>"#
        }
        Role::Videos => r#"<rect x="3" y="5" width="18" height="14" rx="2.2"/><path d="m10 9 5 3-5 3z"/>"#,
        Role::Public => {
            r#"<circle cx="9" cy="8" r="3.5"/><path d="M3 20c0-4 2.700-6 6-6s6 2 6 6M16 5a3.500 3.500 0 0 1 0 6.500M18 14.500c2 .8 3 2.700 3 5.500"/>"#
        }
        Role::Templates => {
            r#"<rect x="3.500" y="3.500" width="17" height="5" rx="1.300"/><rect x="3.500" y="12" width="7.500" height="8.500" rx="1.300"/><path d="M14.500 13h6M14.500 17h6"/>"#
        }
    }
}

/// A file: a coloured sheet with a folded corner and a sign for its kind.
pub fn file(kind: Kind) -> Handle {
    cached(format!("file{kind:?}"), || {
        let c = kind_color(kind);
        let (light, base) = (hex(tone(c, 0.22)), hex(tone(c, -0.06)));
        let (fold, shade) = (hex(tone(c, 0.58)), hex(tone(c, -0.35)));
        let sign = glyph_kind(kind);
        format!(
            r#"{OPEN}<defs><linearGradient id="g" x1="0" y1="0" x2="0.35" y2="1"><stop offset="0" stop-color="{light}"/><stop offset="1" stop-color="{base}"/></linearGradient></defs>
<path d="M17 16a9 9 0 0 1 9-9H58L79 28V80a9 9 0 0 1-9 9H26a9 9 0 0 1-9-9z" fill="url(#g)"/>
<path d="M59 30.500 79 47V29H60z" fill="{shade}" opacity=".20"/>
<path d="M58 7 79 28H65a7 7 0 0 1-7-7z" fill="{fold}"/>
<g transform="translate(32 36) scale(1.334)" fill="none" stroke="white" stroke-width="2.100" stroke-linecap="round" stroke-linejoin="round">{sign}</g></svg>"#
        )
    })
}

fn glyph_kind(kind: Kind) -> &'static str {
    match kind {
        Kind::Folder | Kind::Other => "",
        Kind::Image => {
            r#"<path d="m2.500 18.500 6-7.500 4.500 5.500 3-3.500 5.500 5.500z" fill="white"/><circle cx="16.500" cy="7" r="2.200" fill="white"/>"#
        }
        Kind::Video => r#"<path d="M7.500 5.200v13.600L18.500 12z" fill="white"/>"#,
        Kind::Audio => {
            r#"<path d="M9 17.500V6l10-2v11.500"/><circle cx="6.500" cy="17.500" r="2.500" fill="white"/><circle cx="16.500" cy="15.500" r="2.500" fill="white"/>"#
        }
        Kind::Pdf => {
            r#"<path d="M4.500 19.500c4-2.500 8.500-10.500 7.700-14.500-.3-1.300-2-1.200-2 .4 0 4.600 4.600 10.400 9 10.300 1.600 0 1.500-1.700 0-2-3.700-.7-10.600 1.200-14.200 3.500-1.500 1-1.400 2.900-.5 2.300z"/>"#
        }
        Kind::Document => r#"<path d="M4 5.500h16M4 10h16M4 14.500h16M4 19h9"/>"#,
        Kind::Sheet => {
            r#"<rect x="3.500" y="4.500" width="17" height="15" rx="1.800"/><path d="M3.500 9.500h17M3.500 14.500h17M10 4.500v15"/>"#
        }
        Kind::Slides => {
            r#"<path d="M12 12V3.500A8.500 8.500 0 1 0 20.500 12z"/><path d="M15.500 8.500V3.800a8 8 0 0 1 4.700 4.700z" fill="white"/>"#
        }
        Kind::Archive => {
            r#"<path d="M12 2v2.500M12 7v2.500"/><rect x="8.700" y="12.500" width="6.600" height="8" rx="1.500"/><path d="M12 16v1.500"/>"#
        }
        Kind::Code => r#"<path d="m7.500 7-5 5 5 5M16.500 7l5 5-5 5M13.700 5l-3.400 14"/>"#,
        Kind::Text => r#"<path d="M4 7h16M4 12h16M4 17h10"/>"#,
        Kind::Font => r#"<path d="M4.500 19.500 12 4.500l7.500 15M7.500 14h9"/>"#,
        Kind::Disk => r#"<circle cx="12" cy="12" r="9"/><circle cx="12" cy="12" r="2.500"/>"#,
        Kind::Package => r#"<path d="m12 3 8.500 4.500v9L12 21l-8.500-4.500v-9zM3.800 7.700 12 12l8.200-4.300M12 12v9"/>"#,
        Kind::Program => {
            r#"<rect x="2.500" y="4.500" width="19" height="15" rx="2.500"/><path d="m7 9.500 3 2.500-3 2.500M12.500 15h4.500"/>"#
        }
    }
}

fn between(a: Rgb, b: Rgb, t: f32) -> Rgb {
    std::array::from_fn(|i| (f32::from(a[i]) + (f32::from(b[i]) - f32::from(a[i])) * t).round() as u8)
}

/// The view from the first page: hills in the accent colour, with the sun
/// where it is at this hour, or the moon and stars. Quiet to the left, where
/// there are words on it.
pub fn view_out(size: (f32, f32), radius: f32, card: Rgb, accent: Rgb, dark: bool, hour: i8) -> Handle {
    use std::fmt::Write;
    // Only the last one is kept: there is one for every width of the window
    type Key = (u32, u32, u32, Rgb, Rgb, bool, i8);
    static LAST: Mutex<Option<(Key, Handle)>> = Mutex::new(None);
    let (w, h) = (size.0.round().max(1.0), size.1.round().max(1.0));
    let key = (w as u32, h as u32, radius as u32, card, accent, dark, hour);
    let mut last = LAST.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
    if let Some((_, handle)) = last.as_ref().filter(|(k, _)| *k == key) {
        return handle.clone();
    }
    let ink = |t: f32| hex(between(card, accent, t));
    let (sky, hills) = if dark { ([0.10, 0.42], [0.52, 0.38, 0.25]) } else { ([0.12, 0.34], [0.42, 0.58, 0.76]) };
    let mut s = format!(
        r#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 {w} {h}"><defs><clipPath id="c"><rect width="{w}" height="{h}" rx="{radius}"/></clipPath>
<linearGradient id="s" x1="0" y1="0" x2="1" y2=".25"><stop offset=".15" stop-color="{}"/><stop offset="1" stop-color="{}"/></linearGradient>
<radialGradient id="r"><stop offset="0" stop-color="white" stop-opacity=".42"/><stop offset=".35" stop-color="white" stop-opacity=".13"/><stop offset="1" stop-color="white" stop-opacity="0"/></radialGradient></defs>
<g clip-path="url(#c)"><rect width="{w}" height="{h}" fill="url(#s)"/>"#,
        ink(sky[0]),
        ink(sky[1]),
    );
    let night = !(5..21).contains(&hour);
    // Up in the east at five, highest at one, down at nine
    let day = ((f32::from(hour) - 5.0) / 16.0).clamp(0.0, 1.0);
    let (x, y) =
        if night { (0.80 * w, 0.27 * h) } else { ((0.62 + 0.30 * day) * w, h * (0.56 - 0.32 * (day * std::f32::consts::PI).sin())) };
    let _ = write!(s, r#"<circle cx="{x}" cy="{y}" r="{}" fill="url(#r)"/>"#, h * 0.62);
    if night {
        for i in 0..34_u32 {
            // Scattered, but the same every time
            let (a, b) = (i.wrapping_mul(2_654_435_761) >> 12, i.wrapping_mul(1_597_334_677) >> 10);
            let (sx, sy) = ((0.38 + 0.62 * (a % 1000) as f32 / 1000.0) * w, (b % 1000) as f32 / 1000.0 * h * 0.55);
            let _ = write!(
                s,
                r#"<circle cx="{sx:.1}" cy="{sy:.1}" r="{:.2}" fill="white" opacity="{:.2}"/>"#,
                0.5 + (a % 7) as f32 * 0.12,
                0.25 + (b % 5) as f32 * 0.13
            );
        }
        let r = h * 0.105;
        let _ = write!(
            s,
            r#"<path d="M{:.1} {:.1}a{r:.1} {r:.1} 0 1 0 {:.1} {:.1} {:.1} {:.1} 0 0 1 {:.1} {:.1}z" fill="white" opacity=".92"/>"#,
            x,
            y - r,
            r,
            r * 1.12,
            r * 0.92,
            r * 0.92,
            -r,
            -r * 1.12
        );
    } else {
        let _ = write!(s, r##"<circle cx="{x}" cy="{y}" r="{}" fill="#fffaf0" opacity=".95"/>"##, h * 0.092);
    }
    for (i, t) in hills.into_iter().enumerate() {
        let k = i as f32;
        let (base, a, b) = (0.60 + 0.145 * k, 0.105 - 0.018 * k, 0.040 - 0.006 * k);
        let _ = write!(s, r#"<path d="M0 {h}"#);
        let mut px = 0.0;
        while px <= w + 6.0 {
            let u = px / 1000.0;
            let up = a * (u * (7.1 + 1.9 * k) + 1.3 + 2.1 * k).sin() + b * (u * (17.3 + 4.1 * k) + 0.7 * k).sin();
            let low = 0.17 * (1.0 - px / w).powi(2);
            let _ = write!(s, "L{px:.0} {:.1}", h * (base - up + low));
            px += 6.0;
        }
        let _ = write!(s, r#"L{w} {h}z" fill="{}"/>"#, ink(t));
    }
    s.push_str("</g></svg>");
    let handle = Handle::from_memory(s.into_bytes());
    *last = Some((key, handle.clone()));
    handle
}

/// Where there is nothing: the same hills in a round window, quiet enough
/// for a sign to stand on them.
pub fn nowhere(card: Rgb, accent: Rgb, dark: bool) -> Handle {
    cached(format!("nowhere{card:?}{accent:?}{dark}"), || {
        let ink = |t: f32| hex(between(card, accent, t));
        let t = if dark { [0.07, 0.17, 0.13, 0.22] } else { [0.12, 0.24, 0.34, 0.45] };
        format!(
            r#"{OPEN}<defs><clipPath id="c"><circle cx="48" cy="48" r="42"/></clipPath></defs>
<g clip-path="url(#c)"><rect width="96" height="96" fill="{}"/><circle cx="71" cy="23" r="5" fill="{}"/>
<path d="M0 66c14-11 26-11 40-3s34 5 56-7v40H0z" fill="{}"/><path d="M0 78c20-7 34-4 50 0s30 2 46-4v22H0z" fill="{}"/></g>
<g fill="{}"><circle cx="11" cy="20" r="1.600"/><circle cx="87" cy="17" r="2.200"/><circle cx="92" cy="70" r="1.500"/><circle cx="5" cy="62" r="1.200"/></g></svg>"#,
            ink(t[0]),
            ink(t[3] + 0.18),
            ink(t[1]),
            ink(t[2]),
            ink(t[3] + 0.10),
        )
    })
}

/// How full something is, as a ring.
pub fn ring(part: f32, color: Rgb, rest: Rgb) -> Handle {
    let full = (part.clamp(0.0, 1.0) * 200.0).round() / 200.0;
    cached(format!("ring{full}{color:?}{rest:?}"), || {
        let round = 2.0 * std::f32::consts::PI * 42.0;
        format!(
            r#"{OPEN}<g fill="none" stroke-width="7.500" stroke-linecap="round"><circle cx="48" cy="48" r="42" stroke="{}"/><circle cx="48" cy="48" r="42" stroke="{}" stroke-dasharray="{} {round}" transform="rotate(-90 48 48)"/></g></svg>"#,
            hex(rest),
            hex(color),
            round * full
        )
    })
}

/// A sign of the interface, in the colour of the text around it.
pub fn icon(name: &'static str, size: u16) -> cosmic::widget::icon::Icon {
    static MADE: LazyLock<Mutex<HashMap<&'static str, cosmic::widget::icon::Handle>>> = LazyLock::new(Mutex::default);
    let mut made = MADE.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
    if let Some(h) = made.get(name) {
        return cosmic::widget::icon::icon(h.clone()).size(size);
    }
    let Some(svg) = crate::icons::svg(name) else {
        return cosmic::widget::icon::from_name(name).size(size).icon();
    };
    let h = cosmic::widget::icon::from_svg_bytes(svg.into_bytes()).symbolic(true);
    made.insert(name, h.clone());
    cosmic::widget::icon::icon(h).size(size)
}

#[cfg(test)]
mod tests {
    use super::*;
    use cosmic::iced::core::svg::Data;

    /// Written to target/ikoner to look at.
    #[test]
    fn writes_every_icon() {
        let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("target/ikoner");
        std::fs::create_dir_all(&dir).unwrap();
        let save = |name: String, h: Handle| {
            let Data::Bytes(b) = h.data() else { panic!() };
            assert!(std::str::from_utf8(b).unwrap().ends_with("</svg>"));
            std::fs::write(dir.join(name + ".svg"), b).unwrap();
        };
        let teal = [0x5A, 0xB4, 0xC8];
        save("back".into(), folder_back(teal));
        save("front-none".into(), folder_front(teal, None, false));
        save("front-low".into(), folder_front(teal, None, true));
        for r in [
            Role::Home,
            Role::Desktop,
            Role::Documents,
            Role::Downloads,
            Role::Music,
            Role::Pictures,
            Role::Videos,
            Role::Public,
            Role::Templates,
        ] {
            save(format!("front-{r:?}"), folder_front(teal, Some(r), false));
        }
        for k in [
            Kind::Image,
            Kind::Video,
            Kind::Audio,
            Kind::Pdf,
            Kind::Document,
            Kind::Sheet,
            Kind::Slides,
            Kind::Archive,
            Kind::Code,
            Kind::Text,
            Kind::Font,
            Kind::Disk,
            Kind::Package,
            Kind::Program,
            Kind::Other,
        ] {
            save(format!("file-{k:?}"), file(k));
        }
    }

    #[test]
    fn tones() {
        assert_eq!(tone([100, 100, 100], 1.0), [255; 3]);
        assert_eq!(tone([100, 100, 100], -1.0), [0; 3]);
        assert_eq!(tone([10, 20, 30], 0.0), [10, 20, 30]);
    }
}
