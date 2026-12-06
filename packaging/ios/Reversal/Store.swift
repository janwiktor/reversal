// This Source Code Form is subject to the terms of the Mozilla Public License, v. 2.0. If a copy of the MPL was not distributed with this file, You can obtain one at https://mozilla.org/MPL/2.0/.

// The full version, which the app calls Reversal Pro: one purchase through the App Store that unlocks what the free version leaves
// out, for good. The App Store keeps the purchase and its price; the app asks whether it's owned,
// and decides here what the free version may do.

import OSLog
import StoreKit

extension Notification.Name {
    /// The full version was unlocked, or a refund locked it again.
    static let unlockChanged = Notification.Name("unlockChanged")
}

/// What the free version leaves out, as the unlock sheet says it when one of them was chosen.
enum Locked {
    case folderInPlace, folderImport, card, bigRoll

    var note: String {
        switch self {
        case .folderInPlace: "Working on a folder in place needs Reversal Pro"
        case .folderImport: "Importing a folder or a card needs Reversal Pro"
        case .card: "Importing from a card or a drive needs Reversal Pro"
        case .bigRoll: "Rolls of more than \(Store.freeRollSize) scans need Reversal Pro"
        }
    }
}

@MainActor
final class Store: ObservableObject {
    static let shared = Store()

    /// The product in App Store Connect, and in Reversal.storekit for testing.
    nonisolated static let fullVersion = "io.github.janwiktor.reversal.full"
    /// Every product that unlocks the full version: owning any one does. Another, such as a
    /// supporter's edition, goes here, and in what the sheet offers.
    nonisolated static let unlocking: Set<String> = [fullVersion]
    /// How many scans a roll holds in the free version, however many imports brought them.
    nonisolated static let freeRollSize = 10

    /// What the unlock sheet can sell: the product comes from the App Store, with its price.
    /// The App Store may not answer, or may answer that it has no such product to sell.
    enum Offer {
        case loading, ready(Product), unreachable, unavailable
    }

    enum Outcome {
        /// `unlisted`: paid for, but the App Store doesn't list it as owned.
        case unlocked, pending, canceled, unlisted
    }

    /// Why a purchase didn't unlock, for Console: the sheet has room for a line only.
    nonisolated static let log = Logger(subsystem: Bundle.main.bundleIdentifier ?? "Reversal", category: "store")

    @Published private(set) var unlocked: Bool
    @Published private(set) var offer = Offer.loading

    /// The last answer is kept, so the app starts as it was left: the App Store's own answer
    /// takes a moment, and comes after the start has chosen what to open.
    private static let unlockedKey = "unlocked"
    private var updates: Task<Void, Never>?

    private init() {
        unlocked = UserDefaults.standard.bool(forKey: Self.unlockedKey)
    }

    /// Asks the App Store what's owned, and listens for what changes while the app runs: a
    /// purchase that was waiting for approval, one made on another device, a refund.
    func start() {
        guard updates == nil else { return }
        updates = Task { [weak self] in
            for await update in Transaction.updates {
                if case .verified(let transaction) = update { await transaction.finish() }
                await self?.refresh()
            }
        }
        Task { await refresh() }
    }

    /// What's owned now. StoreKit keeps this on the device, so it answers offline too, and
    /// leaves out what was refunded.
    func refresh() async {
        var owned = false
        for await entitlement in Transaction.currentEntitlements {
            switch entitlement {
            case .verified(let transaction):
                if Self.unlocking.contains(transaction.productID), transaction.revocationDate == nil { owned = true }
            case .unverified(let transaction, let error):
                Self.log.error("Not counted, unverified: \(transaction.productID, privacy: .public): \(String(describing: error), privacy: .public)")
            }
        }
        // A purchase can be missing from that list and still be the product's latest
        // transaction: seen on a device with Xcode's test store. For a purchase that's made
        // once and kept, the latest transaction says as much: owned unless it was taken back.
        if !owned {
            for product in Self.unlocking {
                guard case .verified(let transaction)? = await Transaction.latest(for: product),
                    transaction.revocationDate == nil
                else { continue }
                Self.log.notice("Owned by its latest transaction, not listed as an entitlement: \(product, privacy: .public), transaction \(transaction.id)")
                owned = true
            }
        }
        guard owned != unlocked else { return }
        unlocked = owned
        UserDefaults.standard.set(owned, forKey: Self.unlockedKey)
        NotificationCenter.default.post(name: .unlockChanged, object: nil)
    }

    /// Gets the product and its price. Offline, or before the product is for sale in the
    /// store, there's none to offer, and the sheet says which and lets the user try again.
    func loadOffer() async {
        if case .ready = offer { return }
        offer = .loading
        guard let products = try? await Product.products(for: [Self.fullVersion]) else {
            offer = .unreachable
            return
        }
        offer = products.first.map(Offer.ready) ?? .unavailable
    }

    /// What became of a purchase the sheet started. One that awaits approval, as with Ask to
    /// Buy, arrives later through `Transaction.updates`.
    func finish(_ result: Product.PurchaseResult) async throws -> Outcome {
        switch result {
        case .success(let verification):
            let transaction = try verification.payloadValue
            await transaction.finish()
            await refresh()
            if unlocked { return .unlocked }
            Self.log.error("Bought, but not among what's owned: \(transaction.productID, privacy: .public), transaction \(transaction.id)")
            return .unlisted
        case .pending: return .pending
        case .userCancelled: return .canceled
        @unknown default: return .canceled
        }
    }

    /// Asks the App Store again for this account's purchases, as after a new install. Returns
    /// whether the full version is among them.
    func restore() async throws -> Bool {
        try await AppStore.sync()
        await refresh()
        return unlocked
    }

    // MARK: What the free version may do

    /// The free version works on the rolls in the app, not on a folder elsewhere. Settings stay
    /// with a roll in the app, so none are saved next to the user's own scans either.
    func allows(folder url: URL) -> Bool {
        unlocked || Library.isInApp(url)
    }

    /// Why the free version won't import these into that roll, or nil if it will: files from
    /// Files, up to a small roll's worth.
    func refusal(importing sources: [URL], into roll: URL) -> Locked? {
        if unlocked { return nil }
        if sources.contains(where: Self.isFolder) { return .folderImport }
        if Library.scans(in: roll).count + Self.newScans(sources, in: roll) > Self.freeRollSize { return .bigRoll }
        if sources.contains(where: Self.isOnCard) { return .card }
        return nil
    }

    /// How many more scans the free version takes into that roll; nil if there's no limit.
    func room(in roll: URL) -> Int? {
        unlocked ? nil : max(0, Self.freeRollSize - Library.scans(in: roll).count)
    }

    /// How many frames these would add to the roll: importing again adds only what isn't there
    /// yet. The import compares contents to know a scan it has; reading every file here, from
    /// iCloud too, would hold up the screen, so one of the same name and size counts as there.
    /// A size that can't be read counts as a new frame.
    private static func newScans(_ sources: [URL], in roll: URL) -> Int {
        var seen = Set<String>()
        return sources.filter { source in
            let name = source.lastPathComponent
            guard isScan(name) else { return false }
            guard let size = Library.values(of: source, [.fileSizeKey])?.fileSize else { return true }
            // The same scan chosen twice, as from a search, arrives once.
            guard seen.insert("\(size) \(name)").inserted else { return false }
            return !Library.holds(roll, name: name, size: size)
        }.count
    }

    private static func isFolder(_ url: URL) -> Bool {
        Library.values(of: url, [.isDirectoryKey])?.isDirectory == true
    }

    /// Whether a file is on storage that comes out: a card in a reader, or a drive plugged in.
    /// Only a volume that says so counts, so a file is never refused by mistake.
    private static func isOnCard(_ url: URL) -> Bool {
        let volume = Library.values(of: url, [.volumeIsRemovableKey, .volumeIsEjectableKey])
        return volume?.volumeIsRemovable == true || volume?.volumeIsEjectable == true
    }
}
