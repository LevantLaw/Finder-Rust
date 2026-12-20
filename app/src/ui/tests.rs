use super::settings::{can_move_to, default_new_file_name};
use super::tr0;

#[test]
fn can_move_to_excludes_self_parent_and_descendants() {
    let target = "/Users/me/Documents/a.txt".to_string();
    let targets = std::slice::from_ref(&target);
    // 自身、父目录、自身内部都不可作为目标。
    assert!(!can_move_to(targets, &target));
    assert!(!can_move_to(targets, "/Users/me/Documents"));
    let dir = "/Users/me/Documents/folder";
    assert!(!can_move_to(
        &[dir.to_string()],
        "/Users/me/Documents/folder/sub"
    ));
    // 同级的其他目录可以。
    assert!(can_move_to(targets, "/Users/me/Desktop"));
    // 末尾斜杠不影响判定。
    assert!(!can_move_to(targets, "/Users/me/Documents/"));
}

#[test]
fn default_new_file_name_uses_document_kinds() {
    assert_eq!(
        default_new_file_name(".txt"),
        format!("{}.txt", tr0("menu.new.untitled"))
    );
    assert_eq!(
        default_new_file_name(".md"),
        format!("{}.md", tr0("menu.new.untitled"))
    );
    assert_eq!(
        default_new_file_name(".docx"),
        format!("{}.docx", tr0("menu.new.document"))
    );
    assert_eq!(
        default_new_file_name(".xlsx"),
        format!("{}.xlsx", tr0("menu.new.sheet"))
    );
    assert_eq!(
        default_new_file_name(".key"),
        format!("{}.key", tr0("menu.new.slides"))
    );
}
