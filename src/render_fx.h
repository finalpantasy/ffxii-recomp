// The new rendering effects (SwARc win32/post_fx.cpp and hdr.cpp) as options: one table
// read by the command line, ffxii_recomp.ini, the launcher and the Mods menu.
#pragma once

#include <string>

namespace ffxii::render_fx {

struct Option {
  const char* key;    // ffxii_recomp.ini
  const char* env;    // the switch SwARc reads; the command line sets it first
  const char* flag;   // command line flag
  const char* label;  // launcher and Mods menu
  const char* help;
  const char* words[3];  // flag values and shown names, value 0 first ("Off"); unused are null
  const char* names[3];
  bool live;  // applies at once from the Mods menu; else at the next start
};

constexpr int kCount = 6;
const Option& At(int i);
int Choices(int i);
// The value in force: the environment, else ffxii_recomp.ini, else 0.
int Value(int i);
// Saves to ffxii_recomp.ini and, for live options, applies now.
void Set(int i, int value);
// Handles "--flag word" for one of the options; -1 not ours, 0 bad word, 1 taken.
int ParseFlag(const std::string& flag, const std::string& word);
// Copies saved choices into the switches the runtime reads, unless already set.
void ApplyIni();

}  // namespace ffxii::render_fx
