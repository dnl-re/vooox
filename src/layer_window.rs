//! Layer-shell setup for the dictation overlay.
//!
//! Wayland clients cannot position their own windows, and a normal toplevel
//! would take keyboard focus away from whatever the user is dictating into.
//! `wlr-layer-shell` solves both: the surface is anchored by the compositor
//! and can opt out of keyboard focus entirely.

use gtk4::ApplicationWindow;
use gtk4_layer_shell::{Edge, KeyboardMode, Layer, LayerShell};

/// Distance from the bottom screen edge, in logical pixels.
const BOTTOM_MARGIN: i32 = 48;

/// Turn `window` into an overlay layer surface anchored bottom-center.
/// Must be called before the window is first presented.
pub fn init_overlay(window: &ApplicationWindow) {
    window.init_layer_shell();
    window.set_layer(Layer::Overlay);
    window.set_namespace(Some("vooox"));

    // Anchoring to the bottom edge only centers us horizontally: with neither
    // left nor right anchored, the compositor centers the surface on that axis.
    window.set_anchor(Edge::Bottom, true);
    window.set_anchor(Edge::Top, false);
    window.set_anchor(Edge::Left, false);
    window.set_anchor(Edge::Right, false);
    window.set_margin(Edge::Bottom, BOTTOM_MARGIN);

    window.set_keyboard_mode(KeyboardMode::None);
}

/// Icon mode never needs the keyboard; window mode has an editable transcript,
/// so it accepts focus once the user actually clicks into it.
pub fn set_editable(window: &ApplicationWindow, editable: bool) {
    let mode = if editable {
        KeyboardMode::OnDemand
    } else {
        KeyboardMode::None
    };
    window.set_keyboard_mode(mode);
}
