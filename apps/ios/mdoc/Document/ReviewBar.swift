import SwiftUI

/// The docked review bar (ADR 0098): it takes the bottom bar's place while
/// reviewing, leaves the text scrollable and tappable above it, and never
/// closes to step. Top to bottom: grabber, progress line, a hint line now
/// and then, the swipeable review card with peeks of its neighbors, the
/// mentions when pulled up, then Undo, Keep and Replace.
///
/// The bar follows the finger: drag the grabber, the progress line or the
/// card up for the identity's mentions and down again (docs/specs/mobile.md).
/// It settles compact or full; dragging down on the compact bar springs
/// back, and only × ends review.
struct ReviewBar: View {
    @Bindable var model: DocumentViewModel
    /// The most the mentions may take, so the active name stays in view
    /// (about 60% of the screen with the compact bar).
    var detailsHeight: CGFloat = 260

    @Environment(\.accessibilityReduceMotion) private var reduceMotion
    /// The card's one-time nudge.
    @State private var drag: CGFloat = 0
    /// The finger on the header, the mentions and the card. Gesture state, so
    /// a cancelled drag (a notification, leaving the app) resets it, with a
    /// spring.
    @GestureState(resetTransaction: Transaction(animation: ReviewBar.settle)) private var headerPull: CGFloat = 0
    @GestureState(resetTransaction: Transaction(animation: ReviewBar.settle)) private var detailsPull: CGFloat = 0
    @GestureState(resetTransaction: Transaction(animation: ReviewBar.settle)) private var cardDrag = CardDrag()
    /// The mentions' own height, when less than the cap.
    @State private var contentHeight: CGFloat = 0
    @State private var detailsAtTop = true
    /// The mentions' scroll, back at the top each time they open.
    @State private var detailsScroll = ScrollPosition(edge: .top)
    @State private var grabberLift: CGFloat = 0
    @Environment(\.preferences) private var preferences

    /// A drag on the card: its axis, fixed by the first movement, and how
    /// far up or down (the pager moves its strip sideways).
    struct CardDrag: Equatable {
        var axis: Axis?
        var dy: CGFloat = 0
    }

    /// How the bar settles when a finger lets go.
    static let settle = Animation.spring(response: 0.35, dampingFraction: 0.86)

    /// The bar's vertical drag, up negative, while a finger is on it.
    private var pull: CGFloat {
        headerPull + detailsPull + (cardDrag.axis == .vertical ? cardDrag.dy : 0)
    }

    /// The full height of the mentions: their own height up to the cap.
    private var fullHeight: CGFloat {
        contentHeight > 0 ? min(detailsHeight, contentHeight) : detailsHeight
    }

    /// How far open the bar is, following the finger.
    private var openHeight: CGFloat {
        (model.barExpanded ? fullHeight : 0) - pull
    }

    /// The mentions' visible height: rubber-banded past full.
    private var shownHeight: CGFloat {
        let open = openHeight
        if open <= 0 { return 0 }
        return open > fullHeight ? fullHeight + (open - fullHeight) / 4 : open
    }

    /// Below compact the bar gives a little, then springs back.
    private var sag: CGFloat {
        openHeight < 0 ? -openHeight / 5 : 0
    }

    var body: some View {
        if let candidate = model.reviewedCandidate {
            VStack(spacing: 6) {
                header
                if let hint = model.hint {
                    ReviewHintLine(hint: hint) { model.learn(hint) }
                        .transition(.opacity)
                }
                ReviewPager(model: model, candidate: candidate, nudge: drag)
                    .simultaneousGesture(cardPullGesture)
                // The chips stay put while the names swipe (#1070), lined up
                // with the card's words; a new card's cross-fade in.
                ReviewCard(model: model, candidate: candidate, part: .controls)
                    .id(candidate.id)
                    .transition(.opacity)
                    .padding(.horizontal, ReviewBarMetrics.cardInset + Space.s)
                    .simultaneousGesture(cardPullGesture)
                VStack(spacing: 0) {
                    // Always built, at no height while the bar is compact, so
                    // the bar knows where full is before it opens; spaced
                    // like the rest while open or while a finger drags it.
                    details(candidate)
                        .padding(.bottom, detailsShown ? 6 : 0)
                    ReviewButtons(model: model, candidate: candidate)
                }
            }
            .padding(.horizontal, Space.m)
            .padding(.bottom, Space.xs)
            .frame(maxWidth: ReviewBarMetrics.maxWidth)
            .frame(maxWidth: .infinity)
            .background(.bar)
            .offset(y: sag)
            // The bar's text stops growing at AX2, as the system's bars do;
            // a long press shows a label in the large content viewer.
            .dynamicTypeSize(...DynamicTypeSize.accessibility2)
            .animation(Motion.fade, value: model.hint)
            .accessibilityElement(children: .contain)
            .accessibilityIdentifier("review-bar")
            .background { keyboardShortcuts(candidate) }
            .task(id: candidate.id) { await nudgeOnce() }
            .onChange(of: model.review.cardsSeen) { _, seen in
                if seen == 3 { Task { await bounceGrabberOnce() } }
            }
        }
    }

    /// A hardware keyboard gets desktop's keys (ADR 0098): Return Replace,
    /// K Keep, ← → step, ⌘. (or Esc) ends review. ⌘Z and ⇧⌘Z come from the undo
    /// manager.
    private func keyboardShortcuts(_ candidate: Candidate) -> some View {
        Group {
            Button("Replace") { key(.return, candidate) }
                .keyboardShortcut(.return, modifiers: [])
            Button("Keep") { key(.keep, candidate) }
                .keyboardShortcut("k", modifiers: [])
            Button("Previous") { ReviewPager.step(model, -1, reduceMotion: reduceMotion) }
                .keyboardShortcut(.leftArrow, modifiers: [])
            Button("Next") { ReviewPager.step(model, 1, reduceMotion: reduceMotion) }
                .keyboardShortcut(.rightArrow, modifiers: [])
            Button("End review") { model.endReview() }
                .keyboardShortcut(".", modifiers: .command)
            // Esc too, where iOS passes it to the app.
            Button("End review ") { model.endReview() }
                .keyboardShortcut(.cancelAction)
        }
        .opacity(0)
        .frame(width: 0, height: 0)
        .accessibilityHidden(true)
    }

    /// A key's action on the card, as the model gives it for its state.
    private func key(_ key: ReviewKey, _ candidate: Candidate) {
        if let action = model.keyAction(key, for: candidate) { model.perform(action) }
    }

    /// Once: the card slides a little and back, so the swipe is seen.
    private func nudgeOnce() async {
        guard ReviewHint.enabled, !preferences.nudged, !reduceMotion, model.reviewOrder.count > 1 else { return }
        preferences.nudged = true
        // timing: the nudge's beats, a pause after the card shows, then out and back (ADR 0098)
        try? await Task.sleep(for: .milliseconds(600))
        withAnimation(.easeInOut(duration: 0.25)) { drag = -28 }
        // timing: the nudge's beats (ADR 0098)
        try? await Task.sleep(for: .milliseconds(260))
        withAnimation(.spring(response: 0.35, dampingFraction: 0.6)) { drag = 0 }
    }

    /// Once, on the third card: the grabber hops, so the pull is seen. No
    /// words; Reduce Motion skips it.
    private func bounceGrabberOnce() async {
        guard ReviewHint.enabled, !preferences.grabberBounced, !reduceMotion, !model.barExpanded else { return }
        preferences.grabberBounced = true
        for _ in 0..<2 {
            withAnimation(.easeOut(duration: 0.16)) { grabberLift = -6 }
            // timing: the grabber's hop, up and down (ADR 0101)
            try? await Task.sleep(for: .milliseconds(170))
            withAnimation(.spring(response: 0.3, dampingFraction: 0.5)) { grabberLift = 0 }
            // timing: the grabber's hop (ADR 0101)
            try? await Task.sleep(for: .milliseconds(320))
        }
    }

    // MARK: Pulling

    /// Where the finger let go, with its speed: compact or full, whichever
    /// the fling points nearer to. Dragging down on the compact bar only
    /// springs back.
    private func pullEnded(predicted dy: CGFloat) {
        let was = model.barExpanded
        let target = (was ? fullHeight : 0) - dy
        let expand = target > fullHeight / 2
        // Opening it, the text keeps the name in view above the taller bar.
        withAnimation(reduceMotion ? Motion.fade : Self.settle) {
            model.setBarExpanded(expand)
        }
        if expand != was {
            Haptics.selection()
        }
    }

    /// Up or down on the card pulls the bar; sideways is the pager's. The
    /// axis is fixed by the first movement, as the pager fixes its own.
    private var cardPullGesture: some Gesture {
        DragGesture(minimumDistance: 12, coordinateSpace: .global)
            .updating($cardDrag) { value, card, _ in
                let dx = value.translation.width, dy = value.translation.height
                if card.axis == nil { card.axis = abs(dx) >= abs(dy) ? .horizontal : .vertical }
                card.dy = dy
            }
            .onEnded { value in
                let dx = value.translation.width, dy = value.translation.height
                if abs(dy) > abs(dx) { pullEnded(predicted: value.predictedEndTranslation.height) }
            }
    }

    private var pullGesture: some Gesture {
        // In screen points: the bar grows under the finger, so its own
        // coordinates would move with it.
        DragGesture(minimumDistance: 6, coordinateSpace: .global)
            .updating($headerPull) { value, pull, _ in pull = value.translation.height }
            .onEnded { pullEnded(predicted: $0.predictedEndTranslation.height) }
    }

    // MARK: Header

    /// The grabber and the progress line: both take a drag.
    private var header: some View {
        VStack(spacing: 2) {
            grabber
            ProgressLine(model: model)
        }
        .contentShape(Rectangle())
        .gesture(pullGesture)
    }

    private var grabber: some View {
        Capsule()
            .fill(.tertiary)
            .frame(width: 36, height: 5)
            .offset(y: grabberLift)
            .padding(.top, Space.xs)
            .padding(.bottom, Space.xxs)
            .frame(maxWidth: .infinity, minHeight: 22)
            .contentShape(Rectangle())
            .onTapGesture { toggle() }
            .accessibilityElement()
            .accessibilityLabel(Text(model.barExpanded ? "Hide mentions" : "Show mentions"))
            .accessibilityAddTraits(.isButton)
            .accessibilityAction { toggle() }
            .accessibilityIdentifier("review-grabber")
    }

    private func toggle() {
        withAnimation(Motion.move(reduced: reduceMotion)) { model.setBarExpanded(!model.barExpanded) }
        Haptics.selection()
    }

    // MARK: Mentions

    /// The mentions show, or a finger drags them: kept while it drags them
    /// shut, so the drag isn't cut off.
    private var detailsShown: Bool { shownHeight > 0 || detailsPull != 0 }

    private func details(_ candidate: Candidate) -> some View {
        ScrollView {
            ReviewDetails(model: model, candidate: candidate)
        }
        .scrollPosition($detailsScroll)
        .scrollBounceBehavior(.basedOnSize)
        .scrollDisabled(detailsPull != 0)
        .onScrollGeometryChange(for: Bool.self) { $0.contentOffset.y <= 0.5 } action: { _, top in detailsAtTop = top }
        // Their own height, measured while compact too.
        .onScrollGeometryChange(for: CGFloat.self) { $0.contentSize.height } action: { _, height in contentHeight = height }
        // Shut, they open at the top again.
        .onChange(of: detailsShown) { _, shown in
            if !shown {
                detailsScroll.scrollTo(edge: .top)
                detailsAtTop = true
            }
        }
        // At the top, a drag down closes the bar as the grabber's does.
        .simultaneousGesture(
            DragGesture(minimumDistance: 10, coordinateSpace: .global)
                .updating($detailsPull) { value, pull, _ in
                    guard detailsAtTop || pull != 0 else { return }
                    pull = max(0, value.translation.height)
                }
                .onEnded { value in
                    guard detailsAtTop, value.translation.height > 0 else { return }
                    pullEnded(predicted: value.predictedEndTranslation.height)
                })
        .frame(height: shownHeight, alignment: .top)
        .clipped()
        .opacity(detailsShown ? 1 : 0)
        .allowsHitTesting(detailsShown)
        .disabled(!detailsShown)
        .accessibilityHidden(!detailsShown)
    }
}

/// "3 of 15" beside a thin track filled with the decided share, or the
/// focus ("ORG_1 · 1 of 3 ×"). Tapping it opens Identities; × ends review.
private struct ProgressLine: View {
    @Bindable var model: DocumentViewModel

    var body: some View {
        let order = model.reviewOrder
        let index = (order.index(of: model.reviewing) ?? 0) + 1
        HStack(spacing: Space.xs) {
            Button {
                model.showIdentities(true)
            } label: {
                HStack(spacing: Space.xs) {
                    Track(fraction: order.count == 0 ? 0 : Double(order.decided) / Double(order.count))
                    Text(label(index: index, count: order.count))
                        .font(Typography.progress)
                        .foregroundStyle(.secondary)
                        .lineLimit(1)
                }
                .frame(minHeight: 24)
                .contentShape(Rectangle())
            }
            .buttonStyle(.plain)
            .accessibilityLabel(Text(spoken(index: index, count: order.count, decided: order.decided)))
            .accessibilityHint(Text("Opens Identities."))
            .accessibilityIdentifier("review-progress")
            if model.focus != nil {
                Button {
                    model.clearFocus()
                } label: {
                    Image(systemName: "xmark.circle.fill")
                        .foregroundStyle(.secondary)
                }
                .accessibilityLabel(Text("Review the whole document"))
                .accessibilityIdentifier("review-clear-focus")
            }
            Spacer(minLength: 0)
            Button {
                model.endReview()
            } label: {
                Image(systemName: "xmark")
                    .font(.footnote.weight(.semibold))
                    .foregroundStyle(.secondary)
                    .frame(width: 28, height: 28)
                    .background(Palette.chipFill, in: Circle())
            }
            .frame(minWidth: Size.target, minHeight: 28)
            .accessibilityLabel(Text("End review"))
            .accessibilityIdentifier("review-end")
        }
    }

    private func label(index: Int, count: Int) -> String {
        switch model.focus {
        case .identity(let id):
            let alias = model.snapshot.identities.first { $0.id == id }?.alias ?? ""
            return String(localized: "\(alias) · \(index) of \(count)")
        case .category(let category):
            return String(localized: "\(category.label) · \(index) of \(count)")
        case nil:
            return String(localized: "\(index) of \(count)")
        }
    }

    private func spoken(index: Int, count: Int, decided: Int) -> String {
        String(localized: "\(index) of \(count), \(decided) decided")
    }
}

private struct Track: View {
    let fraction: Double

    var body: some View {
        Capsule()
            .fill(Palette.chipFill)
            .frame(width: ReviewBarMetrics.trackWidth, height: 4)
            .overlay(alignment: .leading) {
                Capsule()
                    .fill(Palette.accent)
                    .frame(width: ReviewBarMetrics.trackWidth * max(0, min(1, fraction)), height: 4)
            }
            .accessibilityHidden(true)
    }
}

/// Undo (Redo on a long press), then two buttons. A proposal gets Keep and
/// Replace, saying "all 3" while the scope is All; a decided card gets the
/// other choice ("Keep instead") and Next, the filled one; a name in doubt
/// gets its two answers, neither filled.
private struct ReviewButtons: View {
    @Bindable var model: DocumentViewModel
    let candidate: Candidate

    private var count: Int {
        model.snapshot.identities.first { $0.id == candidate.identityID }?.mentionCount ?? 1
    }

    private var all: Bool { model.reviewScope == .all && count > 1 }

    var body: some View {
        let actions = model.cardActions(for: candidate)
        HStack(spacing: Space.s) {
            undo
            if candidate.doubt == nil {
                button(actions.other, filled: false)
                button(actions.filled, filled: true)
            } else {
                // Neither answer leads, as on desktop: "Same person" is the
                // rarer one, and joins two people. They are told apart by
                // their first word: at large sizes each takes a row rather
                // than lose its end.
                ButtonRow(spacing: Space.s) {
                    button(actions.other, filled: false)
                    button(actions.filled, filled: false)
                }
            }
        }
        .lineLimit(1)
        .minimumScaleFactor(0.8)
    }

    /// One of the card's buttons, its words by the action.
    @ViewBuilder
    private func button(_ action: CandidateAction, filled: Bool) -> some View {
        let label = Group {
            switch action {
            case .keep: Text(all ? "Keep all \(count)" : "Keep")
            case .replace: Text(all ? "Replace all \(count)" : "Replace")
            case .keepInstead: Text("Keep instead")
            case .replaceInstead: Text("Replace instead")
            case .notAName: Text("Not a name")
            case .samePerson: Text("Same person")
            case .differentPerson: Text("Different person")
            case .next:
                HStack(spacing: Space.xxs) {
                    Text(model.documentIsDone ? "Done" : "Next")
                    if !model.documentIsDone {
                        Image(systemName: "arrow.right")
                            .accessibilityHidden(true)
                    }
                }
            case .replaceThisOne, .sameAs, .changeCategory, .fixWords:
                EmptyView()
            }
        }
        .fontWeight(filled ? .semibold : nil)
        .frame(maxWidth: .infinity)
        let tap = Button { model.perform(action) } label: { label }
        if filled {
            tap.primaryAction()
                .modifier(ButtonAccessibility(action: action, candidate: candidate, documentIsDone: model.documentIsDone))
        } else {
            tap.secondaryAction()
                .modifier(ButtonAccessibility(action: action, candidate: candidate, documentIsDone: model.documentIsDone))
        }
    }

    private var undo: some View {
        Button {
            model.undoTapped()
        } label: {
            Label("Undo", systemImage: "arrow.uturn.backward")
                .labelStyle(.iconOnly)
        }
        .secondaryAction(circle: true)
        .disabled(!model.canUndo)
        .contextMenu {
            Button {
                model.redoTapped()
            } label: {
                Label("Redo", systemImage: "arrow.uturn.forward")
            }
            .disabled(!model.canRedo)
        }
        .accessibilityLabel(Text("Undo"))
        .accessibilityAction(named: Text("Redo")) { model.redoTapped() }
        .accessibilityIdentifier("review-undo")
    }
}

/// A card button's hint and test identifier.
private struct ButtonAccessibility: ViewModifier {
    let action: CandidateAction
    let candidate: Candidate
    let documentIsDone: Bool

    func body(content: Content) -> some View {
        switch action {
        case .next:
            content
                .accessibilityHint(Text(documentIsDone ? "Ends review." : "Goes to the next name to decide."))
                .accessibilityIdentifier("review-next")
        case .keep, .keepInstead:
            content.accessibilityIdentifier("review-keep")
        case .replace, .replaceInstead:
            content.accessibilityIdentifier("review-replace")
        case .samePerson:
            content
                .accessibilityHint(
                    candidate.doubt?.joins == false
                        ? Text("“\(candidate.shownName)” gets an alias of its own.")
                        : Text("“\(candidate.shownName)” becomes \(candidate.alias) too."))
                .accessibilityIdentifier("review-same-person")
        case .differentPerson:
            content
                .accessibilityHint(Text("“\(candidate.shownName)” gets an alias of its own."))
                .accessibilityIdentifier("review-different-person")
        case .replaceThisOne, .sameAs, .changeCategory, .fixWords, .notAName:
            content
        }
    }
}
