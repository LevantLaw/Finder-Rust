use super::*;

/// 拖动时跟随指针的幽灵内容：图标来源 + 名称 + 可选的附加说明（多选的项数）。
enum DragGhost {
    Entry {
        label: String,
        icon: contracts::IconDescriptor,
        extra: Option<String>,
    },
    Favorite {
        label: String,
        glyph: String,
    },
}

impl FinderApp {
    fn drag_ghost(&self, ui: &Ui<'_>) -> Option<DragGhost> {
        if let Some(payload) = ui.drag_payload::<DragPaths>() {
            let first = payload.paths.first()?;
            let label = crate::logic::home::basename(first);
            let icon = self
                .window
                .active()
                .find_entry(first)
                .map(|entry| entry.icon.clone())
                .unwrap_or_else(|| {
                    if std::path::Path::new(first).is_dir() {
                        contracts::IconDescriptor::Folder {
                            style: contracts::FolderStyle::Default,
                            cover: None,
                        }
                    } else {
                        contracts::IconDescriptor::fallback()
                    }
                });
            let extra = (payload.paths.len() > 1)
                .then(|| tr("operation-count", &[payload.paths.len().to_string()]));
            return Some(DragGhost::Entry { label, icon, extra });
        }
        if let Some(payload) = ui.drag_payload::<FavoriteDrag>() {
            return Some(DragGhost::Favorite {
                label: payload.label.clone(),
                glyph: payload.icon.clone(),
            });
        }
        None
    }

    /// 拖动文件或侧栏常用位置时显示半透明幽灵（图标 + 名称），松手动画由 cpui 负责。
    pub(super) fn render_drag_preview(&self, ui: &mut Ui<'_>) {
        let Some(ghost) = self.drag_ghost(ui) else {
            return;
        };
        ui.drag_preview(|ui| {
            ui.row().gap(6).items_center().children(|ui| match ghost {
                DragGhost::Entry { label, icon, extra } => {
                    let source = crate::icons::descriptor_for(ui, &icon, 18.0);
                    show_icon_decorative(ui, &source, 18.0);
                    ui.text(label).text_sm();
                    if let Some(extra) = extra {
                        ui.text(extra).text_sm().muted();
                    }
                }
                DragGhost::Favorite { label, glyph } => {
                    let source = glyph_for(ui, &glyph, 18.0);
                    show_icon_decorative(ui, &source, 18.0);
                    ui.text(label).text_sm();
                }
            });
        });
    }
}
