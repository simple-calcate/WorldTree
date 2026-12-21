use ely_gpui_component::theme::Palette;
use gpui::{Hsla, rgb, rgba};

pub const HEX_CANVAS_BG: u32 = 0xf8f6f0;
pub const HEX_CANVAS_DOT: u32 = 0xe2e8f0;
pub const CANVAS_DOT_SPACING: f32 = 24.0;

pub const HEX_SURFACE: u32 = 0xf9f9ff;
pub const HEX_PANEL: u32 = 0xffffff;
pub const HEX_SUNKEN: u32 = 0xf0f3ff;
pub const HEX_SURFACE_HIGH: u32 = 0xdee8ff;
pub const HEX_SURFACE_HIGHEST: u32 = 0xd8e3fb;

pub const HEX_BORDER: u32 = 0xe2e8f0;
pub const HEX_BORDER_STRONG: u32 = 0xcbd5e1;

pub const HEX_PRIMARY: u32 = 0x1b365d;
pub const HEX_PRIMARY_DEEP: u32 = 0x002046;
pub const HEX_PRIMARY_TINT: u32 = 0xeff6ff;

pub const HEX_ANCHOR: u32 = 0x134e4a;
pub const HEX_ANCHOR_MID: u32 = 0x316763;
pub const HEX_ANCHOR_TINT: u32 = 0xf0fdf4;
pub const HEX_ANCHOR_FIXED: u32 = 0xb5ede7;

pub const HEX_ERROR: u32 = 0xbe123c;
pub const HEX_ERROR_DEEP: u32 = 0xba1a1a;
pub const HEX_ERROR_TINT: u32 = 0xfff1f2;
pub const HEX_ERROR_CONTAINER: u32 = 0xffdad6;

pub const HEX_WARNING: u32 = 0xb45309;
pub const HEX_WARNING_TINT: u32 = 0xfffbeb;

pub const HEX_TEXT_PRIMARY: u32 = 0x111c2d;
pub const HEX_TEXT_SECONDARY: u32 = 0x44474e;
pub const HEX_TEXT_SUBTLE: u32 = 0x74777f;

pub const FONT_HEADLINE: &str = "Newsreader";
pub const FONT_UI: &str = "Inter";
pub const FONT_MONO: &str = "JetBrains Mono";

pub const RADIUS_PANEL: f32 = 4.0;
pub const RADIUS_OVERLAY: f32 = 8.0;

#[inline]
pub fn color(hex: u32) -> Hsla {
    rgb(hex).into()
}

pub fn worldtree_light_palette() -> Palette {
    let mut p = Palette::light(false);
    p.bg = color(HEX_SURFACE);
    p.surface = color(HEX_PANEL);
    p.sunken = color(HEX_SUNKEN);
    p.overlay = color(HEX_PANEL);
    p.hover = color(0xeef2ff);
    p.active = color(HEX_SURFACE_HIGH);
    p.border = color(HEX_BORDER);
    p.border_strong = color(HEX_BORDER_STRONG);
    p.fg = color(HEX_TEXT_PRIMARY);
    p.fg_muted = color(HEX_TEXT_SECONDARY);
    p.fg_subtle = color(HEX_TEXT_SUBTLE);
    p.fg_disabled = color(0x94a3b8);
    p.accent = color(HEX_PRIMARY);
    p.accent_hover = color(HEX_PRIMARY_DEEP);
    p.on_accent = color(0xffffff);
    p.focus = color(HEX_PRIMARY);
    p.link = color(HEX_PRIMARY);
    p.selection = rgba(0x1b365d28).into();
    p.success = color(HEX_ANCHOR_MID);
    p.success_subtle = color(HEX_ANCHOR_TINT);
    p.warning = color(HEX_WARNING);
    p.warning_subtle = color(HEX_WARNING_TINT);
    p.danger = color(HEX_ERROR);
    p.danger_subtle = color(HEX_ERROR_TINT);
    p.info = color(HEX_PRIMARY);
    p.info_subtle = color(HEX_PRIMARY_TINT);
    p.backdrop = rgba(0x111c2d48).into();
    p.tooltip_bg = color(HEX_PRIMARY_DEEP);
    p.tooltip_fg = color(0xffffff);
    p.paper = color(HEX_CANVAS_BG);
    p.ink = color(HEX_TEXT_PRIMARY);
    p
}
