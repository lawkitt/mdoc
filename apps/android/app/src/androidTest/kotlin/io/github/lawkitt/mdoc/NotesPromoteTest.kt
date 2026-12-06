package io.github.lawkitt.mdoc

import androidx.compose.ui.test.hasClickAction
import androidx.compose.ui.test.hasContentDescription
import androidx.compose.ui.test.hasTestTag
import androidx.compose.ui.test.hasText
import androidx.compose.ui.test.junit4.createAndroidComposeRule
import androidx.compose.ui.test.performClick
import androidx.compose.ui.test.performTextInput
import androidx.test.ext.junit.runners.AndroidJUnit4
import androidx.test.platform.app.InstrumentationRegistry
import io.github.lawkitt.mdoc.core.Category
import io.github.lawkitt.mdoc.core.DocumentId
import io.github.lawkitt.mdoc.core.ImportSource
import io.github.lawkitt.mdoc.core.JobObserver
import io.github.lawkitt.mdoc.core.SourceRange
import io.github.lawkitt.mdoc.document.NotesPause
import org.junit.After
import org.junit.Before
import org.junit.Rule
import org.junit.Test
import org.junit.runner.RunWith
import uniffi.mdoc_ffi.DocumentSession

/**
 * Document notes (#1091 Decision 3) through the screens: Notes from the
 * document's ⋯ menu keeps what was typed. The twin of iOS's
 * `NotesPromoteUITests`.
 */
@RunWith(AndroidJUnit4::class)
class NotesPromoteTest {
    @get:Rule(order = 0)
    val core = TestCore()

    @get:Rule(order = 1)
    val compose = createAndroidComposeRule<MainActivity>()

    private val app get() = core.app
    private val documents get() = app.core.documents
    private val vault get() = app.core.vault

    private object Quiet : JobObserver {
        override fun stage(stage: uniffi.mdoc_ffi.JobStage) = Unit

        override fun onCancel(handler: () -> Unit) = Unit
    }

    @Before
    fun notifications() {
        InstrumentationRegistry.getInstrumentation().uiAutomation
            .grantRuntimePermission(app.packageName, android.Manifest.permission.POST_NOTIFICATIONS)
    }

    private fun reload() {
        compose.activityRule.scenario.onActivity { it.recreate() }
        compose.waitForShown(hasContentDescription("Show sidebar"))
    }

    /** A read Unfiled document, Maya Bennett replaced. */
    private fun reviewed(title: String): DocumentId {
        val text = "Dear Maya Bennett, about $title."
        val session = documents.importDocument(ImportSource.Text(text), title)
        session.recognize(Quiet)
        val start = text.indexOf("Maya Bennett")
        session.addReplacement(SourceRange(start, start + 12), Category.Person)
        return session.id
    }

    private fun tap(text: String) {
        compose.waitForShown(hasText(text) and hasClickAction())
        compose.shown(hasText(text) and hasClickAction()).performClick()
        compose.waitForIdle()
    }

    private fun moreOptions() {
        compose.waitForShown(hasContentDescription("More options"))
        compose.shown(hasContentDescription("More options")).performClick()
        compose.waitForIdle()
    }

    /** The notes saved in the Vault for `vaultId`, read through a session of its own. */
    private fun storedNotes(vaultId: String): String = DocumentSession().run {
        openFromVault(vault, vaultId)
        notes()
    }

    private fun openNotes() {
        moreOptions()
        tap("Notes")
        compose.waitForShown(hasTestTag("notes-editor"))
    }

    @After
    fun pause() {
        NotesPause.millis = 1000L
    }

    /**
     * Notes typed and closed are in the Vault at once, not after the
     * pause (an hour here), and there when Notes opens again, under the
     * line that says they stay.
     */
    @Test
    fun notesKeepWhatWasTyped() {
        NotesPause.millis = 3_600_000L
        val letter = reviewed("Letter")
        val vaultId = checkNotNull(documents.session(letter).vaultId)
        reload()
        compose.openDocument("Letter")
        openNotes()
        compose.waitForText("Private to this device. Never sent with Copy for AI or Share.")
        compose.shown(hasTestTag("notes-editor")).performTextInput("Ring the bank on Monday.")
        compose.shown(hasTestTag("notes-done")).performClick()
        compose.waitUntil(15_000) { !compose.exists(hasTestTag("notes-editor")) }
        compose.waitUntil(15_000) { storedNotes(vaultId) == "Ring the bank on Monday." }

        openNotes()
        compose.waitForShown(hasTestTag("notes-editor") and hasText("Ring the bank on Monday."))
    }
}
