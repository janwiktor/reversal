// This Source Code Form is subject to the terms of the Mozilla Public License, v. 2.0. If a copy of the MPL was not distributed with this file, You can obtain one at https://mozilla.org/MPL/2.0/.

// Drive the same page as the Mac app. The Rust test owns the server, scans and output checks.
import Cocoa
import WebKit

final class PageTest: NSObject, WKNavigationDelegate {
    func webView(_ view: WKWebView, didFinish navigation: WKNavigation!) {
        let test = try! String(contentsOfFile: CommandLine.arguments[1], encoding: .utf8)
        view.callAsyncJavaScript(test, arguments: [:], in: nil, in: .page) { result in
            if case .failure(let error) = result {
                print(error as NSError)
                exit(1)
            }
            exit(0)
        }
    }
}

let app = NSApplication.shared
app.setActivationPolicy(.prohibited)
let config = WKWebViewConfiguration()
config.websiteDataStore = .nonPersistent()
let view = WKWebView(frame: CGRect(x: 0, y: 0, width: Double(CommandLine.arguments[3])!, height: 800), configuration: config)
let test = PageTest()
view.navigationDelegate = test
view.load(URLRequest(url: URL(string: CommandLine.arguments[2])!))
DispatchQueue.main.asyncAfter(deadline: .now() + 30) {
    print("Timed out running \(CommandLine.arguments[1])")
    exit(1)
}
app.run()
