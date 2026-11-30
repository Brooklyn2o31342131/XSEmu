#include "GameBoost.h"

#include <QDir>
#include <QFileInfo>

#ifdef Q_OS_WIN
#include <windows.h>
#endif

namespace GameBoost {

bool applyToProcess(qint64 pid, Priority priority)
{
#ifdef Q_OS_WIN
    HANDLE h = OpenProcess(PROCESS_SET_INFORMATION | PROCESS_QUERY_LIMITED_INFORMATION, FALSE, static_cast<DWORD>(pid));
    if (!h)
        return false;
    const DWORD cls = priority == Priority::High          ? HIGH_PRIORITY_CLASS
                      : priority == Priority::AboveNormal ? ABOVE_NORMAL_PRIORITY_CLASS
                                                          : NORMAL_PRIORITY_CLASS;
    SetPriorityClass(h, cls);
    // ControlMask names the policies we decide; StateMask 0 turns each of them off for this process.
    PROCESS_POWER_THROTTLING_STATE state{};
    state.Version = PROCESS_POWER_THROTTLING_CURRENT_VERSION;
    state.ControlMask = PROCESS_POWER_THROTTLING_EXECUTION_SPEED | PROCESS_POWER_THROTTLING_IGNORE_TIMER_RESOLUTION;
    state.StateMask = 0;
    SetProcessInformation(h, ProcessPowerThrottling, &state, sizeof(state));
    CloseHandle(h);
    return true;
#else
    Q_UNUSED(pid);
    Q_UNUSED(priority);
    return false;
#endif
}

void keepAwake(bool on)
{
#ifdef Q_OS_WIN
    SetThreadExecutionState(on ? (ES_CONTINUOUS | ES_SYSTEM_REQUIRED | ES_DISPLAY_REQUIRED) : ES_CONTINUOUS);
#else
    Q_UNUSED(on);
#endif
}

bool preferHighPerformanceGpu(const QString& exePath)
{
#ifdef Q_OS_WIN
    const QFileInfo info(exePath);
    if (exePath.isEmpty() || !info.isFile())
        return false;
    // the value name is the full path with backslashes (QSettings would read them as key separators)
    const std::wstring name = QDir::toNativeSeparators(info.absoluteFilePath()).toStdWString();
    const wchar_t* key = L"Software\\Microsoft\\DirectX\\UserGpuPreferences";
    DWORD size = 0;
    if (RegGetValueW(HKEY_CURRENT_USER, key, name.c_str(), RRF_RT_REG_SZ, nullptr, nullptr, &size) == ERROR_SUCCESS)
        return true; // already chosen (by us or the user): leave it
    const std::wstring value = L"GpuPreference=2;";
    return RegSetKeyValueW(HKEY_CURRENT_USER, key, name.c_str(), REG_SZ, value.c_str(),
                           static_cast<DWORD>((value.size() + 1) * sizeof(wchar_t))) == ERROR_SUCCESS;
#else
    Q_UNUSED(exePath);
    return false;
#endif
}

}
