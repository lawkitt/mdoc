package io.github.lawkitt.mdoc

import androidx.compose.ui.test.hasText
import androidx.compose.ui.test.junit4.createComposeRule
import androidx.compose.ui.test.onNodeWithText
import androidx.test.core.app.ActivityScenario
import androidx.test.ext.junit.runners.AndroidJUnit4
import org.junit.Rule
import org.junit.Test
import org.junit.runner.RunWith

/** Regressions from the review of model setup (lawkitt/mdoc#316). */
@RunWith(AndroidJUnit4::class)
class SetupFixesTest {
    @get:Rule
    val core = TestCore()

    @get:Rule
    val compose = createComposeRule()

    private val app get() = core.app

    @Test
    fun aCoreThatFailsToOpenShowsOnHomeAndDoesNotCrash() {
        app.openCore = { error("The stored Vault key is damaged.") }
        app.reopenCore()
        ActivityScenario.launch(MainActivity::class.java).use {
            compose.waitUntil(10_000) {
                compose.onAllNodes(hasText("mdoc could not open its documents")).fetchSemanticsNodes().isNotEmpty()
            }
            // With the reason, and not as an empty library.
            compose.onNodeWithText("The stored Vault key is damaged.").assertExists()
            compose.onNodeWithText("No documents yet").assertDoesNotExist()
        }
    }
}
