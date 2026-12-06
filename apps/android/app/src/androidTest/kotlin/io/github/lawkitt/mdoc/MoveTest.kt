package io.github.lawkitt.mdoc

import androidx.compose.ui.test.hasClickAction
import androidx.compose.ui.test.hasContentDescription
import androidx.compose.ui.test.hasText
import androidx.compose.ui.test.junit4.createAndroidComposeRule
import androidx.compose.ui.test.longClick
import androidx.compose.ui.test.performClick
import androidx.compose.ui.test.performTouchInput
import androidx.test.ext.junit.runners.AndroidJUnit4
import androidx.test.platform.app.InstrumentationRegistry
import io.github.lawkitt.mdoc.core.Category
import io.github.lawkitt.mdoc.core.DocumentId
import io.github.lawkitt.mdoc.core.ImportSource
import io.github.lawkitt.mdoc.core.JobObserver
import io.github.lawkitt.mdoc.core.SourceRange
import org.junit.Assert.assertEquals
import org.junit.Assert.assertNull
import org.junit.Before
import org.junit.Rule
import org.junit.Test
import org.junit.runner.RunWith

/**
 * A move writes the Vault and reopens the document before its toast shows; on
 * the PC queue runner's emulator, beside a Windows build, that took over 15 s
 * (#1184), so the move toasts get a longer wait than the screens' default.
 */
private const val MOVE_TIMEOUT = 45_000L

/**
 * A document's move through the screens (#1091 Decision 9): Move to
 * Project… from an Unfiled row and its Undo. The twin of iOS's Move to
 * Project and its toast.
 */
@RunWith(AndroidJUnit4::class)
class MoveTest {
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

    /** A read Unfiled document, its name replaced. */
    private fun reviewed(title: String): DocumentId {
        val text = "Dear Maya Bennett, about $title."
        val session = documents.importDocument(ImportSource.Text(text), title)
        session.recognize(Quiet)
        val start = text.indexOf("Maya Bennett")
        session.addReplacement(SourceRange(start, start + 12), Category.Person)
        return session.id
    }

    private fun vaultId(id: DocumentId) = checkNotNull(documents.session(id).vaultId)

    private fun tap(text: String) {
        compose.waitForShown(hasText(text) and hasClickAction())
        compose.shown(hasText(text) and hasClickAction()).performClick()
        compose.waitForIdle()
    }

    /** A long press on a list's row: its menu. */
    private fun menuOf(title: String) {
        compose.waitForText(title)
        compose.shownText(title).performTouchInput { longClick() }
    }

    /** Move to Project… from an Unfiled row, then the snackbar's Undo: the letter is back in Unfiled. */
    @Test
    fun aMoveIntoAProjectAndItsUndo() {
        val harbour = documents.createProject("Harbour").id
        val letter = reviewed("Letter")
        reload()
        compose.sidebar("Unfiled")
        menuOf("Letter")
        tap("Move to Project…")
        compose.waitForText("Move to Project")
        tap("Harbour")
        compose.waitForText("Moved to Harbour", timeout = MOVE_TIMEOUT)
        assertEquals(harbour.raw, vault.document(vaultId(letter)).projectId)
        compose.waitUntilGone("Letter")
        tap("Undo")
        compose.waitForText("Moved back to Unfiled", timeout = MOVE_TIMEOUT)
        compose.waitForText("Letter")
        assertNull(vault.document(vaultId(letter)).projectId)
    }
}
