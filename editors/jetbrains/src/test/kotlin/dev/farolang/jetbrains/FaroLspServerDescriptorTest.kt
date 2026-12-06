package dev.farolang.jetbrains

import com.intellij.openapi.editor.DefaultLanguageHighlighterColors
import dev.farolang.jetbrains.lsp.FaroLspServerDescriptor
import org.junit.Assert.assertEquals
import org.junit.Assert.assertNull
import org.junit.Test

class FaroLspServerDescriptorTest {
    @Test
    fun mapsDocCommentModifierToDocCommentColor() {
        assertEquals(
            DefaultLanguageHighlighterColors.DOC_COMMENT,
            FaroLspServerDescriptor.mapSemanticTokenColor("comment", listOf("defaultLibrary")),
        )
        assertEquals(
            DefaultLanguageHighlighterColors.LINE_COMMENT,
            FaroLspServerDescriptor.mapSemanticTokenColor("comment", emptyList()),
        )
    }

    @Test
    fun mapsReadonlyVariableAndUnknownToken() {
        assertEquals(
            DefaultLanguageHighlighterColors.CONSTANT,
            FaroLspServerDescriptor.mapSemanticTokenColor("variable", listOf("readonly")),
        )
        assertEquals(
            DefaultLanguageHighlighterColors.LOCAL_VARIABLE,
            FaroLspServerDescriptor.mapSemanticTokenColor("variable", emptyList()),
        )
        assertNull(FaroLspServerDescriptor.mapSemanticTokenColor("unknownType", emptyList()))
    }
}
