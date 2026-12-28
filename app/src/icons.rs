//! 图标描述符到 CPUI 图标的映射与 SVG 图标加载（见 docs/cpui-refactor-261220/cpui-icon-mapping.md）。
//!
//! `assets/icons/` 下每个图标一个独立 SVG 文件，由 `build.rs` 生成名称到文件内容的表；
//! 新接口把 SVG 按目标颜色和物理像素尺寸光栅化成 `Bitmap` 并缓存，返回 `IconSource`。

use std::collections::HashMap;
use std::sync::{LazyLock, Mutex};

use contracts::IconDescriptor;
use cpui::{Bitmap, Color, IconName, IconSource, Ui};

include!(concat!(env!("OUT_DIR"), "/icon_assets.rs"));

#[derive(Clone, Debug, PartialEq, Eq, Hash)]
struct IconKey {
    name: String,
    color: [u8; 4],
    px: u32,
    /// 左下角叠加的角标名；无角标为空。
    badge: Option<String>,
}

static ICON_CACHE: LazyLock<Mutex<HashMap<IconKey, Bitmap>>> =
    LazyLock::new(|| Mutex::new(HashMap::new()));

fn color_bytes(color: Color) -> [u8; 4] {
    let channel = |value: f32| (value.clamp(0.0, 1.0) * 255.0).round() as u8;
    [
        channel(color.r),
        channel(color.g),
        channel(color.b),
        channel(color.a),
    ]
}

/// 逻辑尺寸乘以显示缩放（Retina 用 2 或 3），钳到 8–256 物理像素。
fn pixel_side(logical_size: f32, scale: f32) -> u32 {
    let size = if logical_size.is_finite() && logical_size > 0.0 {
        logical_size
    } else {
        16.0
    };
    let scale = if scale.is_finite() && scale > 0.0 {
        scale
    } else {
        1.0
    };
    (size * scale).round().clamp(8.0, 256.0) as u32
}

fn rasterize(svg: &str, color: Color, px: u32) -> Option<Bitmap> {
    let [r, g, b, a] = color_bytes(color);
    let hex = format!("#{r:02x}{g:02x}{b:02x}");
    let mut painted = if a < 255 {
        let opacity = f32::from(a) / 255.0;
        svg.replacen(
            "stroke=\"currentColor\"",
            &format!("stroke=\"{hex}\" stroke-opacity=\"{opacity}\""),
            1,
        )
    } else {
        svg.to_owned()
    };
    painted = painted.replace("currentColor", &hex);
    let tree = usvg::Tree::from_str(&painted, &usvg::Options::default()).ok()?;
    let mut pixmap = tiny_skia::Pixmap::new(px, px)?;
    let side = tree.size().width().max(tree.size().height());
    if side <= 0.0 {
        return None;
    }
    let scale = px as f32 / side;
    resvg::render(
        &tree,
        tiny_skia::Transform::from_scale(scale, scale),
        &mut pixmap.as_mut(),
    );
    let mut rgba = Vec::with_capacity((px as usize) * (px as usize) * 4);
    for chunk in pixmap.data().as_chunks::<4>().0 {
        let alpha = chunk[3];
        if alpha == 0 {
            rgba.extend_from_slice(&[0, 0, 0, 0]);
        } else {
            let unpremultiply = |channel: u8| -> u8 {
                ((u16::from(channel) * 255 + u16::from(alpha) / 2) / u16::from(alpha)).min(255)
                    as u8
            };
            rgba.extend_from_slice(&[
                unpremultiply(chunk[0]),
                unpremultiply(chunk[1]),
                unpremultiply(chunk[2]),
                alpha,
            ]);
        }
    }
    Bitmap::from_rgba(px, px, rgba)
}

/// 把角标画在 base 左下角，留 2 像素内距；两者都是非预乘 RGBA，按 source-over 混合。
fn composite_badge(base: &Bitmap, badge: &Bitmap) -> Option<Bitmap> {
    let (w, h) = base.size();
    let (bw, bh) = badge.size();
    let mut rgba = base.rgba().to_vec();
    let origin_x = 2.min(w.saturating_sub(bw));
    let origin_y = h.checked_sub(bh + 2)?;
    for y in 0..bh {
        for x in 0..bw {
            let (dst_x, dst_y) = (origin_x + x, origin_y + y);
            if dst_x >= w || dst_y >= h {
                continue;
            }
            let src = ((y * bw + x) * 4) as usize;
            let dst = ((dst_y * w + dst_x) * 4) as usize;
            let sa = u32::from(badge.rgba()[src + 3]);
            if sa == 0 {
                continue;
            }
            let da = u32::from(rgba[dst + 3]);
            let out_a = sa + (da * (255 - sa) + 127) / 255;
            for channel in 0..3 {
                let sc = u32::from(badge.rgba()[src + channel]);
                let dc = u32::from(rgba[dst + channel]);
                let weighted = sc * sa + (dc * da * (255 - sa) + 127) / 255;
                rgba[dst + channel] = ((weighted + out_a / 2) / out_a).min(255) as u8;
            }
            rgba[dst + 3] = out_a.min(255) as u8;
        }
    }
    Bitmap::from_rgba(w, h, rgba)
}

fn cached_icon(name: &str, color: Color, px: u32, badge: Option<&str>) -> Option<Bitmap> {
    let svg = svg_for(name)?;
    let key = IconKey {
        name: name.to_owned(),
        color: color_bytes(color),
        px,
        badge: badge.map(str::to_owned),
    };
    if let Some(bitmap) = ICON_CACHE
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner())
        .get(&key)
    {
        return Some(bitmap.clone());
    }
    let mut bitmap = rasterize(svg, color, px)?;
    if let Some(badge) = badge {
        let badge_side = ((px * 3) / 8).max(8);
        if let Some(badge_svg) = svg_for(badge) {
            if let Some(badge_bitmap) = rasterize(badge_svg, Color::hex(0xffffff), badge_side) {
                if let Some(composed) = composite_badge(&bitmap, &badge_bitmap) {
                    bitmap = composed;
                }
            }
        }
    }
    ICON_CACHE
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner())
        .insert(key, bitmap.clone());
    Some(bitmap)
}

/// 按名称取图标资产（`assets/icons/<name>.svg` 的原文）；未知名称返回 `None`。
pub fn icon_svg(name: &str) -> Option<&'static str> {
    svg_for(name)
}

/// 把独立 SVG 图标按颜色与物理像素尺寸光栅化并缓存；未知名称返回 `None`。
///
/// `logical_size` 是图标的逻辑边长，`scale` 是显示器缩放（Retina 用 2 或 3）。
pub fn icon_source(name: &str, color: Color, logical_size: f32, scale: f32) -> Option<IconSource> {
    cached_icon(name, color, pixel_side(logical_size, scale), None).map(IconSource::Bitmap)
}

/// 同 [`icon_source`]，未知名称回退到 `fallback`，再缺失时回退到 CPUI 内置 `File`。
pub fn icon_source_or(
    name: &str,
    fallback: &str,
    color: Color,
    logical_size: f32,
    scale: f32,
) -> IconSource {
    icon_source_or_badge(name, fallback, color, logical_size, scale, None)
}

fn icon_source_or_badge(
    name: &str,
    fallback: &str,
    color: Color,
    logical_size: f32,
    scale: f32,
    badge: Option<&str>,
) -> IconSource {
    let px = pixel_side(logical_size, scale);
    cached_icon(name, color, px, badge)
        .or_else(|| cached_icon(fallback, color, px, badge))
        .map(IconSource::Bitmap)
        .unwrap_or(IconSource::Named(IconName::File))
}

/// 按字形名加载 SVG 图标；未知字形回退到 `file`。
pub fn glyph_source(name: &str, color: Color, logical_size: f32, scale: f32) -> IconSource {
    icon_source_or(name, "file", color, logical_size, scale)
}

/// 按文件类型 key 直接加载同名 SVG（`<key>.svg`，与通用字形共用一个命名空间）；未知类型回退到 `generic`。
pub fn file_type_source(key: &str, color: Color, logical_size: f32, scale: f32) -> IconSource {
    icon_source_or(key, "generic", color, logical_size, scale)
}

/// 描述符对应的 SVG 资产名与缺省回退名。
fn descriptor_asset(descriptor: &IconDescriptor) -> (&str, &str) {
    match descriptor {
        IconDescriptor::Glyph { name, .. } => (name.as_str(), "file"),
        IconDescriptor::FileType { key, .. } => (key.as_str(), "generic"),
        IconDescriptor::Folder { .. } => ("folder", "file"),
        // `.app` 的真实图标由系统原生图标（AppIcon 位图）提供；加载完成前或取不到时
        // 用通用文件卡片占位。
        IconDescriptor::AppIcon { .. } => ("generic", "file"),
        IconDescriptor::Thumbnail { .. } => ("picture", "file"),
        IconDescriptor::Composite { base, .. } => descriptor_asset(base),
    }
}

/// 把任意 `IconDescriptor` 映射成 SVG 位图图标；`Composite` 在 base 左下角叠加角标。
pub fn icon_for_descriptor_source(
    descriptor: &IconDescriptor,
    color: Color,
    logical_size: f32,
    scale: f32,
) -> IconSource {
    match descriptor {
        IconDescriptor::Composite { base, badge } => {
            let (name, fallback) = descriptor_asset(base);
            icon_source_or_badge(name, fallback, color, logical_size, scale, Some(badge))
        }
        other => {
            let (name, fallback) = descriptor_asset(other);
            icon_source_or(name, fallback, color, logical_size, scale)
        }
    }
}

/// 按当前主题前景色与显示器缩放加载字形图标。
pub fn glyph_for(ui: &Ui<'_>, name: &str, logical_size: f32) -> IconSource {
    glyph_for_color(ui, name, ui.theme().foreground, logical_size)
}

/// 按指定颜色与显示器缩放加载字形图标（用于选中态、次要文字色等）。
pub fn glyph_for_color(ui: &Ui<'_>, name: &str, color: Color, logical_size: f32) -> IconSource {
    glyph_source(name, color, logical_size, ui.scale_factor())
}

/// 按当前主题前景色与显示器缩放加载 `IconDescriptor` 对应的图标。
pub fn descriptor_for(ui: &Ui<'_>, descriptor: &IconDescriptor, logical_size: f32) -> IconSource {
    icon_for_descriptor_source(
        descriptor,
        ui.theme().foreground,
        logical_size,
        ui.scale_factor(),
    )
}

/// 在界面里画一个独立图标（非按钮/侧栏项槽位），位图走 `ui.image`，带无障碍描述。
pub fn show_icon(ui: &mut Ui<'_>, source: &IconSource, size: f32, alt: impl std::fmt::Display) {
    match source {
        IconSource::Bitmap(bitmap) => {
            ui.image(bitmap).size(size, size).alt(alt);
        }
        IconSource::Named(name) => {
            ui.icon(*name).size(size).aria_label(alt);
        }
        _ => {}
    }
}

/// 同 [`show_icon`]，用于纯装饰图标（不朗读）。
pub fn show_icon_decorative(ui: &mut Ui<'_>, source: &IconSource, size: f32) {
    match source {
        IconSource::Bitmap(bitmap) => {
            ui.image(bitmap).size(size, size);
        }
        IconSource::Named(name) => {
            ui.icon(*name).size(size);
        }
        _ => {}
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use contracts::{FolderStyle, ThumbnailFit};

    fn cache_len() -> usize {
        ICON_CACHE
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
            .len()
    }

    #[test]
    fn svg_assets_load_rasterize_and_cache() {
        let glyphs = [
            "arrow-up-right",
            "back",
            "check",
            "chevron-down",
            "chevron-right",
            "close",
            "cloud",
            "columns",
            "copy",
            "copy-path",
            "cut",
            "delete",
            "disk",
            "download",
            "external-drive",
            "eye",
            "eye-off",
            "file",
            "file-text",
            "film",
            "forward",
            "gallery",
            "grid",
            "hard-drive",
            "home",
            "info",
            "layout-dashboard",
            "list",
            "locate",
            "monitor",
            "music",
            "network",
            "open",
            "picture",
            "disc",
            "panel-left-close",
            "panel-right",
            "panel-left-open",
            "paste",
            "pin",
            "pin-off",
            "plus",
            "preview",
            "refresh",
            "rename",
            "search",
            "send",
            "share",
            "airdrop",
            "localsend",
            "shortcut",
            "settings",
            "sort-updown",
            "stopwatch",
            "tag",
            "tree",
            "trash",
            "up",
            "app-window",
            "dropbox",
            "eject",
            "google-drive",
            "icloud",
            "onedrive",
            "pane-layout-single",
            "pane-layout-two-columns",
            "pane-layout-two-rows",
            "pane-layout-three-columns",
            "pane-layout-three-rows",
            "pane-layout-main-left-two-rows-right",
            "pane-layout-main-right-two-rows-left",
            "pane-layout-four-grid",
            "pane-layout-four-columns",
            "pane-layout-four-rows",
            "pane-layout-main-left-three-rows-right",
            "pane-layout-main-right-three-rows-left",
        ];
        for name in glyphs {
            let svg = icon_svg(name).unwrap_or_else(|| panic!("missing glyph svg: {name}"));
            assert!(svg.contains("viewBox=\"0 0 24 24\""), "{name}");
            assert!(svg.contains("currentColor"), "{name}");
        }
        let folder_svg = icon_svg("folder").expect("missing folder svg");
        assert!(folder_svg.contains("viewBox=\"0 0 24 24\""));
        for key in [
            "image",
            "video",
            "audio",
            "pdf",
            "doc",
            "sheet",
            "slide",
            "text",
            "markdown",
            "code",
            "code-cs",
            "code-js",
            "code-ts",
            "code-py",
            "code-java",
            "code-cpp",
            "code-rs",
            "code-json",
            "code-html",
            "code-css",
            "code-sql",
            "code-go",
            "code-swift",
            "code-kotlin",
            "code-ruby",
            "code-php",
            "code-lua",
            "code-c",
            "archive",
            "disk-image",
            "font",
            "executable",
            "apk",
            "exe",
            "msi",
            "dmg",
            "pkg",
            "ipa",
            "deb",
            "rpm",
            "package",
            "script",
            "generic",
        ] {
            let svg = icon_svg(key).unwrap_or_else(|| panic!("{key}"));
            assert!(svg.contains("viewBox=\"0 0 24 24\""), "{key}");
            // 文件类型图标不再带卡底或右下角后缀胶囊（8×5、rx=2.5 的圆角矩形）。
            assert!(!svg.contains("rx=\"2.5\""), "{key} 不应再带胶囊角标");
        }
        for name in [
            "settings-general",
            "settings-appearance",
            "settings-display",
            "settings-sidebar",
            "settings-files",
            "settings-search",
            "settings-openwith",
            "settings-integrations",
            "settings-shortcuts",
            "settings-about",
        ] {
            assert!(icon_svg(name).is_some(), "{name}");
        }
        assert!(icon_svg("not-a-real-glyph").is_none());
        let red = Color::hex(0xff0000);
        assert!(icon_source("not-a-real-glyph", red, 24.0, 1.0).is_none());

        let blue = Color::hex(0x0000ff);
        assert_eq!(
            glyph_source("not-a-real-glyph", red, 24.0, 1.0),
            glyph_source("file", red, 24.0, 1.0)
        );
        assert_ne!(
            glyph_source("back", red, 24.0, 1.0),
            glyph_source("back", blue, 24.0, 1.0)
        );
        assert_eq!(
            file_type_source("not-a-type", red, 16.0, 1.0),
            file_type_source("generic", red, 16.0, 1.0)
        );
        match glyph_source("back", red, 24.0, 2.0) {
            IconSource::Bitmap(bitmap) => assert_eq!(bitmap.size(), (48, 48)),
            other => panic!("expected bitmap, got {other:?}"),
        }
        match glyph_source("back", red, 24.0, 1.0) {
            IconSource::Bitmap(bitmap) => assert_eq!(bitmap.size(), (24, 24)),
            other => panic!("expected bitmap, got {other:?}"),
        }

        let before = cache_len();
        let _ = glyph_source("back", red, 24.0, 2.0);
        assert_eq!(cache_len(), before, "same name/color/size should hit cache");
        let _ = glyph_source("back", Color::hex(0x00ff00), 24.0, 2.0);
        assert!(cache_len() > before, "new color should add a cache entry");

        for descriptor in [
            IconDescriptor::Glyph {
                name: "back".into(),
                tint: None,
            },
            IconDescriptor::FileType {
                key: "image".into(),
                badge: None,
            },
            IconDescriptor::Composite {
                base: Box::new(IconDescriptor::FileType {
                    key: "pdf".into(),
                    badge: None,
                }),
                badge: "alias".into(),
            },
            IconDescriptor::Folder {
                style: FolderStyle::Default,
                cover: None,
            },
            IconDescriptor::AppIcon {
                path: "/Applications/A.app".into(),
            },
            IconDescriptor::Thumbnail {
                path: "/tmp/pic.png".into(),
                fit: ThumbnailFit::Cover,
            },
        ] {
            match icon_for_descriptor_source(&descriptor, red, 16.0, 2.0) {
                IconSource::Bitmap(bitmap) => assert_eq!(bitmap.size(), (32, 32)),
                other => panic!("expected bitmap, got {other:?}"),
            }
        }
    }

    #[test]
    fn alias_badge_is_dark_arrow_with_white_outline_pointing_up_right() {
        for px in [24u32, 32, 48, 64] {
            let plain =
                cached_icon("folder", Color::hex(0x000000), px, None).expect("plain folder icon");
            let badged = cached_icon("folder", Color::hex(0x000000), px, Some("alias"))
                .expect("badged folder icon");
            let (w, h) = badged.size();
            let badge_side = ((px * 3) / 8).max(8);
            let origin_x = 2.min(w.saturating_sub(badge_side));
            let origin_y = h - badge_side - 2;
            let mut dark = 0usize;
            let mut white = 0usize;
            let mut changed = 0usize;
            for y in origin_y..origin_y + badge_side {
                for x in origin_x..origin_x + badge_side {
                    let i = ((y * w + x) * 4) as usize;
                    if plain.rgba()[i..i + 4] == badged.rgba()[i..i + 4] {
                        continue;
                    }
                    changed += 1;
                    let r = &badged.rgba()[i..i + 4];
                    if r[0] < 80 && r[1] < 80 && r[2] < 80 {
                        dark += 1;
                    } else if r[0] > 200 && r[1] > 200 && r[2] > 200 {
                        white += 1;
                    }
                }
            }
            let region = (badge_side * badge_side) as usize;
            // 访达样式：深色箭头本体 + 一圈细白描边（小尺寸下描边可能不足一个纯白像素）。
            assert!(
                dark > 0,
                "px={px}: badge needs a dark arrow body; got dark={dark} white={white} changed={changed}"
            );
            assert!(
                dark < region / 2,
                "px={px}: badge must not be a big dark disk; dark={dark} region={region}"
            );
            if px >= 32 {
                assert!(
                    white > 0,
                    "px={px}: badge needs a white outline; got dark={dark} white={white}"
                );
            }
            // 覆盖小：只改动徽标方块里的一小部分像素。
            assert!(
                changed * 4 < region * 3,
                "px={px}: badge should be small and sparse; changed={changed} region={region}"
            );
            // 访达样式：箭头本体是右上的实心三角，尾巴从底边向左下收尖。
            // 用「最上方的深色像素」和「最下方的深色像素」的位置判断朝向：
            // 头部在上半区、最右端越过徽标中线，而尾尖的最下端在最上方像素的左边。
            let mid_x = f64::from(origin_x) + f64::from(badge_side) / 2.0;
            let mid_y = f64::from(origin_y) + f64::from(badge_side) / 2.0;
            let mut top_most = (u32::MAX, 0u32);
            let mut bottom_most = (0u32, 0u32);
            let mut right_most_x = 0u32;
            for y in origin_y..origin_y + badge_side {
                for x in origin_x..origin_x + badge_side {
                    let i = ((y * w + x) * 4) as usize;
                    if plain.rgba()[i..i + 4] == badged.rgba()[i..i + 4] {
                        continue;
                    }
                    let r = &badged.rgba()[i..i + 4];
                    if !(r[0] < 80 && r[1] < 80 && r[2] < 80) {
                        continue;
                    }
                    if y < top_most.0 {
                        top_most = (y, x);
                    }
                    if y > bottom_most.0 {
                        bottom_most = (y, x);
                    }
                    right_most_x = right_most_x.max(x);
                }
            }
            assert!(
                f64::from(top_most.0) < mid_y,
                "px={px}: arrowhead should be in the upper half; topmost dark at y={}",
                top_most.0
            );
            assert!(
                f64::from(right_most_x) >= mid_x,
                "px={px}: arrowhead should reach the right half; rightmost dark at x={right_most_x}"
            );
            assert!(
                bottom_most.1 < top_most.1,
                "px={px}: tail tip should bend to the left of the head; top={} bottom={}",
                top_most.1,
                bottom_most.1
            );
        }
    }

    #[test]
    fn composite_draws_badge_in_bottom_left_corner() {
        let plain = match icon_for_descriptor_source(
            &IconDescriptor::Folder {
                style: FolderStyle::Default,
                cover: None,
            },
            Color::hex(0x000000),
            16.0,
            4.0,
        ) {
            IconSource::Bitmap(bitmap) => bitmap,
            other => panic!("expected bitmap, got {other:?}"),
        };
        let badged = match icon_for_descriptor_source(
            &IconDescriptor::Composite {
                base: Box::new(IconDescriptor::Folder {
                    style: FolderStyle::Default,
                    cover: None,
                }),
                badge: "alias".into(),
            },
            Color::hex(0x000000),
            16.0,
            4.0,
        ) {
            IconSource::Bitmap(bitmap) => bitmap,
            other => panic!("expected bitmap, got {other:?}"),
        };
        assert_eq!(badged.size(), plain.size());
        assert_ne!(
            badged.rgba(),
            plain.rgba(),
            "composite should differ from its base by the badge"
        );
        // 徽标在左下角：左侧下四分之一区域应出现 base 里没有的像素。
        let (w, h) = plain.size();
        let corner_changed = (0..h / 4).any(|y| {
            let row = (h - 1 - y) as usize;
            (0..w / 2).any(|x| {
                let i = (row * w as usize + x as usize) * 4;
                plain.rgba()[i..i + 4] != badged.rgba()[i..i + 4]
            })
        });
        assert!(corner_changed, "badge should sit in the bottom-left corner");
    }

    #[test]
    fn known_keys_and_assets_all_appear_in_icon_gallery() {
        let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR"));
        let gallery =
            std::fs::read_to_string(root.join("../docs/artifacts/icons.html")).expect("icons.html");
        for key in ::icons::KNOWN_KEYS {
            assert!(icon_svg(key).is_some(), "missing svg for key {key}");
            assert!(
                gallery.contains(&format!("data-name=\"{key}\"")),
                "icons.html 缺少 {key}"
            );
        }
        for entry in std::fs::read_dir(root.join("assets/icons")).expect("assets/icons") {
            let file = entry.expect("entry").file_name();
            let name = file.to_string_lossy();
            let Some(name) = name.strip_suffix(".svg") else {
                continue;
            };
            assert!(
                gallery.contains(&format!("data-name=\"{name}\"")),
                "icons.html 缺少素材 {name}"
            );
        }
    }
}
