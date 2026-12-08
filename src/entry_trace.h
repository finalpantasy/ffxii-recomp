#pragma once

#include <cstdint>

namespace ffxii::entry_trace {

void Install();
bool Start(const char* path, uint32_t delay = 0);

}  // namespace ffxii::entry_trace
