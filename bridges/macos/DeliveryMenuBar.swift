// 菜单栏速递入口：常驻状态栏图标，菜单项打开速递面板或退出。
// 用法：DeliveryMenuBar --open-cmd <shell command> [--label <text>]
import AppKit

@main
final class DeliveryMenuBar: NSObject, NSApplicationDelegate {
    private var statusItem: NSStatusItem?
    private var openCommand = "/usr/bin/open -a Finder-Rust"
    private var label = "打开速递"

    static func main() {
        let app = NSApplication.shared
        let delegate = DeliveryMenuBar()
        let args = CommandLine.arguments
        if let index = args.firstIndex(of: "--open-cmd"), index + 1 < args.count {
            delegate.openCommand = args[index + 1]
        }
        if let index = args.firstIndex(of: "--label"), index + 1 < args.count {
            delegate.label = args[index + 1]
        }
        app.delegate = delegate
        app.setActivationPolicy(.accessory)
        app.run()
    }

    func applicationDidFinishLaunching(_ notification: Notification) {
        let item = NSStatusBar.system.statusItem(withLength: NSStatusItem.squareLength)
        if let button = item.button {
            button.image = NSImage(systemSymbolName: "paperplane", accessibilityDescription: "速递")
            button.toolTip = "Finder-Rust 速递"
        }
        let menu = NSMenu()
        let openItem = NSMenuItem(title: label, action: #selector(openDelivery), keyEquivalent: "")
        openItem.target = self
        menu.addItem(openItem)
        menu.addItem(.separator())
        let quitItem = NSMenuItem(title: "退出菜单栏", action: #selector(quit), keyEquivalent: "")
        quitItem.target = self
        menu.addItem(quitItem)
        item.menu = menu
        statusItem = item
    }

    @objc private func openDelivery() {
        let process = Process()
        process.executableURL = URL(fileURLWithPath: "/bin/sh")
        process.arguments = ["-c", openCommand]
        try? process.run()
    }

    @objc private func quit() {
        NSApp.terminate(nil)
    }
}
