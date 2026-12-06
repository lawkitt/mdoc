package io.github.lawkitt.mdoc

import androidx.test.ext.junit.runners.AndroidJUnit4
import io.github.lawkitt.mdoc.core.Category
import io.github.lawkitt.mdoc.core.Documents
import io.github.lawkitt.mdoc.core.ImportSource
import io.github.lawkitt.mdoc.core.JobObserver
import io.github.lawkitt.mdoc.core.SourceRange
import org.junit.Assert.assertEquals
import org.junit.Rule
import org.junit.Test
import org.junit.runner.RunWith
import uniffi.mdoc_ffi.JobStage

/**
 * Restore with mdoc on the Vault: Remove reply deletes the reply the pane
 * showed, never one Restore with mdoc saved since.
 */
@RunWith(AndroidJUnit4::class)
class RestoreTest {
    @get:Rule
    val core = TestCore()

    private val app get() = core.app

    private object Quiet : JobObserver {
        override fun stage(stage: JobStage) = Unit

        override fun onCancel(handler: () -> Unit) = Unit
    }

    /** A letter with Maya Bennett replaced, shared for AI from Unfiled. */
    private fun shared(title: String): Documents.Session {
        val letter = "Dear Maya Bennett, your claim is ready."
        val session = app.core.documents.importDocument(ImportSource.Text(letter), title)
        session.recognize(Quiet)
        val start = letter.indexOf("Maya Bennett")
        session.addReplacement(SourceRange(start, start + 12), Category.Person)
        // Below the floor: "I checked the names myself" (item 48).
        session.confirmNamesChecked()
        // Copy for AI records the place as shared last.
        session.copyForAi()
        return session
    }

    /** Remove reply deletes the reply the pane showed, never one Restore saved since. */
    @Test
    fun removeReplyDeletesTheReplyShown() {
        val session = shared("Remove ${System.nanoTime()}")
        val shown = checkNotNull(session.restoreReply("First: PERSON_1.").reply)
        assertEquals("First: Maya Bennett.", shown.restored.text)
        // Restore with mdoc saves another while the pane still shows the first.
        val replies = app.core.replies
        val place = checkNotNull(replies.places().let { it.of(it.default) })
        replies.save("Second: PERSON_1.", place)
        app.core.documents.refresh()

        val after = session.clearReply(checkNotNull(shown.id))
        assertEquals("Second: Maya Bennett.", after.reply?.restored?.text)
        assertEquals(1, app.core.vault.documentReplies(checkNotNull(session.vaultId)).size)
    }
}
