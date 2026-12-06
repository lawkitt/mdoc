package io.github.lawkitt.mdoc

import android.content.ClipboardManager
import androidx.compose.ui.test.hasClickAction
import androidx.compose.ui.test.hasContentDescription
import androidx.compose.ui.test.hasTestTag
import androidx.compose.ui.test.hasText
import androidx.compose.ui.test.isEnabled
import androidx.compose.ui.test.isNotEnabled
import androidx.compose.ui.test.junit4.AndroidComposeTestRule
import androidx.compose.ui.test.junit4.ComposeTestRule
import androidx.compose.ui.test.junit4.createAndroidComposeRule
import androidx.compose.ui.test.performClick
import androidx.test.ext.junit.rules.ActivityScenarioRule
import androidx.test.ext.junit.runners.AndroidJUnit4
import androidx.test.platform.app.InstrumentationRegistry
import io.github.lawkitt.mdoc.core.Decision
import io.github.lawkitt.mdoc.core.Documents
import io.github.lawkitt.mdoc.core.ImportSource
import io.github.lawkitt.mdoc.core.JobObserver
import io.github.lawkitt.mdoc.core.Scope
import org.junit.After
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Rule
import org.junit.Test
import org.junit.runner.RunWith
import uniffi.mdoc_ffi.Candidate
import uniffi.mdoc_ffi.JobStage
import uniffi.mdoc_ffi.TextRange

/**
 * Copy for AI and Share refusals in plain words (#1209 decisions 13 and
 * 14) through the screens: each refusal names
 * its reason in its own sentence and carries the one step that resolves
 * it; Copy for AI and Share stay listed in the menu, disabled with why;
 * no core text and no "Something went wrong" reaches the screen. The twin
 * of iOS's `HandOffRefusalUITests`. Below the detector floor, as the CI
 * emulator is.
 */
@RunWith(AndroidJUnit4::class)
class RefusalsTest {
    @get:Rule(order = 0)
    val core = TestCore()

    @get:Rule(order = 1)
    val compose = createAndroidComposeRule<MainActivity>()

    private val app get() = core.app

    @After
    fun noStandIn() {
        app.core.documents.readiness = null
    }

    /** Done when: names left to decide list Copy for AI and Share disabled with why; Replace 1 and copy copies the checked text. */
    @Test
    fun namesLeftToDecideOfferReplaceAndCopy() {
        val note = compose.note(app.core.documents, "Note ${System.nanoTime()}")
        compose.openDocument(note.snapshot().title)
        compose.waitForShown(hasText("Replace 1") and hasClickAction())

        compose.menuShowsRefused("1 name left to decide")
        // A stale clipboard can't pass for the copy.
        InstrumentationRegistry.getInstrumentation().runOnMainSync {
            app.getSystemService(ClipboardManager::class.java).setPrimaryClip(android.content.ClipData.newPlainText("test", "before"))
        }
        compose.tapStep("Replace 1 and copy")
        compose.waitForText("Copied for AI")
        compose.waitForShown(hasText("Copy") and hasClickAction())
        awaitWindowFocus()
        assertEquals(app.core.vault.textForAi(note.vaultId!!), clipboard())
        assertFalse(clipboard().contains(EMAIL))
        compose.noCoreText()
    }

    /**
     * Done when: a Keep of a name the Project knows shows "1 known name is
     * written out" in Share's place, with Review, which opens the kept
     * mention; replacing it brings Share and Copy back.
     */
    @Test
    fun aKeptKnownNameOffersReviewOnTheKeptMention() {
        val note = compose.note(app.core.documents, "Note ${System.nanoTime()}")
        note.decide(note.snapshot().candidates.single().id, Decision.Keep, Scope.AllOccurrences)
        compose.openDocument(note.snapshot().title)

        compose.waitForShown(hasTestTag("hand-off-refusal"))
        compose.waitForText("1 known name is written out. A name this document's Project knows is still written out. Replace it first.")
        assertFalse("Share waits", compose.exists(hasText("Share") and hasClickAction() and onScreen and isEnabled()))
        compose.menuShowsRefused("1 known name is written out")
        compose.menuClose()

        tap("Review")
        // The kept mention's sheet: Replace resolves it.
        compose.waitForText("Keep")
        compose.shown(hasText("Replace") and hasClickAction()).performClick()
        tap("Done")
        compose.waitForShown(hasText("Share") and hasClickAction())
        compose.waitUntil(10_000) { !compose.exists(hasTestTag("hand-off-refusal")) }
        compose.noCoreText()
    }

    private fun tap(text: String) {
        compose.waitForShown(hasText(text) and hasClickAction() and isEnabled())
        compose.shown(hasText(text) and hasClickAction() and isEnabled()).performClick()
        compose.waitForIdle()
    }

    private fun clipboard(): String {
        var copied = ""
        InstrumentationRegistry.getInstrumentation().runOnMainSync {
            copied = app.getSystemService(ClipboardManager::class.java).primaryClip?.getItemAt(0)?.text?.toString().orEmpty()
        }
        return copied
    }
}

private object Quiet : JobObserver {
    override fun stage(stage: JobStage) = Unit

    override fun onCancel(handler: () -> Unit) = Unit
}

private const val EMAIL = "ann@example.com"

/** The screens under test: MainActivity's. */
private typealias MainRule = AndroidComposeTestRule<ActivityScenarioRule<MainActivity>, MainActivity>

/** The menu's hand-off items: always listed (#1209). */
private val MENU_ITEMS = listOf("menu-copy-for-ai", "menu-share", "menu-share-file")

/** A note in a new Project, its email proposed as a scan leaves it; the screen recreated to list it. */
private fun MainRule.note(documents: Documents, title: String): Documents.Session {
    val text = "Write to $EMAIL today."
    val project = documents.createProject("Harbour ${System.nanoTime()}").id
    val session = documents.importDocument(ImportSource.Text(text), title, project)
    session.recognize(Quiet)
    val start = text.indexOf(EMAIL)
    session.seedProposals(
        listOf(Candidate(TextRange(start.toULong(), (start + EMAIL.length).toULong()), uniffi.mdoc_ffi.Category.EMAIL, 0.9f)),
    )
    recreate()
    return session
}

/** The screen made again, so its lists read the new document; [openDocument] then finds it on a phone or a wide screen. */
private fun MainRule.recreate() {
    activityRule.scenario.onActivity { it.recreate() }
    waitForIdle()
}

private fun ComposeTestRule.openMenu() {
    waitForShown(hasContentDescription("More options"))
    shown(hasContentDescription("More options")).performClick()
    waitForIdle()
}

private fun ComposeTestRule.menuClose() {
    back()
}

/** The menu: Copy for AI, Share and Share as Markdown file listed, disabled, with `reason` under each. */
private fun ComposeTestRule.menuShowsRefused(reason: String) {
    openMenu()
    // Each item merges its label and its reason into one node.
    for (tag in MENU_ITEMS) waitForShown(hasTestTag(tag) and isNotEnabled() and hasText(reason))
}

/** The menu's step, tapped; the menu is open. */
private fun ComposeTestRule.tapStep(title: String) {
    val step = hasTestTag("menu-hand-off-step") and hasText(title) and isEnabled()
    waitForShown(step)
    shown(step).performClick()
    waitForIdle()
}

/** Neither the core's refusal text nor the generic error reaches the screen. */
private fun ComposeTestRule.noCoreText() {
    for (word in listOf("Something went wrong", "not ready for AI", "NamesNotReplaced", "NotReviewed", "ChangedSinceReview", "ExcludedFromAi")) {
        assertFalse("on screen: $word", exists(hasText(word, substring = true) and onScreen))
    }
}
