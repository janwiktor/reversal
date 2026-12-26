// This Source Code Form is subject to the terms of the Mozilla Public License, v. 2.0. If a copy of the MPL was not distributed with this file, You can obtain one at https://mozilla.org/MPL/2.0/.

// The window around the page: opens a folder in the engine, and answers what the page asks of
// its shell. The page is the same one the Mac app and a browser get.

import PhotosUI
import SwiftUI
import UIKit
import UniformTypeIdentifiers
import WebKit

final class ShellViewController: UIViewController, WKScriptMessageHandlerWithReply, WKNavigationDelegate,
    UIDocumentPickerDelegate, PHPickerViewControllerDelegate
{
    private enum Pick {
        case openFolder, importFolder, importFiles
    }

    private var web: WKWebView!
    private let engine = Engine()
    private lazy var pageRequests = EngineSchemeHandler(engine: engine)
    private var folder: URL?
    private var leaving: SaveBeforeLeaving?
    /// The folder outside the app that we hold access to.
    private var scoped: URL?
    private var pick: Pick?
    private lazy var backgroundWork = BackgroundWork(engine: engine)
    /// Over the page from the launch until it's ready, or the start screen shows instead.
    private let loading = LoadingScreen()
    /// The page says when it has work running in the engine.
    private var busy = false {
        didSet {
            guard busy != oldValue else { return }
            busy ? backgroundWork.begin() : backgroundWork.end()
        }
    }

    override var preferredStatusBarStyle: UIStatusBarStyle { .lightContent }

    override func viewDidLoad() {
        super.viewDidLoad()
        // The page's --surround, so nothing flashes white or shows around it. The launch and
        // loading screens have it too.
        view.backgroundColor = UIColor(named: "LoadingBackground")

        let config = WKWebViewConfiguration()
        config.userContentController.addScriptMessageHandler(self, contentWorld: .page, name: "reversal")
        config.setURLSchemeHandler(pageRequests, forURLScheme: Engine.scheme)
        config.defaultWebpagePreferences.preferredContentMode = .desktop
        web = WKWebView(frame: .zero, configuration: config)
        web.navigationDelegate = self
        web.isOpaque = false
        web.backgroundColor = view.backgroundColor
        web.scrollView.isScrollEnabled = false
        web.scrollView.bounces = false
        web.scrollView.contentInsetAdjustmentBehavior = .never
        web.allowsLinkPreview = false
        #if DEBUG
            web.isInspectable = true
        #endif

        web.translatesAutoresizingMaskIntoConstraints = false
        view.addSubview(web)
        NSLayoutConstraint.activate([
            web.topAnchor.constraint(equalTo: view.safeAreaLayoutGuide.topAnchor),
            // To the screen's edge: the page fills the strip under the home indicator with what's
            // at its foot, and keeps its controls clear of it.
            web.bottomAnchor.constraint(equalTo: view.bottomAnchor),
            web.leadingAnchor.constraint(equalTo: view.safeAreaLayoutGuide.leadingAnchor),
            web.trailingAnchor.constraint(equalTo: view.safeAreaLayoutGuide.trailingAnchor),
        ])
        loading.cover(view)
    }

    private var started = false
    private var heat: NSObjectProtocol?

    /// Stops the engine's work for now. The frames in progress finish, and the page or the
    /// next visit to this folder offers the rest.
    private func stopForNow(then proceed: @escaping (Engine.Response) -> Void) {
        engine.request(
            "POST", "/api/export/cancel", headers: Engine.json, body: Data(#"{"later":true}"#.utf8),
            done: proceed
        )
    }

    /// A device at its hottest slows everything down and may shut the app. A save is the one
    /// thing here that keeps it hot, so it rests, and the rest of it waits.
    private func watchHeat() {
        heat = NotificationCenter.default.addObserver(
            forName: ProcessInfo.thermalStateDidChangeNotification, object: nil, queue: .main
        ) { [weak self] _ in
            guard let self, self.busy, ProcessInfo.processInfo.thermalState == .critical else { return }
            self.stopForNow { [weak self] response in
                // The last frames may already be running, with nothing left to resume.
                guard let status = response.json, status["task"] as? String == "save",
                      status["canceled"] as? Bool == true else { return }
                self?.tell("Saving paused", "This \(deviceName) is too hot to go on. Resume when it has cooled.")
            }
        }
    }

    override func didReceiveMemoryWarning() {
        super.didReceiveMemoryWarning()
        engine.trim()
    }

    override func viewDidAppear(_ animated: Bool) {
        super.viewDidAppear(animated)
        guard !started else { return }
        started = true
        watchHeat()
        watchUnlock()
        backgroundWork.onExpired = { [weak self] stopped in
            guard let self else { return stopped() }
            self.stopForNow { _ in stopped() }
        }
        // Scans that another app opened in Reversal come after the usual start.
        let then = { [weak self] in
            guard let self else { return }
            self.ready = true
            self.importWaitingScans()
        }
        // A card that's gone by now is no news: just ask what to open. Nor is a folder
        // outside the app that the free version doesn't work on.
        guard let last = Library.lastFolder(), Store.shared.allows(folder: last) else { return showHome(then: then) }
        show(folder: last) { [weak self] opened in
            opened ? then() : self?.showHome(then: then)
        }
    }

    // MARK: Engine

    /// The engine holds one folder at a time. `done` hears whether this one opened; if it
    /// didn't, none is open.
    private func show(folder url: URL, done: @escaping (Bool) -> Void = { _ in }) {
        let access = url.startAccessingSecurityScopedResource()
        busy = false
        pageRequests.paused = true
        engine.open(url) { [weak self] opened in
            guard let self else { return }
            // The engine used the folder that was open until now.
            self.scoped?.stopAccessingSecurityScopedResource()
            self.scoped = nil
            if opened {
                self.scoped = access ? url : nil
                self.folder = url
                Library.remember(folder: url)
                self.web.load(URLRequest(url: Engine.page))
            } else {
                if access { url.stopAccessingSecurityScopedResource() }
                self.folder = nil
            }
            done(opened)
        }
    }

    // The old page can still send a final write on pagehide, even after
    // Leave without saving. Only the new page may write into the new roll.
    func webView(_: WKWebView, didCommit _: WKNavigation!) {
        pageRequests.paused = false
    }

    /// The page stays in the app: nothing it shows leads anywhere else.
    func webView(
        _: WKWebView, decidePolicyFor action: WKNavigationAction,
        decisionHandler: @escaping (WKNavigationActionPolicy) -> Void
    ) {
        decisionHandler(action.request.url?.scheme == Engine.scheme ? .allow : .cancel)
    }

    func webViewWebContentProcessDidTerminate(_ webView: WKWebView) {
        webView.reload()
    }

    func webView(_: WKWebView, didFailProvisionalNavigation _: WKNavigation!, withError error: Error) {
        pageFailed(error)
    }

    func webView(_: WKWebView, didFail _: WKNavigation!, withError error: Error) {
        pageFailed(error)
    }

    /// A page that failed to load never says it's ready. One that was stopped for the next
    /// to load isn't a failure: that one will say so.
    private func pageFailed(_ error: Error) {
        if (error as? URLError)?.code != .cancelled { loading.lift() }
    }

    /// Backgrounding keeps the roll open. There is no transition to confirm.
    func rememberEdits() {
        guard folder != nil, leaving == nil else { return }
        web.callAsyncJavaScript(
            "await flushSettings()", arguments: [:], in: nil, in: .page,
            completionHandler: nil)
    }

    private func saveBeforeLeaving(then proceed: @escaping () -> Void) {
        guard leaving == nil else { return }
        guard folder != nil else { return proceed() }
        let request = SaveBeforeLeaving(web: web, ask: askAboutSettings) { [weak self] leave in
            self?.leaving = nil
            if leave { proceed() }
        }
        leaving = request
        request.start()
    }

    private func askAboutSettings(
        _ question: SaveBeforeLeaving.Question, answer: @escaping (SaveBeforeLeaving.Answer) -> Void
    ) -> SaveBeforeLeaving.Dismiss {
        let alert = UIAlertController(title: question.title, message: nil, preferredStyle: .alert)
        alert.addAction(UIAlertAction(title: question.primary, style: .default) { _ in answer(.primary) })
        alert.addAction(UIAlertAction(title: "Leave without saving", style: .destructive) { _ in answer(.leave) })
        alert.addAction(UIAlertAction(title: "Cancel", style: .cancel) { _ in answer(.cancel) })
        var retired = false
        presentAlert(alert, unless: { retired })
        return { done in
            retired = true
            // A write can finish even during the presentation animation.
            if alert.isBeingPresented, let transition = alert.transitionCoordinator {
                transition.animate(alongsideTransition: nil) { _ in
                    alert.dismiss(animated: false, completion: done)
                }
            } else if alert.presentingViewController != nil {
                alert.dismiss(animated: false, completion: done)
            } else {
                done()
            }
        }
    }

    /// Before another folder opens: ask if this one has work running, stop it, then let the
    /// page store its edits.
    private func leaveFolder(then proceed: @escaping () -> Void) {
        guard leaving == nil else { return }
        guard busy else { return saveBeforeLeaving(then: proceed) }
        let warning = UIAlertController(
            title: "Reversal is still working",
            message: "Stopping now finishes the frames in progress. The rest are offered when you open this folder again.", preferredStyle: .alert)
        warning.addAction(UIAlertAction(title: "Keep Working", style: .cancel))
        warning.addAction(UIAlertAction(title: "Stop", style: .destructive) { [weak self] _ in
            self?.stopWork { self?.saveBeforeLeaving(then: proceed) }
        })
        top.present(warning, animated: true)
    }

    /// Stops the engine's work and waits for the frames in progress. They still write to this
    /// folder, which the app may lose its access to once another one opens.
    private func stopWork(then proceed: @escaping () -> Void) {
        let stopping = UIAlertController(title: "Stopping…", message: "Finishing the frames in progress", preferredStyle: .alert)
        top.present(stopping, animated: true) { [weak self] in
            // For now: the rest is offered when this folder is next open.
            self?.stopForNow { _ in
                self?.whenIdle { self?.putAway(stopping, then: proceed) }
            }
        }
    }

    private func whenIdle(_ proceed: @escaping () -> Void) {
        engine.request("GET", "/api/export/status") { [weak self] response in
            guard let self, response.json?["running"] as? Bool == true else { return proceed() }
            DispatchQueue.main.asyncAfter(deadline: .now() + 0.3) { self.whenIdle(proceed) }
        }
    }

    // MARK: The page's requests

    /// What the page learns when it asks what this shell does differently: see `shell` in the
    /// page's `app.js`. The page stays the same everywhere, and adapts itself to this.
    private var capabilities: [String: Any] {
        ["export": true, "rolls": true, "sharesSaves": !Store.shared.unlocked]
    }

    /// Requests from the page, which is served by our own engine, in this process. Every one
    /// gets an answer, since the page holds a promise for it.
    func userContentController(
        _: WKUserContentController, didReceive message: WKScriptMessage,
        replyHandler: @escaping (Any?, String?) -> Void
    ) {
        let body = message.body as? [String: Any] ?? [:]
        switch body["action"] as? String {
        case "capabilities": return replyHandler(capabilities, nil)
        case "chooseFolder": showHome()
        case "busy": busy = body["busy"] as? Bool ?? false
        case "ready": loading.lift()
        case "reveal":
            buttonPlace = Self.place(body["from"])
            // A save that ends shares by itself only with the page in view: not over the start
            // screen or a question. The toolbar can share the saved DNGs later.
            let unasked = body["unasked"] as? Bool ?? false
            savedDngs { [weak self] dngs in
                guard let self, !unasked || self.presentedViewController == nil else { return }
                self.showExport(dngs)
            }
        case "export":
            buttonPlace = Self.place(body["from"])
            positives(of: body["files"] as? [String] ?? []) { [weak self] dngs in self?.showExport(dngs) }
        default: break
        }
        replyHandler(nil, nil)
    }

    // MARK: Getting scans in

    private var top: UIViewController {
        var controller: UIViewController = self
        while let next = controller.presentedViewController, !next.isBeingDismissed { controller = next }
        return controller
    }

    private func showHome(then: (() -> Void)? = nil) {
        let actions = HomeActions(
            openFolder: { [weak self] in self?.choose(.openFolder, [.folder]) },
            importFolder: { [weak self] in self?.choose(.importFolder, [.folder]) },
            importFiles: { [weak self] in self?.choose(.importFiles, [.rawImage], many: true) },
            importPhotos: { [weak self] in self?.choosePhotos() },
            open: { [weak self] url in self?.switchTo(url) },
            close: { [weak self] in self?.dismiss(animated: true) },
            exportDngs: { [weak self] roll in
                self?.buttonPlace = nil
                self?.showExport(roll.dngFiles())
            },
            rename: { [weak self] roll, name, done in self?.rename(roll, to: name, then: done) },
            delete: { [weak self] roll, done in self?.delete(roll, then: done) },
            unlock: { [weak self] in self?.showUnlock() },
            hasOpenFolder: { [weak self] in self?.folder != nil },
            isOpen: { [weak self] roll in self?.isOpen(roll) == true })
        let home = UIHostingController(rootView: HomeView(lastFolder: Library.lastFolder(), actions: actions))
        home.modalPresentationStyle = .formSheet
        home.isModalInPresentation = folder == nil
        self.home = home
        loading.lift()
        top.present(home, animated: true, completion: then)
    }

    /// The start screen, while it's up. With no folder open it can't be put away.
    private weak var home: UIViewController?

    private func isOpen(_ roll: Roll) -> Bool {
        folder?.standardizedFileURL == roll.url.standardizedFileURL
    }

    /// A roll that's open has to close before its folder moves or goes: the engine holds it,
    /// and may be saving into it. `change` then runs with the engine closed.
    private func closing(_ roll: Roll, then change: @escaping (_ wasOpen: Bool) -> Void) {
        guard isOpen(roll) else { return change(false) }
        let close = { [weak self] in
            self?.engine.close {
                self?.folder = nil
                self?.busy = false
                self?.home?.isModalInPresentation = true
                change(true)
            }
        }
        let save = { self.saveBeforeLeaving { close() } }
        busy ? stopWork(then: save) : save()
    }

    /// Opens a roll again behind the start screen, which stays up, after a change to it.
    private func reopen(_ url: URL, then done: @escaping () -> Void) {
        show(folder: url) { [weak self] opened in
            self?.home?.isModalInPresentation = !opened
            done()
        }
    }

    private func rename(_ roll: Roll, to name: String, then done: @escaping () -> Void) {
        closing(roll) { [weak self] wasOpen in
            guard let self else { return }
            var now = roll.url
            do {
                now = try Library.rename(roll, to: name)
            } catch {
                self.tell("Could not rename \(roll.name)", error.localizedDescription)
            }
            wasOpen ? self.reopen(now, then: done) : done()
        }
    }

    private func delete(_ roll: Roll, then done: @escaping () -> Void) {
        closing(roll) { [weak self] wasOpen in
            guard let self else { return }
            do {
                try Library.delete(roll)
                // The page still shows the roll that's gone, behind a start screen that now stays.
                if wasOpen { self.web.loadHTMLString("", baseURL: Engine.page) }
            } catch {
                self.tell("Could not delete \(roll.name)", error.localizedDescription)
                if wasOpen { return self.reopen(roll.url, then: done) }
            }
            done()
        }
    }

    private func choose(_ what: Pick, _ types: [UTType], many: Bool = false) {
        // Folders, in place or copied in with all that a card holds, come with the full version.
        if what != .importFiles, !Store.shared.unlocked {
            return showUnlock(what == .openFolder ? .folderInPlace : .folderImport)
        }
        pick = what
        let picker = UIDocumentPickerViewController(forOpeningContentTypes: types, asCopy: false)
        picker.allowsMultipleSelection = many
        picker.delegate = self
        top.present(picker, animated: true)
    }

    func documentPicker(_: UIDocumentPickerViewController, didPickDocumentsAt urls: [URL]) {
        guard let first = urls.first else { return }
        // The folder picker can hand over a file, from a search or its recent items.
        if let again = pick, [.openFolder, .importFolder].contains(again), Library.isFile(first) {
            return tell("\(first.lastPathComponent) is a file", "Choose the folder that holds the scans.") { [weak self] in
                self?.choose(again, [.folder])
            }
        }
        switch pick {
        case .openFolder: switchTo(first)
        case .importFolder: runImport(urls, rollName: first.lastPathComponent)
        case .importFiles:
            let parent = first.deletingLastPathComponent().lastPathComponent
            runImport(urls, rollName: parent)
        case nil: break
        }
    }

    /// The start is over: a folder is open or the start screen is up.
    private var ready = false
    /// An import is on screen. One at a time: each has a panel, and ends by opening its roll.
    private var importing = false
    /// Scans other apps opened in Reversal, until it can take them.
    private var waitingScans: [URL] = []

    /// Scans opened from another app, such as Files or Mail. They join a roll and that roll
    /// opens: one named for their folder if they were opened where they are, or for the day if
    /// they came as copies, which iOS leaves in the app's inbox.
    func open(scans: [URL]) {
        waitingScans += scans
        importWaitingScans()
    }

    private func importWaitingScans() {
        guard ready, !importing, let first = waitingScans.first else { return }
        let copies = Library.isInInbox(first)
        let scans = waitingScans.filter { Library.isInInbox($0) == copies }
        waitingScans.removeAll { Library.isInInbox($0) == copies }
        let roll = copies ? "Opened \(Library.today())" : first.deletingLastPathComponent().lastPathComponent
        runImport(scans, rollName: roll)
    }

    /// The roll that photos go into: one a day.
    private static func photosRoll() -> String { "Photos \(Library.today())" }

    private func choosePhotos() {
        // A full roll can't take any: say so before choosing, not after.
        let room = Store.shared.room(in: Library.roll(named: Self.photosRoll()))
        if room == 0 { return showUnlock(.bigRoll) }
        // Without a library to read, the picker runs on its own and asks for no access.
        var choice = PHPickerConfiguration()
        choice.filter = .images
        // The picker itself says so when the room left in the free version's roll is taken.
        choice.selectionLimit = room ?? 0
        // As they are: a raw photo must not arrive as a JPEG made from it.
        choice.preferredAssetRepresentationMode = .current
        let picker = PHPickerViewController(configuration: choice)
        picker.delegate = self
        top.present(picker, animated: true)
    }

    func picker(_ picker: PHPickerViewController, didFinishPicking results: [PHPickerResult]) {
        picker.dismiss(animated: true) { [weak self] in
            guard let self, !results.isEmpty else { return }
            self.runPhotosImport(results.map(\.itemProvider), rollName: Self.photosRoll())
        }
    }

    private func runPhotosImport(_ photos: [NSItemProvider], rollName: String) {
        // The roll is named once, for the check and the copy alike. The day may have turned
        // while choosing, for another roll with its own room.
        let roll = Library.roll(named: rollName)
        if let room = Store.shared.room(in: roll), photos.count > room {
            return showUnlock(.bigRoll)
        }
        let importer = PhotosImporter()
        importPanel("Getting photos…", stop: importer.cancel) { [weak self] panel, progress in
            importer.run(photos: photos, into: roll, progress: progress) { result, notRaw in
                self?.imported(result, panel: panel, notRaw: notRaw)
            }
        }
    }

    private func switchTo(_ url: URL) {
        guard Store.shared.allows(folder: url) else { return showUnlock(.folderInPlace) }
        leaveFolder { [weak self] in
            guard let self else { return }
            self.dismissAll {
                self.show(folder: url) { opened in
                    guard !opened else { return }
                    self.showHome()
                    self.tell("Could not open \(url.lastPathComponent)", "Check that it's still connected.")
                }
            }
        }
    }

    private func dismissAll(then proceed: @escaping () -> Void) {
        if presentedViewController == nil { return proceed() }
        dismiss(animated: true, completion: proceed)
    }

    /// Dismisses a panel from what presented it, which also puts away anything shown over it.
    /// Asked of the panel itself, a dismissal takes only what's over it and leaves it up.
    private func putAway(_ panel: UIViewController, then proceed: @escaping () -> Void) {
        guard let presenter = panel.presentingViewController else { return proceed() }
        presenter.dismiss(animated: true, completion: proceed)
    }

    private func runImport(_ sources: [URL], rollName: String) {
        // Named once, for the check and the copy alike: a name of the day may turn meanwhile.
        let roll = Library.roll(named: rollName)
        if let locked = Store.shared.refusal(importing: sources, into: roll) {
            Library.clearFromInbox(sources)
            // Scans that came separately aren't refused with these: they go on once the sheet
            // has been read.
            return showUnlock(locked) { [weak self] in self?.importWaitingScans() }
        }
        let importer = Importer()
        importPanel("Finding scans…", stop: importer.cancel) { [weak self] panel, progress in
            importer.run(sources: sources, into: roll, progress: progress) { result in
                self?.imported(result, panel: panel)
            }
        }
    }

    /// The panel an import shows while it runs, with its count and a Stop. `start` runs once
    /// it's up, since a panel that's still arriving can't be dismissed.
    private func importPanel(
        _ message: String, stop: @escaping () -> Void,
        start: @escaping (UIAlertController, _ progress: @escaping (Int, Int) -> Void) -> Void
    ) {
        let panel = UIAlertController(title: "Importing", message: message, preferredStyle: .alert)
        panel.addAction(UIAlertAction(title: "Stop", style: .cancel) { _ in stop() })
        importing = true
        top.present(panel, animated: true) {
            start(panel) { finished, total in panel.message = "\(finished) of \(total)" }
        }
    }

    /// How an import ends: its roll opens, or there's a word on why there's nothing to open.
    /// `notRaw` counts chosen photos that were left out for not being raw.
    private func imported(_ result: Importer.Result, panel: UIAlertController, notRaw: Int = 0) {
        let arrived = result.copied + result.skipped
        // The import is over once its word is read. Scans that came in meanwhile then go
        // first, and the last import opens its roll.
        let moveOn = { (open: Bool) in
            self.importing = false
            if !self.waitingScans.isEmpty {
                self.importWaitingScans()
            } else if open {
                self.switchTo(result.roll)
            }
        }
        putAway(panel) {
            NotificationCenter.default.post(name: .rollsChanged, object: nil)
            if result.canceled {
                // Stopped: nothing to say, and nothing opens over what the user went on to.
                moveOn(false)
            } else if !result.failed.isEmpty {
                // What did arrive is still worth opening.
                self.tell(
                    "Could not import \(counted(result.failed.count, "file"))",
                    result.failed.joined(separator: "\n")
                ) { moveOn(arrived > 0) }
            } else if arrived == 0, notRaw > 0 {
                self.tell(
                    "No raw photos there",
                    "Reversal converts the raw file of a scan. A JPEG or HEIC has lost what it measures."
                ) { moveOn(false) }
            } else if arrived == 0 {
                self.tell("No scans there", "Choose a folder or files with NEF, CR2, ARW, RAF or DNG scans.") {
                    moveOn(false)
                }
            } else if notRaw > 0 {
                let photos = notRaw == 1 ? "1 photo isn't raw and was" : "\(notRaw) photos aren't raw and were"
                self.tell("Imported \(counted(arrived, "raw photo"))", "\(photos) left out") { moveOn(true) }
            } else {
                moveOn(true)
            }
        }
    }

    // MARK: The full version

    /// Offers the full version, over whatever is on top: from the start screen's own button, or
    /// with a word on what was chosen that the free version leaves out. `then` runs once the
    /// sheet is gone.
    private func showUnlock(_ locked: Locked? = nil, then: @escaping () -> Void = {}) {
        let sheet = UIHostingController(rootView: UnlockView(note: locked?.note).onDisappear(perform: then))
        sheet.modalPresentationStyle = .formSheet
        top.present(sheet, animated: true)
    }

    private var unlockWatch: NSObjectProtocol?

    /// Asks the App Store what's owned. When that changes, the page hears that its shell does
    /// things differently now, and asks what, as it did when it loaded.
    private func watchUnlock() {
        unlockWatch = NotificationCenter.default.addObserver(
            forName: .unlockChanged, object: nil, queue: .main
        ) { [weak self] _ in
            self?.web.evaluateJavaScript("dispatchEvent(new Event('shellchange'))")
        }
        Store.shared.start()
    }

    // MARK: Getting DNGs out

    /// The DNGs of the last save, from the engine. None while the engine is on to other work.
    private func savedDngs(_ done: @escaping ([URL]) -> Void) {
        engine.request("GET", "/api/export/status") { response in
            let status = response.json
            let finishedSave = status?["task"] as? String == "save" && status?["running"] as? Bool == false
            let paths = finishedSave ? status?["saved_paths"] as? [String] ?? [] : []
            done(paths.map { URL(fileURLWithPath: $0) })
        }
    }

    /// The DNGs of these frames, for the ones that have one.
    private func positives(of files: [String], _ done: @escaping ([URL]) -> Void) {
        let body = (try? JSONSerialization.data(withJSONObject: ["files": files])) ?? Data()
        engine.request("POST", "/api/positives", headers: Engine.json, body: body) { response in
            let paths = response.json?["paths"] as? [String] ?? []
            done(paths.map { URL(fileURLWithPath: $0) })
        }
    }

    /// What a save to Photos shows while it runs: only the latest one's.
    private weak var savingHUD: SaveHUD?

    /// Hands DNGs on with the system's share sheet, which has Photos, Files and other apps.
    /// Photos gets them through our own Save to Photos: the sheet's Save Image would save only
    /// the preview inside each DNG.
    private func showExport(_ dngs: [URL]) {
        guard !dngs.isEmpty else { return }
        var hud: SaveHUD?
        let toPhotos = SaveToPhotos()
        toPhotos.report = { [weak self, weak toPhotos] report in
            guard let self else { return }
            switch report {
            case .started(let total, let name):
                self.savingHUD?.dismiss()
                hud = SaveHUD(total: total, name: name) { toPhotos?.stop() }
                self.savingHUD = hud
                if let scene = self.view.window?.windowScene { hud?.show(in: scene) }
            case .progress(let done): hud?.update(done: done)
            case .finished(let saved, let stopped): hud?.finish(saved: saved, stopped: stopped)
            case .failed(let title, let message):
                hud?.dismiss()
                self.tell(title, message)
            }
        }
        let sheet = UIActivityViewController(activityItems: dngs, applicationActivities: [toPhotos])
        sheet.excludedActivityTypes = [.saveToCameraRoll]
        anchor(sheet)
        top.present(sheet, animated: true)
    }

    /// Where the page's button is, in the web view, as the page said with its request.
    private var buttonPlace: CGRect?

    private static func place(_ from: Any?) -> CGRect? {
        guard let r = from as? [Double], r.count == 4 else { return nil }
        return CGRect(x: r[0], y: r[1], width: r[2], height: r[3])
    }

    /// Points a popover at the page's button, as iPad requires, or at the middle of what's on
    /// top when the request didn't come from the page.
    private func anchor(_ popover: UIViewController) {
        let (view, place): (UIView, CGRect) =
            if let buttonPlace, top === self { (web, buttonPlace) } else {
                (top.view, CGRect(x: top.view.bounds.midX, y: top.view.bounds.midY, width: 0, height: 0))
            }
        popover.popoverPresentationController?.sourceView = view
        popover.popoverPresentationController?.sourceRect = place
        if view !== web { popover.popoverPresentationController?.permittedArrowDirections = [] }
    }

    private func presentAlert(_ alert: UIAlertController, unless retired: @escaping () -> Bool = { false }) {
        guard !retired() else { return }
        // UIKit drops an alert presented while something on screen is still going away, such as
        // the share sheet after one of its actions: wait for it.
        var going = presentedViewController
        while let next = going, !next.isBeingDismissed { going = next.presentedViewController }
        if let coordinator = going?.transitionCoordinator {
            coordinator.animate(alongsideTransition: nil) { [weak self] _ in
                self?.presentAlert(alert, unless: retired)
            }
            return
        }
        top.present(alert, animated: true)
    }

    /// Says what needs reading, over whatever is on top. `then` runs once it's read.
    private func tell(_ title: String, _ message: String, then: (() -> Void)? = nil) {
        let alert = UIAlertController(title: title, message: message, preferredStyle: .alert)
        alert.addAction(UIAlertAction(title: "OK", style: .default) { _ in then?() })
        presentAlert(alert)
    }
}
