package io.github.lawkitt.mdoc

import androidx.test.ext.junit.runners.AndroidJUnit4
import io.github.lawkitt.mdoc.core.Category
import io.github.lawkitt.mdoc.core.DocumentId
import io.github.lawkitt.mdoc.core.ImportSource
import io.github.lawkitt.mdoc.core.JobObserver
import io.github.lawkitt.mdoc.core.ProjectDeletion
import io.github.lawkitt.mdoc.core.ProjectId
import io.github.lawkitt.mdoc.core.SourceRange
import io.github.lawkitt.mdoc.home.HomeState
import io.github.lawkitt.mdoc.home.HomeViewModel
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.runBlocking
import kotlinx.coroutines.withContext
import org.junit.Assert.assertEquals
import org.junit.Assert.assertNotNull
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Rule
import org.junit.Test
import org.junit.runner.RunWith
import uniffi.mdoc_ffi.SharedFrom

/**
 * Delete Project and the imports it leaves behind (#1091 Decision 9), on
 * the real core: driven through the view model as the screens drive it,
 * and checked by what the lists and the Vault show. The twin of iOS's
 * `ProjectPageTests` (#1118).
 */
@RunWith(AndroidJUnit4::class)
class ProjectPageTest {
    @get:Rule
    val core = TestCore()

    private val app get() = core.app
    private val documents get() = app.core.documents
    private val vault get() = app.core.vault

    private object Quiet : JobObserver {
        override fun stage(stage: uniffi.mdoc_ffi.JobStage) = Unit

        override fun onCancel(handler: () -> Unit) = Unit
    }

    private val letterText = "Dear Maya Bennett, your claim is ready."

    /** A Project with one reviewed document, whose name is replaced. */
    private fun project(name: String, title: String = "Letter"): Pair<ProjectId, DocumentId> {
        val project = documents.createProject(name)
        val session = documents.importDocument(ImportSource.Text(letterText), title, project.id)
        session.recognize(Quiet)
        val start = letterText.indexOf("Maya Bennett")
        session.addReplacement(SourceRange(start, start + 12), Category.Person)
        return project.id to session.id
    }

    private fun model(): HomeViewModel = runBlocking {
        withContext(Dispatchers.Main) { HomeViewModel({ app.core }, app.jobs) }.also { it.refreshNow() }
    }

    private fun HomeViewModel.now(): HomeState = state.value

    /** An AI reply the Project itself saved, as Restore with mdoc saves one. */
    private fun projectReply(project: ProjectId): String =
        vault.saveReply(SharedFrom.Project(project.raw), "Reply to the Project", null, "Noted, PERSON_1.").id

    // Delete Project (#1091 Decision 9)

    /**
     * Move its documents to Unfiled: they land there with their text and
     * names, an open one with them; the Project and its own AI replies go.
     */
    @Test
    fun deletingAProjectCanMoveItsDocumentsToUnfiled() = runBlocking {
        val (ellison, letter) = project("Ellison")
        val (harbour, _) = project("Harbour", "Tenancy")
        val reply = projectReply(ellison)
        val open = documents.session(letter)
        val text = open.snapshot().markdown
        val home = model()
        assertTrue(home.deleteProject(ellison, ProjectDeletion.MoveToUnfiled))
        assertNull(home.now().project(ellison))
        assertEquals(listOf(letter), home.now().unfiled.map { it.id })
        assertEquals("Ellison", home.now().deletedProject)
        assertTrue("the Project's own reply went with it", runCatching { vault.reply(reply) }.isFailure)
        assertNull("the open letter shows it in Unfiled", open.snapshot().projectId)
        assertEquals(text, open.snapshot().markdown)
        assertTrue("its names came with it", open.snapshot().identities.any { it.alias == "PERSON_1" })
        assertNotNull("other Projects stay", home.now().project(harbour))
    }

    /**
     * An import not read yet that was to join the deleted Project lands in
     * Unfiled once it is read, and after a restart too; with Delete them it
     * goes too.
     */
    @Test
    fun anImportNotReadYetFollowsItsProject() = runBlocking {
        val (ellison, _) = project("Ellison")
        val moved = documents.importDocument(ImportSource.Text("Second letter to Maya Bennett."), "Second letter", ellison)
        val home = model()
        assertTrue(home.deleteProject(ellison, ProjectDeletion.MoveToUnfiled))
        assertNull(moved.snapshot().projectId)
        // After a restart, the pending import is Unfiled too.
        app.reopenCore()
        val again = app.core.documents.session(moved.id)
        again.recognize(Quiet)
        assertNull(app.core.vault.document(again.vaultId!!).projectId)

        val harbour = app.core.documents.createProject("Harbour").id
        val deleted = app.core.documents.importDocument(ImportSource.Text("Ann Lee"), "Note", harbour)
        val after = model()
        assertTrue(after.deleteProject(harbour, ProjectDeletion.DeleteDocuments))
        assertTrue(after.now().documents.none { it.id == deleted.id })
        assertTrue("it never saves", runCatching { deleted.recognize(Quiet) }.isFailure)
        assertTrue(app.core.vault.documents().none { it.title == "Note" })
    }

    /**
     * Its Project deleted, and mdoc stopped before its pending record said
     * so: the import lands in Unfiled when it is read, not refused.
     */
    @Test
    fun anImportWhoseProjectWentLandsInUnfiled() {
        val riverside = documents.createProject("Riverside").id
        val pending = documents.importDocument(ImportSource.Text("Ann Lee signed the lease."), "Lease", riverside)
        // The Project's delete reached the Vault only.
        vault.deleteProject(riverside.raw, uniffi.mdoc_ffi.ProjectDocuments.MOVE_TO_UNFILED)
        app.reopenCore()
        val again = app.core.documents.session(pending.id)
        again.recognize(Quiet)
        assertNull(app.core.vault.document(again.vaultId!!).projectId)
    }
}
