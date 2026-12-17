// Controller button pictures: the game's Xbox set, PlayStation or Nintendo.
// Config > Button Icons (src/config_rows.cpp), ini ButtonIcons, --button-icons.
#pragma once

namespace ffxii::button_icons {

enum Set { kXbox = 0, kPlayStation = 1, kNintendo = 2, kSetCount = 3 };

void Install();                  // before the game's entry point
int Get();                       // the set shown
void Set(int set);               // takes effect at once
const char* Name(int set);       // "xbox", "playstation", "nintendo"
int FromName(const char* name);  // -1 if unknown

}  // namespace ffxii::button_icons
