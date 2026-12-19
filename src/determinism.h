// Deterministic simulation, input recording and replay (analysis/determinism.md).
#pragma once

namespace recomp {
struct Ctx;
}

namespace ffxii::determinism {
// Reads FFXII_DETERMINISTIC, FFXII_RECORD, FFXII_REPLAY, FFXII_STATE_LOG and
// installs the hooks. Call from GameConfig::before_entry, after settings::Install.
void Install();
// Called at the start of every frame body 0x22A580 (frame_rate.cpp): marks the
// simulation thread and advances its virtual clock by one 1/60 s step.
bool On();  // the virtual 60 fps clock is in use
void BeginBody();
// Called in the task runner 0x248030 (frame_rate.cpp): the pre-anchor map reload.
void TaskRun(recomp::Ctx& c);
}  // namespace ffxii::determinism
