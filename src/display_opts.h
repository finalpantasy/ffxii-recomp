// Display options that are not Config rows: battery saver and draw distance
// (analysis/display-options.md).
#pragma once

#include <string>

namespace ffxii::display_opts {

// Battery saver, read once at start: FFXII_BATTERY_SAVER, else BatterySaver in
// ffxii_recomp.ini, each "auto" (default: on while the PC runs on battery),
// "on" or "off". FFXII_POWER=battery|ac replaces the power reading (tests).
// When active it caps the game at 30 fps and lowers the GPU-heavy settings for
// this run; the saved settings are put back whenever the game writes them.
// Call after ApplyIni's switches are set and before the runtime starts.
void ApplyBatterySaverEnv();  // before config_rows::ApplyIni
void ApplyBatterySaver(const std::string& game_setting_ini);

// Restores the player's own values in a GameSetting.ini the game just wrote.
void GameFileClosed(const std::string& host_path, bool write_intent);

// Draw distance: FFXII_DRAW_DISTANCE (--draw-distance), else DrawDistance in
// ffxii_recomp.ini; 1 (original) to 4. Hooks the camera slot copy 0x3820C0 and
// multiplies the far plane, which the projection and the cull frustum read.
void InstallDrawDistance();
void SetDrawDistance(float k);  // 1 to 4, applies at once and saves
float DrawDistance();

}  // namespace ffxii::display_opts
