package dev.farolang.jetbrains.settings

import java.io.File
import java.nio.file.Files
import java.nio.file.Path

/**
 * Deterministic resolver for the native `faro` CLI binary:
 * 1. Explicit path configured in Settings -> Tools -> Faro
 * 2. Entries on `PATH`
 * 3. Standard Cargo / Homebrew install locations (crucial for macOS GUI Rider launches)
 */
object FaroBinaryResolver {
    fun resolve(
        configuredPath: String,
        pathEnv: String? = System.getenv("PATH"),
        userHome: String? = System.getProperty("user.home"),
        isWindows: Boolean = System.getProperty("os.name", "").lowercase().contains("win"),
    ): Path? {
        val trimmed = configuredPath.trim()
        if (trimmed.isNotEmpty()) {
            val explicit = Path.of(trimmed)
            return if (isExecutableFile(explicit, isWindows)) explicit else null
        }

        val exeName = if (isWindows) "faro.exe" else "faro"
        if (!pathEnv.isNullOrBlank()) {
            for (dir in pathEnv.split(File.pathSeparatorChar)) {
                if (dir.isBlank()) continue
                val candidate = Path.of(dir.trim(), exeName)
                if (isExecutableFile(candidate, isWindows)) {
                    return candidate
                }
            }
        }

        for (candidate in standardFallbackPaths(userHome, isWindows)) {
            if (isExecutableFile(candidate, isWindows)) {
                return candidate
            }
        }
        return null
    }

    internal fun standardFallbackPaths(userHome: String?, isWindows: Boolean): List<Path> {
        val out = mutableListOf<Path>()
        if (!userHome.isNullOrBlank()) {
            val exeName = if (isWindows) "faro.exe" else "faro"
            out.add(Path.of(userHome, ".cargo", "bin", exeName))
        }
        if (!isWindows) {
            out.add(Path.of("/opt/homebrew/bin/faro"))
            out.add(Path.of("/usr/local/bin/faro"))
        }
        return out
    }

    private fun isExecutableFile(path: Path, isWindows: Boolean): Boolean {
        if (!Files.isRegularFile(path)) return false
        return isWindows || Files.isExecutable(path)
    }
}
