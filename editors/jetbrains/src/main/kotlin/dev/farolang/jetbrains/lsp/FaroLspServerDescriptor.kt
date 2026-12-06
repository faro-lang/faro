package dev.farolang.jetbrains.lsp

import com.intellij.execution.configurations.GeneralCommandLine
import com.intellij.openapi.editor.DefaultLanguageHighlighterColors
import com.intellij.openapi.editor.colors.TextAttributesKey
import com.intellij.openapi.project.Project
import com.intellij.openapi.vfs.VirtualFile
import com.intellij.platform.lsp.api.ProjectWideLspServerDescriptor
import com.intellij.platform.lsp.api.customization.LspCustomization
import com.intellij.platform.lsp.api.customization.LspFormattingSupport
import com.intellij.platform.lsp.api.customization.LspSemanticTokensSupport
import java.nio.file.Path

/**
 * Native IntelliJ Platform LSP descriptor spawning `faro lsp` over stdio for `.faro` files.
 *
 * Explicitly enables server-exclusive formatting (`faro fmt`) and full semantic tokens mapped to
 * IntelliJ's `DefaultLanguageHighlighterColors`.
 */
class FaroLspServerDescriptor(
    project: Project,
    private val faroBinary: Path,
) : ProjectWideLspServerDescriptor(project, "Faro") {

    override fun isSupportedFile(file: VirtualFile): Boolean =
        file.extension.equals("faro", ignoreCase = true)

    override fun createCommandLine(): GeneralCommandLine =
        GeneralCommandLine(faroBinary.toString(), "lsp")
            .withCharset(Charsets.UTF_8)
            .apply {
                project.basePath?.let { withWorkDirectory(it) }
            }

    override val lspCustomization: LspCustomization = object : LspCustomization() {
        override val formattingCustomizer = object : LspFormattingSupport() {
            override fun shouldFormatThisFileExclusivelyByServer(
                file: VirtualFile,
                ideCanFormatThisFileItself: Boolean,
                serverExplicitlyWantsToFormatThisFile: Boolean,
            ): Boolean = file.extension.equals("faro", ignoreCase = true)
        }

        override val semanticTokensCustomizer = object : LspSemanticTokensSupport() {
            override val tokenTypes: List<String> = listOf(
                "namespace",
                "type",
                "struct",
                "enum",
                "interface",
                "method",
                "property",
                "variable",
                "parameter",
                "keyword",
                "modifier",
                "comment",
                "string",
                "number",
                "operator",
                "decorator",
                "macro",
                "enumMember",
            )

            override fun getTextAttributesKey(
                tokenType: String,
                modifiers: List<String>,
            ): TextAttributesKey? =
                mapSemanticTokenColor(tokenType, modifiers)
                    ?: super.getTextAttributesKey(tokenType, modifiers)
        }
    }

    companion object {
        internal fun mapSemanticTokenColor(
            tokenType: String,
            modifiers: List<String>,
        ): TextAttributesKey? = when (tokenType) {
            "namespace" -> DefaultLanguageHighlighterColors.IDENTIFIER
            "type", "struct", "enum" -> DefaultLanguageHighlighterColors.CLASS_NAME
            "interface" -> DefaultLanguageHighlighterColors.INTERFACE_NAME
            "method" -> DefaultLanguageHighlighterColors.INSTANCE_METHOD
            "property" -> DefaultLanguageHighlighterColors.INSTANCE_FIELD
            "variable" -> if ("readonly" in modifiers) {
                DefaultLanguageHighlighterColors.CONSTANT
            } else {
                DefaultLanguageHighlighterColors.LOCAL_VARIABLE
            }
            "parameter" -> DefaultLanguageHighlighterColors.PARAMETER
            "keyword", "modifier" -> DefaultLanguageHighlighterColors.KEYWORD
            "comment" -> if ("defaultLibrary" in modifiers) {
                DefaultLanguageHighlighterColors.DOC_COMMENT
            } else {
                DefaultLanguageHighlighterColors.LINE_COMMENT
            }
            "string" -> DefaultLanguageHighlighterColors.STRING
            "number" -> DefaultLanguageHighlighterColors.NUMBER
            "operator" -> DefaultLanguageHighlighterColors.OPERATION_SIGN
            "decorator" -> DefaultLanguageHighlighterColors.METADATA
            "macro" -> DefaultLanguageHighlighterColors.PREDEFINED_SYMBOL
            "enumMember" -> DefaultLanguageHighlighterColors.CONSTANT
            else -> null
        }
    }
}
