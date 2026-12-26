// This Source Code Form is subject to the terms of the Mozilla Public License, v. 2.0. If a copy of the MPL was not distributed with this file, You can obtain one at https://mozilla.org/MPL/2.0/.

import WebKit

/// One request to leave the editor. Wait keeps the current write. Only a
/// failed write can be retried. Cancel leaves any write already sent alone.
@MainActor
final class SaveBeforeLeaving {
    enum Question {
        case slow, failed

        var title: String {
            self == .slow ? "Wait until saving finishes?" : "Could not save settings"
        }

        var primary: String { self == .slow ? "Wait" : "Retry" }
    }

    enum Answer { case primary, leave, cancel }

    /// The save can finish while the slow-save question is on screen.
    /// Dismiss it before proceeding or presenting the failure.
    typealias Dismiss = (@escaping () -> Void) -> Void
    typealias Ask = (Question, @escaping (Answer) -> Void) -> Dismiss

    private let web: WKWebView
    private let ask: Ask
    private var completion: ((Bool) -> Void)?
    private var timer: DispatchWorkItem?
    private var prompt: (question: Question, dismiss: Dismiss)?

    init(web: WKWebView, ask: @escaping Ask, completion: @escaping (Bool) -> Void) {
        self.web = web
        self.ask = ask
        self.completion = completion
    }

    func start() {
        checkAfter(2)
        // A page still starting up has no edits to save.
        web.callAsyncJavaScript(
            "return typeof flushSettings !== 'function' || await flushSettings()",
            arguments: [:], in: nil, in: .page
        ) { [weak self] result in
            guard let self, self.completion != nil else { return }
            self.timer?.cancel()
            let settled = {
                switch result {
                case .success(let ready): self.finish(ready as? Bool == true)
                case .failure: self.question(.failed)
                }
            }
            if let prompt = self.prompt {
                self.prompt = nil
                prompt.dismiss(settled)
            } else {
                settled()
            }
        }
    }

    private func checkAfter(_ seconds: Int) {
        let work = DispatchWorkItem { [weak self] in self?.question(.slow) }
        timer = work
        DispatchQueue.main.asyncAfter(deadline: .now() + .seconds(seconds), execute: work)
    }

    private func question(_ question: Question) {
        let dismiss = ask(question) { [weak self] answer in
            // A button from the closing Wait dialog cannot answer a new failure.
            guard let self, self.prompt?.question == question else { return }
            self.prompt = nil
            switch answer {
            case .primary:
                // Keep a way out if the page stops answering altogether.
                if question == .slow { self.checkAfter(10) } else { self.start() }
            case .leave: self.finish(true)
            case .cancel: self.finish(false)
            }
        }
        prompt = (question, dismiss)
    }

    private func finish(_ leave: Bool) {
        timer?.cancel()
        let done = completion
        completion = nil
        done?(leave)
    }
}
