//! Which tray asset to show (`DESIGN.md` 3b). Pure: state in, bytes out.
//!
//! * macOS gets black-and-alpha template icons (the menu bar tints them) and
//!   the count as the tray title text; a template cannot carry a colour badge.
//! * Windows and Linux get the dark-panel glyph (light strokes, the default
//!   for Win 11 and most Linux panels) or the light-panel glyph, picked by
//!   the OS theme. The count is a badge cut into the ring, `9+` above nine.
//! * Error beats the count and shows the red "!" badge. Offline shows no
//!   badge. Inbox zero shows the check, never a `0`.
//! * Sync is eight frames of a rotating ring, played while a run is going.

use super::tray_assets as a;

/// The OS panel the tray sits on; picks the glyph colour.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Panel {
    /// A dark panel: the light glyph (the default).
    Dark,
    /// A light panel: the dark glyph.
    Light,
}

/// Where the icon is drawn.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Platform {
    Mac,
    Other,
}

impl Platform {
    pub fn current() -> Self {
        if cfg!(target_os = "macos") {
            Self::Mac
        } else {
            Self::Other
        }
    }
}

/// How the app stands, apart from the count.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum TrayStatus {
    #[default]
    Ok,
    /// No network: cached data, no badge.
    Offline,
    /// gh is not installed or not signed in: the "!" badge.
    Error,
}

/// An icon to set on the tray.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct TrayAsset {
    pub png: &'static [u8],
    /// macOS only: the system tints it.
    pub template: bool,
}

/// Number of frames in the sync loop.
pub const SYNC_FRAMES: u8 = 8;

/// Index into a `[_; 10]` badge table: 1 to 9, then 9+ (index 9).
fn badge_index(count: u32) -> usize {
    count.clamp(1, 10) as usize - 1
}

/// The tray icon for `status` and the Needs-me `count`. `frame` is the sync
/// frame while a run is going; it wins over everything, and the caller shows
/// the status again when the loop stops.
pub fn tray_asset(
    platform: Platform,
    panel: Panel,
    status: TrayStatus,
    count: u32,
    frame: Option<u8>,
) -> TrayAsset {
    let dark = panel == Panel::Dark;
    if platform == Platform::Mac {
        let png = match (frame, status) {
            (Some(f), _) => a::MAC_SYNC[(f % SYNC_FRAMES) as usize],
            (None, TrayStatus::Error) => a::MAC_ERROR,
            (None, TrayStatus::Offline) => a::MAC_OFFLINE,
            (None, TrayStatus::Ok) if count == 0 => a::MAC_ZERO,
            (None, TrayStatus::Ok) => a::MAC_NEEDS,
        };
        return TrayAsset {
            png,
            template: true,
        };
    }
    let pick = |d: &'static [u8], l: &'static [u8]| if dark { d } else { l };
    let png = match (frame, status) {
        (Some(f), _) => {
            let i = (f % SYNC_FRAMES) as usize;
            pick(a::DARK_SYNC[i], a::LIGHT_SYNC[i])
        }
        (None, TrayStatus::Error) => pick(a::DARK_ERROR, a::LIGHT_ERROR),
        (None, TrayStatus::Offline) => pick(a::DARK_OFFLINE, a::LIGHT_OFFLINE),
        (None, TrayStatus::Ok) if count == 0 => pick(a::DARK_ZERO, a::LIGHT_ZERO),
        (None, TrayStatus::Ok) => {
            let i = badge_index(count);
            pick(a::DARK_COUNT[i], a::LIGHT_COUNT[i])
        }
    };
    TrayAsset {
        png,
        template: false,
    }
}

/// The macOS menu-bar text next to the icon: the count, `9+` above nine; none at
/// zero, offline or error.
pub fn tray_title(platform: Platform, status: TrayStatus, count: u32) -> Option<String> {
    if platform != Platform::Mac || status != TrayStatus::Ok || count == 0 {
        return None;
    }
    Some(if count > 9 {
        "9+".into()
    } else {
        count.to_string()
    })
}

/// The Windows taskbar overlay (shown while the window is open): the count, or
/// the error badge; none at zero or offline.
pub fn overlay_png(status: TrayStatus, count: u32) -> Option<&'static [u8]> {
    match status {
        TrayStatus::Error => Some(a::OVERLAY_ERROR),
        TrayStatus::Offline => None,
        TrayStatus::Ok if count == 0 => None,
        TrayStatus::Ok => Some(a::OVERLAY_COUNT[badge_index(count)]),
    }
}

/// The macOS dock badge text: the count; none at zero, offline or error.
pub fn dock_label(status: TrayStatus, count: u32) -> Option<String> {
    (status == TrayStatus::Ok && count > 0).then(|| {
        if count > 9 {
            "9+".into()
        } else {
            count.to_string()
        }
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::PathBuf;

    fn design(rel: &str) -> Vec<u8> {
        std::fs::read(
            PathBuf::from(env!("CARGO_MANIFEST_DIR"))
                .join("../design/logo")
                .join(rel),
        )
        .unwrap()
    }

    fn other(panel: Panel, status: TrayStatus, count: u32, frame: Option<u8>) -> TrayAsset {
        tray_asset(Platform::Other, panel, status, count, frame)
    }

    #[test]
    fn zero_is_the_check_and_never_a_number() {
        assert_eq!(
            other(Panel::Dark, TrayStatus::Ok, 0, None).png,
            design("tray/dark-panel/png/tray-zero-32.png")
        );
        assert_eq!(
            other(Panel::Light, TrayStatus::Ok, 0, None).png,
            design("tray/light-panel/png/tray-zero-32.png")
        );
    }

    #[test]
    fn counts_pick_a_badge_and_cap_at_nine_plus() {
        for n in 1..=9u32 {
            assert_eq!(
                other(Panel::Dark, TrayStatus::Ok, n, None).png,
                design(&format!("tray/dark-panel/png/tray-needs-{n}-32.png")),
                "count {n}"
            );
        }
        let nine_plus = design("tray/dark-panel/png/tray-needs-9plus-32.png");
        assert_eq!(other(Panel::Dark, TrayStatus::Ok, 10, None).png, nine_plus);
        assert_eq!(other(Panel::Dark, TrayStatus::Ok, 400, None).png, nine_plus);
    }

    #[test]
    fn the_panel_theme_picks_the_glyph_colour() {
        assert_ne!(
            other(Panel::Dark, TrayStatus::Ok, 3, None).png,
            other(Panel::Light, TrayStatus::Ok, 3, None).png
        );
    }

    #[test]
    fn error_beats_the_count_and_offline_has_no_badge() {
        let err = other(Panel::Dark, TrayStatus::Error, 5, None).png;
        assert_eq!(err, design("tray/dark-panel/png/tray-error-badge-32.png"));
        let off = other(Panel::Dark, TrayStatus::Offline, 5, None).png;
        assert_eq!(off, design("tray/dark-panel/png/tray-offline-32.png"));
        assert_ne!(off, other(Panel::Dark, TrayStatus::Ok, 5, None).png);
    }

    #[test]
    fn sync_frames_loop_through_eight() {
        let f0 = other(Panel::Dark, TrayStatus::Ok, 2, Some(0)).png;
        assert_eq!(f0, design("tray/dark-panel/png/tray-sync-0-32.png"));
        assert_eq!(other(Panel::Dark, TrayStatus::Ok, 2, Some(8)).png, f0);
        assert_ne!(other(Panel::Dark, TrayStatus::Ok, 2, Some(1)).png, f0);
    }

    #[test]
    fn macos_uses_templates_and_the_count_goes_in_the_title() {
        let z = tray_asset(Platform::Mac, Panel::Dark, TrayStatus::Ok, 0, None);
        assert!(z.template);
        assert_eq!(z.png, design("tray/macos/tray-zeroTemplate@2x.png"));
        let n = tray_asset(Platform::Mac, Panel::Light, TrayStatus::Ok, 4, None);
        assert_eq!(n.png, design("tray/macos/tray-needsTemplate@2x.png"));
        assert_eq!(
            tray_title(Platform::Mac, TrayStatus::Ok, 4).as_deref(),
            Some("4")
        );
        assert_eq!(
            tray_title(Platform::Mac, TrayStatus::Ok, 12).as_deref(),
            Some("9+")
        );
        assert_eq!(tray_title(Platform::Mac, TrayStatus::Ok, 0), None);
        assert_eq!(tray_title(Platform::Mac, TrayStatus::Error, 3), None);
        assert_eq!(tray_title(Platform::Other, TrayStatus::Ok, 3), None);
    }

    #[test]
    fn overlay_and_dock_follow_the_badge_rules() {
        assert_eq!(overlay_png(TrayStatus::Ok, 0), None);
        assert_eq!(overlay_png(TrayStatus::Offline, 3), None);
        assert_eq!(
            overlay_png(TrayStatus::Ok, 3).unwrap(),
            design("overlay/overlay-3-32.png")
        );
        assert_eq!(
            overlay_png(TrayStatus::Ok, 30).unwrap(),
            design("overlay/overlay-9plus-32.png")
        );
        assert_eq!(
            overlay_png(TrayStatus::Error, 3).unwrap(),
            design("overlay/overlay-error-32.png")
        );
        assert_eq!(dock_label(TrayStatus::Ok, 3).as_deref(), Some("3"));
        assert_eq!(dock_label(TrayStatus::Ok, 0), None);
        assert_eq!(dock_label(TrayStatus::Error, 3), None);
    }
}
