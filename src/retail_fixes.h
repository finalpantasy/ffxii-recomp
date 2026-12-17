// Fixes for bugs that ship in the original game (on by default; --no-retail-fixes
// or FFXII_NO_RETAIL_FIXES=1 keeps the original behavior). See retail_fixes.cpp.
#pragma once

namespace ffxii::retail_fixes {

struct Fix {
  const char* id;
  const char* name;
  bool on;
};

void Install();                // before the game's entry point
const Fix* List(int* count);   // every fix and whether it is on
bool Enabled();                // the master switch (Config > Bug Fixes)
void SetEnabled(bool on);      // takes effect at once
}  // namespace ffxii::retail_fixes
