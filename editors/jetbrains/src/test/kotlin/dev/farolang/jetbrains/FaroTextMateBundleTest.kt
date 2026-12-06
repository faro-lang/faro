package dev.farolang.jetbrains

import org.junit.Assert.assertArrayEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertTrue
import org.junit.Test
import java.nio.file.Files
import java.nio.file.Path

class FaroTextMateBundleTest {
    @Test
    fun generatedTextMateBundleMatchesCanonicalGrammarByteForByte() {
        val generatedDir = Path.of(
            System.getProperty("faro.generated.textmate.dir")
                ?: error("faro.generated.textmate.dir not set"),
        )
        val canonicalGrammar = Path.of(
            System.getProperty("faro.canonical.grammar.path")
                ?: error("faro.canonical.grammar.path not set"),
        )

        val pkgJson = generatedDir.resolve("package.json")
        val langCfg = generatedDir.resolve("language-configuration.json")
        val syncedGrammar = generatedDir.resolve("syntaxes").resolve("faro.tmLanguage.json")

        assertTrue("package.json missing", Files.isRegularFile(pkgJson))
        assertTrue("language-configuration.json missing", Files.isRegularFile(langCfg))
        assertTrue("syntaxes/faro.tmLanguage.json missing", Files.isRegularFile(syncedGrammar))

        assertArrayEquals(
            "synced grammar must match editors/grammars/faro.tmLanguage.json byte-for-byte",
            Files.readAllBytes(canonicalGrammar),
            Files.readAllBytes(syncedGrammar),
        )

        val grammarText = Files.readString(syncedGrammar)
        assertTrue("must support triple-quoted strings", grammarText.contains("\\\"\\\"\\\""))
        assertTrue("must support nested block comments", grammarText.contains("#block-comment"))
        assertTrue("must highlight /// doc comments", grammarText.contains("comment.line.documentation.faro"))
        assertTrue(
            "must match //// banners before /// doc comments",
            grammarText.indexOf("////.*$") < grammarText.indexOf("///.*$"),
        )
        for (kw in listOf("relaxations", "struct", "transaction", "extern", "catch", "rethrow", "goto", "Uuid", "Fk", "void")) {
            assertTrue("must highlight v0.2 token `$kw`", grammarText.contains(kw))
        }
        for (retired in listOf("~>", "?fail", "?env", "creates_on_ok", "hold_locks", "webhook!", "message!", "Unit", "Timestamp", "Record")) {
            assertFalse("must not contain retired v0.1 token `$retired`", grammarText.contains(retired))
        }
        assertTrue(
            "attribute-name lookahead must exclude :: namespace paths",
            grammarText.contains("(?=\\\\s*:(?!:))"),
        )
    }
}
