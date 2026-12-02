package dev.farolang.jetbrains.lsp

import com.intellij.notification.NotificationAction
import com.intellij.notification.NotificationGroupManager
import com.intellij.notification.NotificationType
import com.intellij.openapi.options.ShowSettingsUtil
import com.intellij.openapi.project.Project
import com.intellij.openapi.util.Key
import com.intellij.openapi.vfs.VirtualFile
import com.intellij.platform.lsp.api.LspServerSupportProvider
import dev.farolang.jetbrains.settings.FaroBinaryResolver
import dev.farolang.jetbrains.settings.FaroSettingsConfigurable
import dev.farolang.jetbrains.settings.FaroSettingsState

/**
 * Starts [`FaroLspServerDescriptor`] whenever a `.faro` file is opened in Rider/IntelliJ, or
 * surfaces a once-per-project notification linking to Settings -> Tools -> Faro if `faro` is absent.
 */
class FaroLspServerSupportProvider : LspServerSupportProvider {
    override fun fileOpened(
        project: Project,
        file: VirtualFile,
        serverStarter: LspServerSupportProvider.LspServerStarter,
    ) {
        if (!isFaroExtension(file.extension)) {
            return
        }
        val configured = FaroSettingsState.getInstance().faroBinaryPath
        val resolved = FaroBinaryResolver.resolve(configured)
        if (resolved != null) {
            serverStarter.ensureServerStarted(FaroLspServerDescriptor(project, resolved))
            return
        }
        notifyMissingBinaryOnce(project)
    }

    private fun notifyMissingBinaryOnce(project: Project) {
        if (project.getUserData(MISSING_NOTIFIED_KEY) == true) {
            return
        }
        project.putUserData(MISSING_NOTIFIED_KEY, true)
        NotificationGroupManager.getInstance()
            .getNotificationGroup("Faro")
            .createNotification(
                "Faro language server not found",
                "Install `faro` on PATH (or ~/.cargo/bin/faro) or configure its binary path in Settings -> Tools -> Faro.",
                NotificationType.WARNING,
            )
            .addAction(
                NotificationAction.createSimpleExpiring("Configure Faro Path...") {
                    ShowSettingsUtil.getInstance()
                        .showSettingsDialog(project, FaroSettingsConfigurable::class.java)
                },
            )
            .notify(project)
    }

    companion object {
        private val MISSING_NOTIFIED_KEY = Key.create<Boolean>("dev.farolang.jetbrains.missingBinaryNotified")

        internal fun isFaroExtension(extension: String?): Boolean =
            extension.equals("faro", ignoreCase = true)
    }
}
