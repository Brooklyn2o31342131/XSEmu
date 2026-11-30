#pragma once

#include <QString>

// Performance help for a running game's processes (Windows only; no-ops elsewhere).
namespace GameBoost {

enum class Priority { Normal = 0, AboveNormal = 1, High = 2 };

// Sets the process's priority class and opts it out of Windows power throttling (EcoQoS), so it
// keeps full CPU speed and its timer resolution while it is not the focused window. True when the
// process could be opened.
bool applyToProcess(qint64 pid, Priority priority);

// While on, Windows keeps the display and the PC awake (controller input does not count as input
// for the screen-off and sleep timers). Call from one thread, on at launch and off at exit.
void keepAwake(bool on);

// Sets Windows' per-app graphics preference (Settings → Display → Graphics) for exePath to the
// high-performance GPU, unless the user has already chosen one for it. On a laptop with two GPUs
// this keeps the game and its present path on the dedicated GPU. True when the preference is set.
bool preferHighPerformanceGpu(const QString& exePath);

}
