import Foundation
import Observation
import UIKit

/// What the Restore with mdoc sheet shows.
enum RestoreSheet {
    case ready(RestoreViewModel)
    /// Nothing was shared as text.
    case noText
    /// mdoc's Vault or its key could not be opened: the error's own words.
    case failed(String)

    @MainActor
    static func make(
        text: String?, store: () throws -> any ReplyStore
    ) -> RestoreSheet {
        guard let text else { return .noText }
        do {
            return .ready(RestoreViewModel(store: try store(), reply: text))
        } catch {
            return .failed(error.localizedDescription)
        }
    }
}

/// Restores a shared AI reply in place for the Restore with mdoc extension,
/// and saves it in the Vault for the app to list. It uses one place at a
/// time, a Project or an Unfiled document, so aliases from different
/// places never mix (ADR 0084's rule): the one place whose copies for AI
/// carried the reply's aliases, else the one the user picks; never a
/// guess from the last copy or the order of places (#1781). It needs no
/// model.
@MainActor
@Observable
final class RestoreViewModel {
    let reply: String
    private let store: any ReplyStore
    private(set) var places: RestorePlaces
    private(set) var selected: RestorePlace?
    private(set) var result: RestoreResult?
    private(set) var errorMessage: String?
    /// The reply as saved with the selected place.
    private(set) var saved: SavedReply?
    /// The restored text shown was copied.
    private(set) var copied = false

    init(store: any ReplyStore, reply: String) {
        self.store = store
        self.reply = reply
        let places = store.places()
        self.places = places
        // Picked only when one place sent its aliases: with none or
        // several, or where they went could not be read, the user picks.
        let sent = Result { try store.sentFrom(reply).filter(places.contains) }
        unread = (try? sent.get()) == nil
        let only = (try? sent.get()).flatMap { $0.count == 1 ? $0.first : nil }
        selected = only
        restore()
    }

    /// Where the reply's aliases went could not be read.
    private let unread: Bool

    var selectedName: String? {
        selected.flatMap(places.name(of:))
    }

    func select(_ place: RestorePlace) {
        guard place != selected else { return }
        selected = place
        saved = nil
        copied = false
        restore()
    }

    private func restore() {
        guard let selected else {
            result = nil
            errorMessage =
                if places.isEmpty {
                    CoreError.noProject.errorDescription
                } else if unread {
                    String(localized: "mdoc could not read where this text was copied from. Choose the Project or document it came from.")
                } else {
                    String(localized: "Choose the Project or document this text came from.")
                }
            return
        }
        do {
            result = try store.restore(reply, with: selected)
            errorMessage = nil
        } catch {
            result = nil
            errorMessage = error.localizedDescription
        }
    }

    /// Saves the reply, as received, with the selected place: the app lists
    /// it there and shows it restored. Once per place.
    func save() {
        guard let selected, saved == nil else { return }
        do {
            let title = String(localized: "Reply to \(selectedName ?? "")")
            saved = try store.save(reply, with: selected, title: title)
            errorMessage = nil
        } catch {
            errorMessage = error.localizedDescription
        }
    }

    func copy(to pasteboard: UIPasteboard = .general) {
        guard let result else { return }
        RestoredPasteboard.copy(result.text, to: pasteboard)
        copied = true
    }
}
