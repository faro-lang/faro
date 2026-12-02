package dev.farolang.jetbrains.settings

import com.intellij.openapi.application.ApplicationManager
import com.intellij.openapi.components.PersistentStateComponent
import com.intellij.openapi.components.State
import com.intellij.openapi.components.Storage

/**
 * Persists user-configured `faro` CLI binary path under Settings -> Tools -> Faro.
 */
@State(
    name = "dev.farolang.jetbrains.settings.FaroSettingsState",
    storages = [Storage("faro.xml")],
)
class FaroSettingsState : PersistentStateComponent<FaroSettingsState.State> {
    data class State(
        var faroBinaryPath: String = "",
    )

    private var myState = State()

    override fun getState(): State = myState

    override fun loadState(state: State) {
        myState = state
    }

    var faroBinaryPath: String
        get() = myState.faroBinaryPath
        set(value) {
            myState.faroBinaryPath = value.trim()
        }

    companion object {
        fun getInstance(): FaroSettingsState =
            ApplicationManager.getApplication().getService(FaroSettingsState::class.java)
    }
}
