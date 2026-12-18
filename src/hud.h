// HUD items that script mods draw over the frame. Scripts fill the store on
// the game thread (ffxii.hud); the present overlay (mods_menu.cpp) reads it.
// Items sit at a fraction of the game picture or on a world position.
#pragma once

#include <chrono>
#include <cstdint>
#include <string>
#include <vector>

namespace ffxii::hud {

enum class Kind : uint8_t { kText, kRect };
enum class Align : uint8_t { kCenter, kLeft, kRight };

struct Item {
  Kind kind = Kind::kText;
  Align align = Align::kCenter;
  bool world = false;  // place at (wx, wy, wz); x and y are ignored
  bool box = false;    // dark backing behind text
  float x = 0.5f, y = 0.5f, w = 0, h = 0;  // fractions of the game picture
  float wx = 0, wy = 0, wz = 0;
  float dx = 0, dy = 0;  // offset in pixels of a 720-line picture
  float size = 1.0f;     // text height relative to the menu font
  float rise = 0;        // pixels of a 720-line picture per second
  float ttl = 0;         // seconds; 0 keeps the item until its layer changes
  uint32_t color = 0xFFFFFFFF;  // 0xRRGGBBAA
  std::string text;
  std::chrono::steady_clock::time_point born{};
};

// Replaces one mod's layer. An empty list removes it.
void SetLayer(const std::string& key, std::vector<Item> items);
// Removes every layer whose key starts with prefix (a mod that unloads).
void ClearPrefix(const std::string& prefix);
// Adds a transient item (ttl > 0).
void Add(Item item);
// Live items, with expired ones dropped.
std::vector<Item> Snapshot();
bool Empty();

}  // namespace ffxii::hud
