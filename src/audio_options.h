// Speaker layout, headphone mode and night mode for the game's sound.
// Ini Speakers (auto, stereo, 5.1, 7.1, headphones) and NightMode (0, 1) in
// ffxii_recomp.ini; --speakers and --night-mode override them. Both also change
// while the game plays (SetSpeakers, SetNightMode): night mode and a smaller
// layout apply at the next mix buffer; a layout that needs more channels than
// the game's current mix makes the game reopen its audio (AudioReopenClients).
#pragma once

#include <string>

namespace ffxii::audio_options {

enum class Speakers { kAuto, kStereo, kSurround51, kSurround71, kHeadphones };
inline constexpr const char* kSpeakerNames[] = {"auto", "stereo", "5.1", "7.1", "headphones"};

// -1 for a name that is not in kSpeakerNames.
int FromName(const char* name);

// Before the game's entry point: the sound driver reads the layout once.
void Install();

// Live changes, from any thread. They do not write the ini (callers that
// persist a choice do that themselves).
void SetSpeakers(Speakers s);
void SetNightMode(bool on);
Speakers CurrentSpeakers();
bool NightModeOn();

// One line: layout, night mode, the game's mix and the device stream.
std::string Describe();

}  // namespace ffxii::audio_options
