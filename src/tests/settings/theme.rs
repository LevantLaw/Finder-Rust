use std::sync::Arc;

use contracts::{ColorScheme, SettingsStore, ThemeSettings, ThemeStore};
use settings::theme::ThemeManager;
use settings::SqliteSettings;

fn manager() -> (Arc<SqliteSettings>, ThemeManager) {
    let store: Arc<SqliteSettings> = Arc::new(SqliteSettings::open_in_memory().unwrap());
    let manager = ThemeManager::new(store.clone());
    (store, manager)
}

#[test]
fn default_theme_and_save_round_trip() {
    let (_store, manager) = manager();
    let theme = manager.get_theme().unwrap();
    assert_eq!(theme.color_scheme, ColorScheme::System);

    let saved = manager
        .save_theme(ThemeSettings {
            color_scheme: ColorScheme::Dark,
        })
        .unwrap();
    assert_eq!(saved.color_scheme, ColorScheme::Dark);

    let loaded = manager.get_theme().unwrap();
    assert_eq!(loaded, saved);
}

#[test]
fn legacy_theme_payload_with_removed_fields_still_loads() {
    let (store, manager) = manager();
    store
        .set_setting(
            "theme_settings_v1",
            r##"{"colorScheme":"light","backgroundEnabled":true,"backgroundPreset":"nature-willow","backgroundColor":"#88B28E","backgroundStrength":40,"textureStrength":20,"folderStyle":"frosted","opacity":100}"##,
        )
        .unwrap();
    assert_eq!(
        manager.get_theme().unwrap().color_scheme,
        ColorScheme::Light
    );
}
