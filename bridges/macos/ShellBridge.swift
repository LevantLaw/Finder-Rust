// 系统能力命令行桥接：供 Rust 侧通过子进程调用。
// 用法：ShellBridge quicklook <path>
//       ShellBridge airdrop <path>...
//       ShellBridge promise <path>...
// 输出：stdout 一行 JSON；失败时非零退出。
import AppKit
import Foundation
import QuickLookUI
import UniformTypeIdentifiers

@main
final class ShellBridge: NSObject, NSApplicationDelegate, QLPreviewPanelDataSource,
    QLPreviewPanelDelegate, NSSharingServiceDelegate, NSFilePromiseProviderDelegate {
    private var operation = ""
    private var urls: [URL] = []
    private var sharingService: NSSharingService?
    private var providers: [NSFilePromiseProvider] = []

    static func main() {
        let args = CommandLine.arguments
        guard args.count >= 2 else {
            fail("usage: ShellBridge quicklook|airdrop|promise ...", code: 2)
        }
        let app = NSApplication.shared
        let bridge = ShellBridge()
        bridge.operation = args[1]
        let paths = Array(args.dropFirst(2))
        switch bridge.operation {
        case "quicklook", "airdrop", "promise":
            guard !paths.isEmpty, paths.allSatisfy({ $0.hasPrefix("/") }) else {
                fail("需要绝对路径", code: 2)
            }
            bridge.urls = paths.map { URL(fileURLWithPath: $0) }
        default:
            fail("unknown operation: \(bridge.operation)", code: 2)
        }
        if bridge.operation == "promise" {
            bridge.writePromises()
        }
        app.delegate = bridge
        app.setActivationPolicy(bridge.operation == "quicklook" ? .regular : .accessory)
        app.run()
    }

    static func emit(_ payload: [String: String], code: Int32) -> Never {
        if let data = try? JSONSerialization.data(withJSONObject: payload),
           let text = String(data: data, encoding: .utf8) {
            FileHandle.standardOutput.write(Data((text + "\n").utf8))
        }
        exit(code)
    }

    static func fail(_ message: String, code: Int32) -> Never {
        FileHandle.standardError.write(Data((message + "\n").utf8))
        exit(code)
    }

    func applicationDidFinishLaunching(_ notification: Notification) {
        switch operation {
        case "quicklook":
            guard let panel = QLPreviewPanel.shared() else {
                ShellBridge.fail("QuickLook 不可用", code: 1)
            }
            panel.dataSource = self
            panel.delegate = self
            NotificationCenter.default.addObserver(
                self, selector: #selector(previewClosed(_:)),
                name: NSWindow.willCloseNotification, object: panel)
            panel.makeKeyAndOrderFront(nil)
            NSApp.activate(ignoringOtherApps: true)
        case "airdrop":
            guard let service = NSSharingService(named: .sendViaAirDrop) else {
                ShellBridge.emit(["result": "failed", "message": "AirDrop 不可用"], code: 1)
            }
            guard service.canPerform(withItems: urls) else {
                ShellBridge.emit(["result": "failed", "message": "没有可用于 AirDrop 的文件"], code: 1)
            }
            sharingService = service
            service.delegate = self
            service.perform(withItems: urls)
        case "promise":
            ShellBridge.emit(["result": "copied"], code: 0)
        default:
            ShellBridge.fail("unknown operation: \(operation)", code: 2)
        }
    }

    @objc private func previewClosed(_ notification: Notification) {
        ShellBridge.emit(["result": "closed"], code: 0)
    }

    // MARK: - QLPreviewPanel

    func numberOfPreviewItems(in panel: QLPreviewPanel!) -> Int {
        urls.count
    }

    func previewPanel(_ panel: QLPreviewPanel!, previewItemAt index: Int) -> QLPreviewItem! {
        urls[index] as NSURL
    }

    func previewPanel(_ panel: QLPreviewPanel!, handle event: NSEvent!) -> Bool {
        if event.type == .keyDown && event.keyCode == 53 {
            panel.orderOut(nil)
            ShellBridge.emit(["result": "closed"], code: 0)
        }
        return false
    }

    // MARK: - NSSharingServiceDelegate

    func sharingService(_ sharingService: NSSharingService, didShareItems items: [Any]) {
        ShellBridge.emit(["result": "sent"], code: 0)
    }

    func sharingService(_ sharingService: NSSharingService, didFailToShareItems items: [Any], error: Error) {
        let nsError = error as NSError
        if nsError.domain == NSCocoaErrorDomain && nsError.code == NSUserCancelledError {
            ShellBridge.emit(["result": "cancelled", "message": "已取消"], code: 2)
        }
        ShellBridge.emit(["result": "failed", "message": error.localizedDescription], code: 1)
    }

    // MARK: - NSFilePromiseProvider

    private func writePromises() {
        providers = urls.map { url in
            let type = UTType(filenameExtension: url.pathExtension) ?? .data
            let provider = NSFilePromiseProvider(fileType: type.identifier, delegate: self)
            provider.userInfo = url.path
            return provider
        }
        let pasteboard = NSPasteboard.general
        pasteboard.clearContents()
        pasteboard.writeObjects(providers)
    }

    func filePromiseProvider(_ filePromiseProvider: NSFilePromiseProvider, fileNameForType fileType: String) -> String {
        guard let path = filePromiseProvider.userInfo as? String else { return "file" }
        return URL(fileURLWithPath: path).lastPathComponent
    }

    func filePromiseProvider(_ filePromiseProvider: NSFilePromiseProvider, writePromiseTo url: URL,
                             completionHandler: @escaping (Error?) -> Void) {
        guard let path = filePromiseProvider.userInfo as? String else {
            completionHandler(NSError(domain: "ShellBridge", code: 1,
                                      userInfo: [NSLocalizedDescriptionKey: "缺少源文件"]))
            return
        }
        do {
            try FileManager.default.copyItem(at: URL(fileURLWithPath: path), to: url)
            completionHandler(nil)
        } catch {
            completionHandler(error)
        }
    }
}
