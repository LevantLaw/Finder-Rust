use finder_desktop::i18n::{install_for, next_language, normalize_key, resolve, tr, translations};

#[test]
fn translations_are_complete_and_render_arguments() {
    let problems = translations().check();
    assert!(
        problems.is_empty(),
        "translation check reported problems: {problems:#?}"
    );

    assert_eq!(resolve(Some("system"), Some("fr-FR")), "fr");
    assert_eq!(resolve(Some("zh-TW"), None), "zh-Hant");
    assert_eq!(resolve(Some("en-US"), None), "en");
    assert_eq!(resolve(Some("unknown"), None), "zh-CN");
    assert_eq!(normalize_key("ui.102"), "ui-102");
    assert_eq!(normalize_key("允许读取附件文件夹"), "legacy-literal-1");
    assert_eq!(next_language("en"), "fr");

    install_for("en");
    assert_eq!(tr("sidebar.home", &[]), "Home");
    assert_eq!(tr("ui.102", &["42".to_owned()]), "42 items");
    assert_eq!(tr("ui-102", &["7".to_owned()]), "7 items");
    for key in [
        "settings.notifications.file_ops",
        "settings.notifications.copy_path",
        "settings.notifications.duration_3s",
        "settings.notifications.duration_follow",
        "settings.about.links",
        "settings.about.release_notes",
        "settings.about.view",
        "settings.about.collapse",
        "group.word",
        "group.text",
        "group.markdown",
        "group.slides",
        "group.archive",
        "group.disk_image",
        "group.web",
        "group.data",
        "group.config",
    ] {
        assert_ne!(
            tr(key, &[]),
            normalize_key(key),
            "missing translation for {key}"
        );
    }
    assert_eq!(
        tr("允许读取附件文件夹", &[]),
        "Allow access to the attachment folder"
    );

    install_for("zh-CN");
    assert_eq!(tr("sidebar.home", &[]), "个人");
    assert_eq!(tr("ui.102", &["42".to_owned()]), "42 项");

    install_for("zh-Hant");
    assert_eq!(tr("sidebar.home", &[]), "個人");
    assert_eq!(tr("ui.102", &["42".to_owned()]), "42 項");

    install_for("fr");
    assert_eq!(tr("sidebar.home", &[]), "Dossier personnel");
    assert_eq!(tr("ui.102", &["42".to_owned()]), "42 éléments");
}
