// 保留逻辑模块在二进制目标中的声明；纯逻辑测试由库目标统一编译运行。
#[cfg(not(test))]
#[allow(dead_code)]
mod logic;

use finder_desktop::ui::FinderApp;

/// 开发运行时桥接程序在 `app/resources/bridges/`，用环境变量指给服务层；
/// 打包后的 `.app` 把两个文件放在主程序同目录，环境变量已设置时不覆盖。
fn configure_dev_bridge_helpers() {
    let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("resources/bridges");
    for (key, name) in [
        ("FINDER_RUST_BRIDGE_HELPER", "ShellBridge"),
        ("FINDER_RUST_MENUBAR_HELPER", "DeliveryMenuBar"),
    ] {
        if std::env::var_os(key).is_some() {
            continue;
        }
        let path = dir.join(name);
        if path.is_file() {
            std::env::set_var(key, path);
        }
    }
}

fn main() -> Result<(), cpui::Error> {
    configure_dev_bridge_helpers();
    let app = FinderApp::new();
    let options = app.options();
    cpui::run(options, app)
}
