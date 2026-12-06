package io.github.lawkitt.mdoc

import androidx.compose.ui.test.hasContentDescription
import androidx.compose.ui.test.hasText
import androidx.compose.ui.test.junit4.createAndroidComposeRule
import androidx.compose.ui.test.onNodeWithText
import androidx.compose.ui.test.performClick
import androidx.test.ext.junit.runners.AndroidJUnit4
import androidx.test.platform.app.InstrumentationRegistry
import io.github.lawkitt.mdoc.core.ImportSource
import io.github.lawkitt.mdoc.core.OriginalData
import io.github.lawkitt.mdoc.core.OriginalSource
import io.github.lawkitt.mdoc.core.SourceKind
import io.github.lawkitt.mdoc.storage.MdocStorage
import java.io.File
import org.junit.Assert.assertTrue
import org.junit.Rule
import org.junit.Test
import org.junit.runner.RunWith

/** The Original page: a saved PDF's pages, drawn from the Vault. */
@RunWith(AndroidJUnit4::class)
class OriginalTest {
    @get:Rule(order = 0)
    val core = TestCore()

    @get:Rule(order = 1)
    val compose = createAndroidComposeRule<MainActivity>()

    /** A saved PDF's original is decrypted from the Vault into memory and drawn from there (#1091 Decision 24). */
    @Test
    fun aSavedPdfShowsItsOriginalFromTheVault() {
        val app = core.app
        val folder = File(app.core.storage.dir(MdocStorage.Area.Originals), "vault-pdf").apply { mkdirs() }
        val pdf = File(folder, "running.pdf")
        InstrumentationRegistry.getInstrumentation().context.assets.open("handmade-running-header.pdf").use { input ->
            pdf.outputStream().use(input::copyTo)
        }
        val title = "Saved ${System.nanoTime()}"
        val session = app.core.documents.importDocument(ImportSource.File(pdf, SourceKind.Pdf), title)
        session.recognize(object : io.github.lawkitt.mdoc.core.JobObserver {
            override fun stage(stage: uniffi.mdoc_ffi.JobStage) = Unit

            override fun onCancel(handler: () -> Unit) = Unit
        })
        assertTrue((session.snapshot().original as OriginalSource.Pdf).file is OriginalData.Stored)

        compose.activityRule.scenario.onActivity { it.recreate() }
        compose.openDocument(title)
        compose.waitUntil(HOST_STALLS) { compose.onAllNodes(hasText("Original")).fetchSemanticsNodes().isNotEmpty() }
        compose.onNodeWithText("Original").performClick()
        compose.waitUntil(HOST_STALLS) {
            compose.onAllNodes(hasContentDescription("Original page 1 of 4")).fetchSemanticsNodes().isNotEmpty()
        }
        // Nothing of it reached the viewing folder.
        assertTrue(app.core.storage.viewing.list().orEmpty().isEmpty())
    }
}
