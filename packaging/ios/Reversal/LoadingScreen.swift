// This Source Code Form is subject to the terms of the Mozilla Public License, v. 2.0. If a copy of the MPL was not distributed with this file, You can obtain one at https://mozilla.org/MPL/2.0/.

// What shows from the launch until the page can be used: the app's icon in the middle, as on the
// launch screen, with the system's spinner under it. The launch screen can't move, so this takes
// its place in the first frame, with the icon where it was, and adds the spinner.

import UIKit
import WebKit

final class LoadingScreen: UIView {
    /// The icon's side in points: the size its pictures are drawn for, see `loading-icon.sh`, which
    /// is also the size the launch screen shows them at.
    private static let iconSide: CGFloat = 120
    /// From the icon's lower edge to the spinner's center.
    private static let spinnerBelow: CGFloat = 44
    /// A page that never says it's ready, whatever the reason, mustn't keep the app covered.
    private static let longest: TimeInterval = 10

    private let icon = UIImageView(image: UIImage(named: "LoadingIcon"))
    private let spinner = UIActivityIndicatorView(style: .medium)
    private var lifted = false

    /// Covers `view` from now until `lift`.
    func cover(_ view: UIView) {
        // The launch screen's color and picture, from `UILaunchScreen` in Info.plist.
        backgroundColor = UIColor(named: "LoadingBackground")
        frame = view.bounds
        autoresizingMask = [.flexibleWidth, .flexibleHeight]
        addSubview(icon)
        addSubview(spinner)
        spinner.startAnimating()
        view.addSubview(self)
        DispatchQueue.main.asyncAfter(deadline: .now() + Self.longest) { [weak self] in self?.lift() }
    }

    override func layoutSubviews() {
        super.layoutSubviews()
        // In the middle of the screen, not of the safe area: that's where the launch screen has it.
        let side = Self.iconSide
        icon.frame = CGRect(x: bounds.midX - side / 2, y: bounds.midY - side / 2, width: side, height: side)
        spinner.center = CGPoint(x: bounds.midX, y: icon.frame.maxY + Self.spinnerBelow)
    }

    /// Uncovers the app, the first time it's asked. It never comes back: a return from the
    /// background finds the page as it was left.
    func lift() {
        guard !lifted else { return }
        lifted = true
        isUserInteractionEnabled = false
        guard !UIAccessibility.isReduceMotionEnabled else { return removeFromSuperview() }
        UIView.animate(withDuration: 0.25, delay: 0, options: .curveEaseOut) {
            self.alpha = 0
        } completion: { _ in
            self.removeFromSuperview()
        }
    }
}

/// A page that failed to load never says it's ready.
extension ShellViewController {
    func webView(_: WKWebView, didFailProvisionalNavigation _: WKNavigation!, withError _: Error) {
        loading.lift()
    }

    func webView(_: WKWebView, didFail _: WKNavigation!, withError _: Error) {
        loading.lift()
    }
}
