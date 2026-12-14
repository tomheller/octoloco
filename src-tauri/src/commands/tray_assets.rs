//! Generated from `design/logo/tray` and `design/logo/overlay` (DESIGN.md 3b);
//! every PNG is the design asset, copied unchanged to `icons/tray/`.

pub const DARK_ZERO: &[u8] = include_bytes!("../../icons/tray/dark-panel/tray-zero-32.png");
pub const DARK_DOT: &[u8] = include_bytes!("../../icons/tray/dark-panel/tray-needs-dot-32.png");
pub const DARK_ERROR: &[u8] = include_bytes!("../../icons/tray/dark-panel/tray-error-badge-32.png");
pub const DARK_OFFLINE: &[u8] = include_bytes!("../../icons/tray/dark-panel/tray-offline-32.png");
/// Needs-me count badges: 1 to 9, then 9+.
pub const DARK_COUNT: [&[u8]; 10] = [
    include_bytes!("../../icons/tray/dark-panel/tray-needs-1-32.png"),
    include_bytes!("../../icons/tray/dark-panel/tray-needs-2-32.png"),
    include_bytes!("../../icons/tray/dark-panel/tray-needs-3-32.png"),
    include_bytes!("../../icons/tray/dark-panel/tray-needs-4-32.png"),
    include_bytes!("../../icons/tray/dark-panel/tray-needs-5-32.png"),
    include_bytes!("../../icons/tray/dark-panel/tray-needs-6-32.png"),
    include_bytes!("../../icons/tray/dark-panel/tray-needs-7-32.png"),
    include_bytes!("../../icons/tray/dark-panel/tray-needs-8-32.png"),
    include_bytes!("../../icons/tray/dark-panel/tray-needs-9-32.png"),
    include_bytes!("../../icons/tray/dark-panel/tray-needs-9plus-32.png"),
];
pub const DARK_SYNC: [&[u8]; 8] = [
    include_bytes!("../../icons/tray/dark-panel/tray-sync-0-32.png"),
    include_bytes!("../../icons/tray/dark-panel/tray-sync-1-32.png"),
    include_bytes!("../../icons/tray/dark-panel/tray-sync-2-32.png"),
    include_bytes!("../../icons/tray/dark-panel/tray-sync-3-32.png"),
    include_bytes!("../../icons/tray/dark-panel/tray-sync-4-32.png"),
    include_bytes!("../../icons/tray/dark-panel/tray-sync-5-32.png"),
    include_bytes!("../../icons/tray/dark-panel/tray-sync-6-32.png"),
    include_bytes!("../../icons/tray/dark-panel/tray-sync-7-32.png"),
];

pub const LIGHT_ZERO: &[u8] = include_bytes!("../../icons/tray/light-panel/tray-zero-32.png");
pub const LIGHT_DOT: &[u8] = include_bytes!("../../icons/tray/light-panel/tray-needs-dot-32.png");
pub const LIGHT_ERROR: &[u8] =
    include_bytes!("../../icons/tray/light-panel/tray-error-badge-32.png");
pub const LIGHT_OFFLINE: &[u8] = include_bytes!("../../icons/tray/light-panel/tray-offline-32.png");
/// Needs-me count badges: 1 to 9, then 9+.
pub const LIGHT_COUNT: [&[u8]; 10] = [
    include_bytes!("../../icons/tray/light-panel/tray-needs-1-32.png"),
    include_bytes!("../../icons/tray/light-panel/tray-needs-2-32.png"),
    include_bytes!("../../icons/tray/light-panel/tray-needs-3-32.png"),
    include_bytes!("../../icons/tray/light-panel/tray-needs-4-32.png"),
    include_bytes!("../../icons/tray/light-panel/tray-needs-5-32.png"),
    include_bytes!("../../icons/tray/light-panel/tray-needs-6-32.png"),
    include_bytes!("../../icons/tray/light-panel/tray-needs-7-32.png"),
    include_bytes!("../../icons/tray/light-panel/tray-needs-8-32.png"),
    include_bytes!("../../icons/tray/light-panel/tray-needs-9-32.png"),
    include_bytes!("../../icons/tray/light-panel/tray-needs-9plus-32.png"),
];
pub const LIGHT_SYNC: [&[u8]; 8] = [
    include_bytes!("../../icons/tray/light-panel/tray-sync-0-32.png"),
    include_bytes!("../../icons/tray/light-panel/tray-sync-1-32.png"),
    include_bytes!("../../icons/tray/light-panel/tray-sync-2-32.png"),
    include_bytes!("../../icons/tray/light-panel/tray-sync-3-32.png"),
    include_bytes!("../../icons/tray/light-panel/tray-sync-4-32.png"),
    include_bytes!("../../icons/tray/light-panel/tray-sync-5-32.png"),
    include_bytes!("../../icons/tray/light-panel/tray-sync-6-32.png"),
    include_bytes!("../../icons/tray/light-panel/tray-sync-7-32.png"),
];

pub const MAC_ZERO: &[u8] = include_bytes!("../../icons/tray/macos/tray-zeroTemplate@2x.png");
pub const MAC_NEEDS: &[u8] = include_bytes!("../../icons/tray/macos/tray-needsTemplate@2x.png");
pub const MAC_ERROR: &[u8] = include_bytes!("../../icons/tray/macos/tray-errorTemplate@2x.png");
pub const MAC_OFFLINE: &[u8] = include_bytes!("../../icons/tray/macos/tray-offlineTemplate@2x.png");
pub const MAC_SYNC: [&[u8]; 8] = [
    include_bytes!("../../icons/tray/macos/tray-sync-0Template@2x.png"),
    include_bytes!("../../icons/tray/macos/tray-sync-1Template@2x.png"),
    include_bytes!("../../icons/tray/macos/tray-sync-2Template@2x.png"),
    include_bytes!("../../icons/tray/macos/tray-sync-3Template@2x.png"),
    include_bytes!("../../icons/tray/macos/tray-sync-4Template@2x.png"),
    include_bytes!("../../icons/tray/macos/tray-sync-5Template@2x.png"),
    include_bytes!("../../icons/tray/macos/tray-sync-6Template@2x.png"),
    include_bytes!("../../icons/tray/macos/tray-sync-7Template@2x.png"),
];

/// Windows taskbar overlay: 1 to 9, then 9+.
pub const OVERLAY_COUNT: [&[u8]; 10] = [
    include_bytes!("../../icons/tray/overlay/overlay-1-32.png"),
    include_bytes!("../../icons/tray/overlay/overlay-2-32.png"),
    include_bytes!("../../icons/tray/overlay/overlay-3-32.png"),
    include_bytes!("../../icons/tray/overlay/overlay-4-32.png"),
    include_bytes!("../../icons/tray/overlay/overlay-5-32.png"),
    include_bytes!("../../icons/tray/overlay/overlay-6-32.png"),
    include_bytes!("../../icons/tray/overlay/overlay-7-32.png"),
    include_bytes!("../../icons/tray/overlay/overlay-8-32.png"),
    include_bytes!("../../icons/tray/overlay/overlay-9-32.png"),
    include_bytes!("../../icons/tray/overlay/overlay-9plus-32.png"),
];
pub const OVERLAY_ERROR: &[u8] = include_bytes!("../../icons/tray/overlay/overlay-error-32.png");
