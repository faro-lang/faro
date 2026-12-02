package dev.farolang.jetbrains.settings

import com.intellij.execution.configurations.GeneralCommandLine
import com.intellij.execution.util.ExecUtil
import com.intellij.openapi.application.ApplicationManager
import com.intellij.openapi.application.ModalityState
import com.intellij.openapi.fileChooser.FileChooserDescriptorFactory
import com.intellij.openapi.options.Configurable
import com.intellij.openapi.project.ProjectManager
import com.intellij.openapi.ui.TextFieldWithBrowseButton
import com.intellij.platform.lsp.api.LspServerManager
import dev.farolang.jetbrains.lsp.FaroLspServerSupportProvider
import java.awt.BorderLayout
import java.awt.FlowLayout
import javax.swing.JButton
import javax.swing.JComponent
import javax.swing.JLabel
import javax.swing.JPanel

/**
 * Settings -> Tools -> Faro UI for configuring the `faro` CLI binary path and testing it off-EDT.
 */
class FaroSettingsConfigurable : Configurable {
    private var pathField: TextFieldWithBrowseButton? = null
    private var statusLabel: JLabel? = null

    override fun getDisplayName(): String = "Faro"

    override fun createComponent(): JComponent {
        val field = TextFieldWithBrowseButton()
        field.addBrowseFolderListener(
            "Select Faro Binary",
            "Select the native `faro` CLI executable",
            null,
            FileChooserDescriptorFactory.createSingleFileNoJarsDescriptor(),
        )
        pathField = field

        val status = JLabel("Leave empty to auto-detect `faro` from PATH or ~/.cargo/bin/faro.")
        statusLabel = status

        val testBtn = JButton("Test Binary").apply {
            addActionListener { runVersionProbeOffEdt(field.text.trim(), status) }
        }

        val topRow = JPanel(BorderLayout(8, 0)).apply {
            add(JLabel("Faro binary path:"), BorderLayout.WEST)
            add(field, BorderLayout.CENTER)
            add(testBtn, BorderLayout.EAST)
        }
        val statusRow = JPanel(FlowLayout(FlowLayout.LEFT, 0, 8)).apply {
            add(status)
        }
        return JPanel(BorderLayout()).apply {
            add(topRow, BorderLayout.NORTH)
            add(statusRow, BorderLayout.CENTER)
        }
    }

    override fun isModified(): Boolean =
        (pathField?.text?.trim() ?: "") != FaroSettingsState.getInstance().faroBinaryPath

    override fun apply() {
        val settings = FaroSettingsState.getInstance()
        settings.faroBinaryPath = pathField?.text?.trim() ?: ""
        for (project in ProjectManager.getInstance().openProjects) {
            if (!project.isDisposed) {
                LspServerManager.getInstance(project)
                    .stopAndRestartIfNeeded(FaroLspServerSupportProvider::class.java)
            }
        }
    }

    override fun reset() {
        pathField?.text = FaroSettingsState.getInstance().faroBinaryPath
    }

    override fun disposeUIResources() {
        pathField = null
        statusLabel = null
    }

    private fun runVersionProbeOffEdt(configuredPath: String, status: JLabel) {
        status.text = "Checking `faro --version`..."
        ApplicationManager.getApplication().executeOnPooledThread {
            val resolved = FaroBinaryResolver.resolve(configuredPath)
            val message = if (resolved == null) {
                "Not found: configure an executable `faro` binary path."
            } else {
                try {
                    val cmd = GeneralCommandLine(resolved.toString(), "--version")
                    val out = ExecUtil.execAndGetOutput(cmd, 2000)
                    when {
                        out.isTimeout -> "Timed out after 2s running `${resolved}` --version."
                        out.exitCode == 0 -> "OK (${resolved}): ${out.stdout.trim()}"
                        else -> "Failed (exit ${out.exitCode}): ${out.stderr.trim()}"
                    }
                } catch (ex: Exception) {
                    "Error executing `${resolved}`: ${ex.message}"
                }
            }
            ApplicationManager.getApplication().invokeLater(
                { status.text = message },
                ModalityState.any(),
            )
        }
    }
}
