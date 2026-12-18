// Speaker layout, headphone mode and night mode for the game's sound.
// Ini Speakers (auto, stereo, 5.1, 7.1, headphones) and NightMode (0, 1) in
// ffxii_recomp.ini; --speakers and --night-mode override them.
#pragma once

namespace ffxii::audio_options {

enum class Speakers { kAuto, kStereo, kSurround51, kSurround71, kHeadphones };
inline constexpr const char* kSpeakerNames[] = {"auto", "stereo", "5.1", "7.1", "headphones"};

// -1 for a name that is not in kSpeakerNames.
int FromName(const char* name);

// Before the game's entry point: the sound driver reads the layout once.
void Install();

}  // namespace ffxii::audio_options
