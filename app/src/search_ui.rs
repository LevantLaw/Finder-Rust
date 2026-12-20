//! 搜索浮层：查询输入、范围切换、过滤选项、分组结果与高亮、键盘/鼠标交互。
//!
//! 渲染只往 `SearchAction` 里记录请求，不直接改应用状态；纯转换与高亮切分是独立函数，
//! 有自己的单元测试。

use cpui::{Key, Sizing, Ui};

use crate::i18n::{tr, tr0};
use crate::icons::glyph_for;
use crate::logic::search_model::{
    clamp_active, group_hits_by_directory, highlight_ranges, is_blank_query, parse_custom_folders,
    SearchHit, SearchOptions, SearchQuery, SearchScope,
};
use crate::state::{SearchAction, SearchState};

/// 把 `logic::search_model` 的选项转成契约层选项（字段逐项相同）。
pub fn options_to_contract(options: &SearchOptions) -> contracts::SearchOptions {
    contracts::SearchOptions {
        hide_system_files: options.hide_system_files,
        hide_dot_files: options.hide_dot_files,
        hide_dot_folders: options.hide_dot_folders,
        use_pinyin: options.use_pinyin,
        search_content: options.search_content,
    }
}

/// 构造发给服务层的搜索请求：当前范围带根目录，全局范围为 `None`。
pub fn build_request(
    scope: SearchScope,
    current_path: &str,
    query: &str,
    options: &SearchOptions,
) -> contracts::SearchRequest {
    contracts::SearchRequest {
        query: crate::logic::search_model::normalize_query(query),
        root: scope.root(current_path).map(str::to_owned),
        limit: Some(500),
        options: Some(options_to_contract(options)),
    }
}

/// 把契约命中的列表转成本地搜索命中列表。
pub fn hits_from_contract(hits: Vec<contracts::SearchHit>) -> Vec<SearchHit> {
    hits.into_iter()
        .map(|hit| SearchHit {
            path: hit.path,
            name: hit.name,
            snippet: hit.snippet,
        })
        .collect()
}

/// 清理自定义全局搜索目录：丢弃遗留的旧默认应用目录，其余按 `parse_custom_folders` 规则解析。
pub fn clean_custom_folders(raw: Option<&str>) -> Vec<String> {
    let Some(raw) = raw else {
        return Vec::new();
    };
    parse_custom_folders(raw)
        .into_iter()
        .filter(|folder| {
            !matches!(
                folder.as_str(),
                "/Applications" | "/System/Applications" | "~/Applications" | "/Applications/"
            )
        })
        .collect()
}

/// 按分组展开后的扁平命中顺序，与界面渲染顺序一致。
pub fn flatten_groups(groups: &[crate::logic::search_model::ResultGroup]) -> Vec<&SearchHit> {
    let mut flat = Vec::new();
    for group in groups {
        for hit in &group.hits {
            flat.push(hit);
        }
    }
    flat
}

/// 把文本按高亮字符区间切成 `(片段, 是否高亮)` 序列；下标按 Unicode 标量处理，不按字节。
pub fn highlight_segments(text: &str, terms: &[String]) -> Vec<(String, bool)> {
    let chars: Vec<char> = text.chars().collect();
    let ranges = highlight_ranges(text, terms);
    let mut segments = Vec::new();
    let mut cursor = 0usize;
    for range in ranges {
        let start = range.start.min(chars.len());
        let end = range.end.min(chars.len());
        if start > cursor {
            segments.push((chars[cursor..start].iter().collect(), false));
        }
        if end > start {
            segments.push((chars[start..end].iter().collect(), true));
        }
        cursor = cursor.max(end);
    }
    if cursor < chars.len() {
        segments.push((chars[cursor..].iter().collect(), false));
    }
    segments
}

/// 高亮词表：名称词在前，路径词在后（均为 `SearchQuery::parse` 折叠后的结果）。
pub fn highlight_terms(query: &str) -> Vec<String> {
    let parsed = SearchQuery::parse(query);
    parsed
        .name_terms
        .into_iter()
        .chain(parsed.path_terms)
        .collect()
}

/// 渲染结果列表的一行：分组标题或命中。
enum Row<'a> {
    Header { label: &'a str, directory: &'a str },
    Hit { flat: usize, hit: &'a SearchHit },
}

fn build_rows<'a>(groups: &'a [crate::logic::search_model::ResultGroup]) -> Vec<Row<'a>> {
    let mut rows = Vec::new();
    let mut flat = 0usize;
    for group in groups {
        rows.push(Row::Header {
            label: &group.label,
            directory: &group.directory,
        });
        for hit in &group.hits {
            rows.push(Row::Hit { flat, hit });
            flat += 1;
        }
    }
    rows
}

/// 浮层右侧预览列的固定尺寸（对话框总宽 512，预览列与列表并排）。
const PREVIEW_COLUMN_WIDTH: f32 = 200.0;
const PREVIEW_COLUMN_HEIGHT: f32 = 340.0;

/// 索引状态一行文字：`{n} files indexed · root1, root2 · Scanning…`。
fn status_line(status: &contracts::SearchStatus) -> String {
    let mut line = tr("p2.searchIndexed", &[status.indexed.to_string()]);
    if !status.roots.is_empty() {
        line.push_str(" · ");
        line.push_str(&status.roots.join(", "));
    }
    if status.scanning {
        line.push_str(" · ");
        line.push_str(&tr0("search.scanning"));
    }
    line
}

/// 结果列表（或空查询提示、空结果占位）；动作追加到 `actions`。
fn render_results(ui: &mut Ui<'_>, state: &SearchState, actions: &mut Vec<SearchAction>) {
    if is_blank_query(&state.query) {
        ui.text(tr0("search.syntaxHint")).text_sm().muted();
        return;
    }
    if state.hits.is_empty() {
        if state.loading {
            ui.row().gap(8).items_center().children(|ui| {
                ui.spinner();
                ui.text(tr0("search.scanning")).muted();
            });
        } else {
            let empty_icon = glyph_for(ui, "file-text", 22.0);
            ui.empty(tr0("search.empty")).icon(empty_icon);
        }
        return;
    }
    let terms = highlight_terms(&state.query);
    let groups = group_hits_by_directory(&state.hits);
    let rows = build_rows(&groups);
    let active = clamp_active(state.active, state.hits.len());
    let active_row = rows
        .iter()
        .position(|row| matches!(row, Row::Hit { flat, .. } if *flat == active));
    let theme = ui.theme();
    let mut hovered: Option<usize> = None;
    let mut clicked: Option<usize> = None;
    let list = ui
        .list(rows.len())
        .row_height(44.0)
        .h(PREVIEW_COLUMN_HEIGHT)
        .show(|ui, row| match &rows[row] {
            Row::Header { label, directory } => {
                ui.row()
                    .w_fill()
                    .h(44.0)
                    .px(8)
                    .gap(6)
                    .items_center()
                    .children(|ui| {
                        let title = if label.is_empty() { "/" } else { label };
                        ui.text(title).text_sm().font_bold().muted();
                        if !directory.is_empty() {
                            ui.text(*directory).text_sm().muted().truncate();
                        }
                    });
            }
            Row::Hit { flat, hit } => {
                let selected = *flat == active;
                let bg = if selected {
                    theme.accent.alpha(0.14)
                } else {
                    theme.background
                };
                let (_, resp) = ui
                    .row()
                    .w_fill()
                    .h(44.0)
                    .px(8)
                    .gap(4)
                    .items_center()
                    .bg(bg)
                    .hover(|style| style.bg(theme.muted))
                    .children_with_response(|ui| {
                        ui.column().gap(2).w_fill().children(|ui| {
                            let name_segments = highlight_segments(&hit.name, &terms);
                            ui.rich_text::<()>(|t| {
                                for (segment, matched) in &name_segments {
                                    if *matched {
                                        t.bold(segment).text_color(theme.accent);
                                    } else {
                                        t.text(segment);
                                    }
                                }
                            });
                            ui.text(&hit.path).text_sm().muted().truncate();
                            if let Some(snippet) = &hit.snippet {
                                ui.text(snippet).text_sm().muted().truncate();
                            }
                        });
                    });
                // 悬停只在活动项真的会变时才记录，避免每帧推一条同值的 SetActive。
                if resp.hovered() && *flat != active {
                    hovered = Some(*flat);
                }
                if resp.clicked() {
                    clicked = Some(*flat);
                }
            }
        });
    if let Some(row) = active_row {
        ui.scroll_to_row(&list, row);
    }
    if let Some(flat) = hovered {
        actions.push(SearchAction::SetActive(flat));
    }
    if let Some(flat) = clicked {
        actions.push(SearchAction::SetActive(flat));
        actions.push(SearchAction::Activate);
    }
}

/// 渲染一次搜索浮层，返回记录到的动作；`focus_pending` 在聚焦输入框后清掉。
/// 右侧预览列直接调用 `preview`（应用层的 `render_preview_panel`），与结果列表并排。
pub fn render(
    ui: &mut Ui<'_>,
    key: &'static str,
    state: &mut SearchState,
    focus_pending: &mut bool,
    preview: &mut dyn FnMut(&mut Ui<'_>),
) -> Vec<SearchAction> {
    let mut actions: Vec<SearchAction> = Vec::new();
    ui.dialog(key).title(tr0("search.title")).children(|ui| {
        // 键盘：方向键移动活动项，Enter 打开；先取走按键，输入框不再消费它们。
        if ui.take_key(Key::Down) {
            actions.push(SearchAction::MoveActive(1));
        }
        if ui.take_key(Key::Up) {
            actions.push(SearchAction::MoveActive(-1));
        }
        if ui.take_key(Key::Enter) {
            actions.push(SearchAction::Activate);
        }
        ui.row().w_fill().gap(6).items_center().children(|ui| {
            let resp = ui
                .text_input(&mut state.query)
                .placeholder(tr0("search.placeholder"))
                .autofocus()
                .response();
            if *focus_pending {
                ui.focus(&resp);
                if resp.focused() {
                    *focus_pending = false;
                }
            }
            if resp.changed() {
                actions.push(SearchAction::QueryChanged);
            }
        });
        ui.row().w_fill().gap(8).items_center().children(|ui| {
            let changed = ui.segmented(&mut state.scope).small().children(|group| {
                group.item(SearchScope::Current, tr0("search.scope.current"));
                group.item(SearchScope::Global, tr0("search.scope.global"));
            });
            if changed {
                actions.push(SearchAction::ScopeChanged);
            }
            ui.spacer();
            if state.indexing {
                ui.spinner();
            }
            if ui
                .button(tr0("search.index"))
                .small()
                .disabled(state.indexing)
                .clicked()
            {
                actions.push(SearchAction::Index);
            }
            let close_icon = glyph_for(ui, "close", ui.theme().font_size_sm + 2.0);
            if ui
                .button(tr0("info-close"))
                .icon(close_icon)
                .small()
                .ghost()
                .clicked()
            {
                actions.push(SearchAction::Close);
            }
        });
        // 过滤选项：五个开关直接绑定状态，变化后由应用层触发防抖搜索并写回设置。
        let mut options_changed = false;
        ui.row().w_fill().gap(10).items_center().children(|ui| {
            if ui
                .checkbox(&mut state.options.use_pinyin, tr0("search.option.pinyin"))
                .changed()
            {
                options_changed = true;
            }
            if ui
                .checkbox(
                    &mut state.options.search_content,
                    tr0("search.option.content"),
                )
                .changed()
            {
                options_changed = true;
            }
            if ui
                .checkbox(
                    &mut state.options.hide_system_files,
                    tr0("search.option.hideSystem"),
                )
                .changed()
            {
                options_changed = true;
            }
            if ui
                .checkbox(
                    &mut state.options.hide_dot_files,
                    tr0("search.option.hideDotFiles"),
                )
                .changed()
            {
                options_changed = true;
            }
            if ui
                .checkbox(
                    &mut state.options.hide_dot_folders,
                    tr0("search.option.hideDotFolders"),
                )
                .changed()
            {
                options_changed = true;
            }
        });
        if options_changed {
            actions.push(SearchAction::OptionsChanged);
        }
        // 索引状态行。
        if let Some(status) = &state.status {
            let line = status_line(status);
            ui.row().gap(6).items_center().children(|ui| {
                if status.scanning {
                    ui.spinner();
                }
                ui.text(line).text_sm().muted();
            });
        }
        if state.has_more {
            ui.text(tr0("search.hasMore")).text_sm().muted();
        }
        if let Some(error) = &state.error {
            ui.text(error).text_sm().muted();
        }
        // 结果区：左侧列表，右侧预览列（复用应用层的预览面板）。
        ui.row().w_fill().gap(8).children(|ui| {
            ui.column().w(Sizing::FILL).children(|ui| {
                render_results(ui, state, &mut actions);
            });
            ui.column()
                .w(Sizing::Fixed(PREVIEW_COLUMN_WIDTH))
                .h(PREVIEW_COLUMN_HEIGHT)
                .overflow_hidden()
                .children(|ui| preview(ui));
        });
    });
    if ui.dialog_dismissed(key) {
        actions.push(SearchAction::Close);
    }
    if actions.contains(&SearchAction::Close) {
        ui.close_dialog(key);
    }
    actions
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::logic::search_model::{ResultGroup, SearchHit};

    fn hit(path: &str) -> SearchHit {
        SearchHit {
            path: path.into(),
            name: path.rsplit('/').next().unwrap_or(path).into(),
            snippet: None,
        }
    }

    #[test]
    fn options_convert_field_by_field() {
        let local = SearchOptions {
            hide_system_files: false,
            hide_dot_files: true,
            hide_dot_folders: false,
            use_pinyin: true,
            search_content: false,
        };
        let contract = options_to_contract(&local);
        assert_eq!(contract.hide_system_files, local.hide_system_files);
        assert_eq!(contract.hide_dot_files, local.hide_dot_files);
        assert_eq!(contract.hide_dot_folders, local.hide_dot_folders);
        assert_eq!(contract.use_pinyin, local.use_pinyin);
        assert_eq!(contract.search_content, local.search_content);
        // 默认值同样逐项一致。
        let default = options_to_contract(&SearchOptions::default());
        let contract_default = contracts::SearchOptions::default();
        assert_eq!(default, contract_default);
    }

    #[test]
    fn request_uses_scope_root_and_normalized_query() {
        let options = SearchOptions::default();
        let current = build_request(SearchScope::Current, "/work", "  report  ", &options);
        assert_eq!(current.query, "report");
        assert_eq!(current.root.as_deref(), Some("/work"));
        assert_eq!(current.limit, Some(500));
        assert_eq!(current.options, Some(options_to_contract(&options)));
        let global = build_request(SearchScope::Global, "/work", "report", &options);
        assert_eq!(global.root, None);
    }

    #[test]
    fn flatten_groups_matches_group_order() {
        let groups = vec![
            ResultGroup {
                directory: "/a".into(),
                label: "a".into(),
                hits: vec![hit("/a/1.txt"), hit("/a/2.txt")],
            },
            ResultGroup {
                directory: "/b".into(),
                label: "b".into(),
                hits: vec![hit("/b/3.txt")],
            },
        ];
        let flat: Vec<&str> = flatten_groups(&groups)
            .into_iter()
            .map(|hit| hit.path.as_str())
            .collect();
        assert_eq!(flat, vec!["/a/1.txt", "/a/2.txt", "/b/3.txt"]);
        let rows = build_rows(&groups);
        let hit_order: Vec<&str> = rows
            .iter()
            .filter_map(|row| match row {
                Row::Hit { hit, .. } => Some(hit.path.as_str()),
                Row::Header { .. } => None,
            })
            .collect();
        assert_eq!(hit_order, flat);
    }

    #[test]
    fn highlight_segments_handles_unicode_and_emoji() {
        let segments = highlight_segments("中文abc😀", &["ABC".into()]);
        assert_eq!(
            segments,
            vec![
                ("中文".to_owned(), false),
                ("abc".to_owned(), true),
                ("😀".to_owned(), false),
            ]
        );
        let emoji = highlight_segments("😀😀x", &["x".into()]);
        assert_eq!(
            emoji,
            vec![("😀😀".to_owned(), false), ("x".to_owned(), true)]
        );
        assert!(highlight_segments("abc", &[]).len() == 1);
        assert!(highlight_segments("", &["x".into()]).is_empty());
        // 大小写折叠后长度不变时区间对齐。
        let mixed = highlight_segments("Café CAFÉ", &["café".into()]);
        assert_eq!(
            mixed,
            vec![
                ("Café".to_owned(), true),
                (" ".to_owned(), false),
                ("CAFÉ".to_owned(), true),
            ]
        );
    }

    #[test]
    fn highlight_terms_merge_names_and_paths() {
        let terms = highlight_terms(r#"report "my file" path:Users/me ext:pdf"#);
        assert_eq!(terms, vec!["REPORT", "MY FILE", "USERS/ME"]);
    }

    #[test]
    fn custom_folders_drop_legacy_defaults() {
        let folders = clean_custom_folders(Some(
            "/Applications\n/System/Applications\n~/Applications\n/work\n/work/\n",
        ));
        assert_eq!(folders, vec!["/work", "/work/"]);
        assert!(clean_custom_folders(None).is_empty());
        assert!(clean_custom_folders(Some("  \n\n")).is_empty());
    }

    #[test]
    fn hits_convert_from_contract() {
        let converted = hits_from_contract(vec![contracts::SearchHit {
            path: "/a/x.txt".into(),
            name: "x.txt".into(),
            snippet: Some("say [x]".into()),
        }]);
        assert_eq!(
            converted,
            vec![SearchHit {
                path: "/a/x.txt".into(),
                name: "x.txt".into(),
                snippet: Some("say [x]".into()),
            }]
        );
    }
}
