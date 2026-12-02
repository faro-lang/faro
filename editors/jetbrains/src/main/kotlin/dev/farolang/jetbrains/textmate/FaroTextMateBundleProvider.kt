package dev.farolang.jetbrains.textmate

import com.intellij.ide.plugins.PluginManagerCore
import com.intellij.openapi.extensions.PluginId
import org.jetbrains.plugins.textmate.api.TextMateBundleProvider
import java.nio.file.Files
import java.nio.file.Path

/**
 * Registers the bundled Faro TextMate grammar staged at `<pluginPath>/textmate/faro/` via
 * `prepareSandbox` (with a classpath-extraction fallback) so `.faro` files receive instant
 * lexical highlighting, comment toggling, and bracket matching without registering a competing
 * `LanguageFileType`.
 */
class FaroTextMateBundleProvider : TextMateBundleProvider {
    override fun getBundles(): List<TextMateBundleProvider.PluginBundle> {
        val pluginPath = PluginManagerCore.getPlugin(PluginId.getId(PLUGIN_ID))?.pluginPath
        if (pluginPath != null) {
            val directDir = pluginPath.resolve("textmate").resolve("faro")
            if (Files.isDirectory(directDir)) {
                return listOf(TextMateBundleProvider.PluginBundle("Faro", directDir))
            }
        }
        val extracted = extractBundledTextMateDir() ?: return emptyList()
        return listOf(TextMateBundleProvider.PluginBundle("Faro", extracted))
    }

    private fun extractBundledTextMateDir(): Path? {
        val loader = javaClass.classLoader
        val tempDir = Files.createTempDirectory("faro-textmate-")
        val syntaxesDir = Files.createDirectories(tempDir.resolve("syntaxes"))
        val files = mapOf(
            "textmate/faro/package.json" to tempDir.resolve("package.json"),
            "textmate/faro/language-configuration.json" to tempDir.resolve("language-configuration.json"),
            "textmate/faro/syntaxes/faro.tmLanguage.json" to syntaxesDir.resolve("faro.tmLanguage.json"),
        )
        for ((resourcePath, targetPath) in files) {
            val stream = loader.getResourceAsStream(resourcePath) ?: return null
            stream.use { Files.copy(it, targetPath) }
        }
        return tempDir
    }

    companion object {
        const val PLUGIN_ID: String = "dev.farolang.jetbrains"
    }
}
