// This Source Code Form is subject to the terms of the Mozilla Public License, v. 2.0. If a copy of the MPL was not distributed with this file, You can obtain one at https://mozilla.org/MPL/2.0/.

import Cocoa
import WebKit

/// Exercise the same WebKit call and two-second deadline as both apps. The
/// test page holds each write until the test succeeds or rejects it.
@main @MainActor
struct SaveBeforeLeavingTests {
    static func main() async throws {
        NSApplication.shared.setActivationPolicy(.prohibited)
        let web = WKWebView(frame: .zero)
        _ = try await web.evaluateJavaScript("""
            window.attempts = 0;
            window.flushSettings = () => new Promise((resolve, reject) => {
                attempts++;
                window.succeed = () => resolve(true);
                window.rolledBack = () => resolve(false);
                window.fail = reject;
            });
            true
            """)

        var prompts: [SaveBeforeLeaving.Question] = []
        var answer: ((SaveBeforeLeaving.Answer) -> Void)?
        var decisions: [Bool] = []
        func start() -> SaveBeforeLeaving {
            let request = SaveBeforeLeaving(web: web, ask: { question, respond in
                prompts.append(question)
                answer = respond
                return { done in
                    answer = nil
                    done()
                }
            }) { decisions.append($0) }
            request.start()
            return request
        }

        // Wait neither resolves the transition nor starts another save.
        let first = start()
        await until { prompts == [.slow] }
        answer?(.primary)
        precondition(decisions.isEmpty)
        _ = try await web.evaluateJavaScript("fail('write failed')")
        await until { prompts == [.slow, .failed] }
        let count = try await web.evaluateJavaScript("attempts") as? Int
        precondition(count == 1)
        answer?(.primary)
        _ = try await web.evaluateJavaScript("succeed()")
        await until { decisions == [true] }

        // The slow prompt is withdrawn if the save settles on its own.
        let second = start()
        await until { prompts.count == 3 }
        let staleWait = answer
        _ = try await web.evaluateJavaScript("fail('write failed')")
        await until { prompts.count == 4 }
        precondition(prompts.suffix(2) == [.slow, .failed])
        staleWait?(.cancel)
        precondition(decisions == [true])
        answer?(.leave)
        precondition(decisions == [true, true])

        // Cancel stays in the roll even if the outstanding write later succeeds.
        let third = start()
        await until { prompts.count == 5 }
        answer?(.cancel)
        _ = try await web.evaluateJavaScript("succeed()")
        let fourth = start()
        await until { prompts.count == 6 }
        _ = try await web.evaluateJavaScript("succeed()")
        await until { decisions.count == 4 }
        precondition(decisions == [true, true, false, true] && answer == nil)
        // A failed measurement rolled back its own edit. Stay without offering Retry.
        let fifth = start()
        _ = try await web.evaluateJavaScript("rolledBack()")
        await until { decisions.count == 5 }
        precondition(decisions.last == false && prompts.count == 6)
        withExtendedLifetime([first, second, third, fourth, fifth]) {}
    }

    static func until(_ ready: () -> Bool) async {
        for _ in 0..<500 {
            if ready() { return }
            try? await Task.sleep(nanoseconds: 10_000_000)
        }
        fatalError("Timed out waiting for the save or its dialog")
    }
}
