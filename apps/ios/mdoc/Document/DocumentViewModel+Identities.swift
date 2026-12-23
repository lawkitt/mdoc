import Foundation
import MdocFFI

/// Identities as a drawer (2026-11-06 grill, round 2): the list's state
/// buttons, Replace N, Looks like, and Select's bulk Replace, Keep and Same
/// as. Every change goes through the same core calls as the review bar and
/// offers Undo in a toast.
extension DocumentViewModel {
    /// "15 names · 4 to review".
    var identityCounts: (total: Int, toReview: Int) {
        let identities = snapshot.identities
        return (identities.count, identities.filter { $0.state == .proposed }.count)
    }

    /// Merge hints whose two identities are both still there: the Looks
    /// like cards.
    var identityHints: [(hint: LinkHint, from: Identity, into: Identity)] {
        snapshot.mergeHints.compactMap { hint in
            guard let from = snapshot.identities.first(where: { $0.id == hint.fromID }),
                  let into = snapshot.identities.first(where: { $0.id == hint.intoID }) else { return nil }
            return (hint, from, into)
        }
    }

    /// The round state button: a proposed name is replaced; after that it
    /// switches between Replaced and Kept. With only a question left on it,
    /// the button opens that and decides nothing.
    func toggle(_ identity: Identity) {
        guard !snapshot.onlyDoubtful(identity) else { return openDoubt(of: identity.id) }
        guard identity.state != .replaced || offersKeep else { return }
        let decision: Decision = identity.state == .replaced ? .keep : .replace
        decide(identities: [identity.id], decision)
    }

    /// Replace or Keep every mention of each identity, one undo step each;
    /// the toast's Undo takes them all back.
    func decide(identities ids: [IdentityID], _ decision: Decision) {
        guard !reviewWaitsForJob(), !ids.isEmpty, decision != .keep || offersKeep else { return }
        let names = ids.compactMap { id in snapshot.identities.first { $0.id == id }?.primaryWording }
        var steps = 0
        for id in ids {
            let before = snapshot.undoStep
            guard let first = snapshot.mentions(of: id).first(where: { $0.doubt == nil }) else { continue }
            guard decide(first.id, decision, scope: .all) else { break }
            if snapshot.undoStep != before { steps += 1 }
        }
        // Nothing but mentions in doubt: the question is what is left.
        guard steps > 0 else { return ids.count == 1 ? openDoubt(of: ids[0]) : () }
        Haptics.decision()
        let verb = decision == .replace ? String(localized: "Replaced") : String(localized: "Kept")
        let text = names.count == 1
            ? "\(verb) \(names[0])"
            : (decision == .replace ? String(localized: "\(steps) replaced") : String(localized: "\(steps) kept"))
        toast = undoToast(text + doubtsLeft(of: ids), steps: steps)
    }

    /// Not a name for every mention of each identity (ADR 0122), one undo
    /// step each; the toast's Undo takes them all back.
    func notAName(identities ids: [IdentityID]) {
        guard !reviewWaitsForJob(), !ids.isEmpty else { return }
        let names = ids.compactMap { id in snapshot.identities.first { $0.id == id }?.primaryWording }
        // Said as before: with the name gone, a question may be another's.
        let left = doubtsLeft(of: ids)
        var steps = 0
        for id in ids {
            guard let first = snapshot.mentions(of: id).first(where: { $0.doubt == nil }) else { continue }
            let before = snapshot.undoStep
            guard perform({ try session.notAName(first.id, scope: .all) }) else { break }
            if snapshot.undoStep != before { steps += 1 }
        }
        guard steps > 0 else { return }
        Haptics.decision()
        let text = names.count == 1
            ? String(localized: "Not a name: \(names[0])")
            : String(localized: "\(steps) marked Not a name")
        toast = undoToast(text + left, steps: steps)
    }

    /// Select › Same as: every selected identity joins the one mentioned
    /// most, which keeps its alias and restore wording.
    func merge(_ ids: [IdentityID]) {
        let identities = ids.compactMap { id in snapshot.identities.first { $0.id == id } }
        guard identities.count > 1, !reviewWaitsForJob(),
              let target = identities.max(by: { $0.mentionCount < $1.mentionCount }) else { return }
        var steps = 0
        for identity in identities where identity.id != target.id {
            let before = snapshot.undoStep
            guard perform({ try session.link(identity.id, into: target.id) }) else { break }
            if snapshot.undoStep != before { steps += 1 }
        }
        guard steps > 0 else { return }
        Haptics.decision()
        ReviewHint.dragMerge.learn()
        toast = undoToast(String(localized: "Same as \(target.primaryWording)"), steps: steps)
    }

    // MARK: Drag-to-merge

    /// Whether `dragged`, a row being dragged, may drop on `target`'s row:
    /// another name of this document (ADR 0106). A row takes no drop of
    /// itself, nor anything that isn't one of the names; nor does one the
    /// core lets no name join.
    func canMerge(_ dragged: IdentityID?, into target: IdentityID) -> Bool {
        guard let dragged, dragged != target else { return false }
        let names = snapshot.identities
        return names.contains { $0.id == dragged } && names.contains { $0.id == target && $0.joinable }
    }

    /// A name dropped on another: it joins the target, which keeps its alias
    /// and restore wording (the core's link, as desktop's drag, ADR 0025).
    /// One of another category is refused with the core's message, and
    /// nothing changes. One undo step, no confirmation: "PERSON_3 is now
    /// PERSON_1 · Undo".
    func dragMerge(_ dragged: IdentityID, into target: IdentityID) {
        guard canMerge(dragged, into: target) else { return }
        link(dragged, into: target) { from, into in String(localized: "\(from.alias) is now \(into.alias)") }
    }

    /// The Select demo (ADR 0114): the first time Select opens with two
    /// names or more, until the first drag-merge or Same as, or until it is
    /// dismissed.
    var offersSelectDemo: Bool {
        snapshot.identities.count >= 2 && ReviewHint.teachable.contains(.dragMerge)
    }

    /// A tap on a name in the list: the bar's full view on its first
    /// undecided mention, or its first.
    func openIdentity(_ id: IdentityID) {
        let mentions = sortedMentions(of: id)
        guard let first = mentions.first(where: { $0.state == .proposed }) ?? mentions.first else { return }
        open(first.id)
        updateReview {
            $0.setExpanded(true)
            $0.revealReviewed()
        }
    }

    /// " · 1 to review" after an action on all of some names, or of the
    /// document's: the mentions in doubt it left out.
    func doubtsLeft(of ids: [IdentityID]? = nil) -> String {
        let left = snapshot.identities.filter { ids?.contains($0.id) ?? true }.reduce(0) { $0 + $1.doubts }
        return left == 0 ? "" : " · " + String(localized: "\(left) to review")
    }

    private func undoToast(_ text: String, steps: Int) -> ToastMessage {
        ToastMessage(text: text, actionTitle: String(localized: "Undo")) { [weak self] in
            for _ in 0..<steps { self?.undoTapped() }
        }
    }
}
