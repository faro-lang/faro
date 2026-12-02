package dev.farolang.jetbrains

import dev.farolang.jetbrains.lsp.FaroLspServerSupportProvider
import dev.farolang.jetbrains.settings.FaroBinaryResolver
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Test
import java.nio.file.Files

class FaroBinaryResolverTest {
    @Test
    fun prefersExplicitConfiguredExecutableOverPath() {
        val tempDir = Files.createTempDirectory("faro_resolver_test")
        try {
            val explicit = tempDir.resolve("custom-faro")
            Files.writeString(explicit, "#!/bin/sh\n")
            explicit.toFile().setExecutable(true)

            val pathBin = tempDir.resolve("faro")
            Files.writeString(pathBin, "#!/bin/sh\n")
            pathBin.toFile().setExecutable(true)

            val resolved = FaroBinaryResolver.resolve(
                configuredPath = explicit.toString(),
                pathEnv = tempDir.toString(),
                userHome = tempDir.toString(),
                isWindows = false,
            )
            assertEquals(explicit, resolved)
        } finally {
            tempDir.toFile().deleteRecursively()
        }
    }

    @Test
    fun fallsBackToCargoBinWhenPathEmpty() {
        val tempHome = Files.createTempDirectory("faro_home_test")
        try {
            val cargoBin = tempHome.resolve(".cargo").resolve("bin")
            Files.createDirectories(cargoBin)
            val faroExe = cargoBin.resolve("faro")
            Files.writeString(faroExe, "#!/bin/sh\n")
            faroExe.toFile().setExecutable(true)

            val resolved = FaroBinaryResolver.resolve(
                configuredPath = "",
                pathEnv = "",
                userHome = tempHome.toString(),
                isWindows = false,
            )
            assertEquals(faroExe, resolved)
        } finally {
            tempHome.toFile().deleteRecursively()
        }
    }

    @Test
    fun returnsNullWhenConfiguredPathMissing() {
        val resolved = FaroBinaryResolver.resolve(
            configuredPath = "/nonexistent/faro-missing-binary",
            pathEnv = "",
            userHome = "/nonexistent",
            isWindows = false,
        )
        assertNull(resolved)
    }

    @Test
    fun resolvesWindowsCargoExecutable() {
        val tempHome = Files.createTempDirectory("faro_win_test")
        try {
            val cargoBin = tempHome.resolve(".cargo").resolve("bin")
            Files.createDirectories(cargoBin)
            val faroExe = cargoBin.resolve("faro.exe")
            Files.writeString(faroExe, "stub")

            val resolved = FaroBinaryResolver.resolve(
                configuredPath = "",
                pathEnv = "",
                userHome = tempHome.toString(),
                isWindows = true,
            )
            assertEquals(faroExe, resolved)
        } finally {
            tempHome.toFile().deleteRecursively()
        }
    }

    @Test
    fun matchesFaroExtensionCaseInsensitively() {
        assertTrue(FaroLspServerSupportProvider.isFaroExtension("faro"))
        assertTrue(FaroLspServerSupportProvider.isFaroExtension("FARO"))
        assertTrue(FaroLspServerSupportProvider.isFaroExtension("Faro"))
        assertFalse(FaroLspServerSupportProvider.isFaroExtension("rs"))
        assertFalse(FaroLspServerSupportProvider.isFaroExtension(null))
    }
}
