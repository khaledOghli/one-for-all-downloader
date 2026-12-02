package dev.oneforall.app

import org.junit.Assert.assertEquals
import org.junit.Test
import java.io.File

class PrivacyTest {
    @Test fun `the privacy policy in the app is the one in docs`() =
        assertEquals("copy docs/PRIVACY.md to app/src/main/res/raw/privacy.md", File("../../../docs/PRIVACY.md").readText(), File("src/main/res/raw/privacy.md").readText())
}
