#include "settings.h"

#include <algorithm>
#include <array>
#include <charconv>
#include <mutex>
#include <string>
#include <vector>

namespace ffxii::settings {
namespace {

struct Definition {
  const char* name;
  const char* const* values;
  std::uint32_t value_count;
  bool resolution = false;
};

constexpr const char* kLanguage[] = {"jp", "en", "fr", "de", "it", "es", "kr", "ch", "cn"};
constexpr const char* kScreenMode[] = {"SM_WINDOW", "SM_FULLSCREEN", "SM_BORDERLESS"};
constexpr const char* kQuality[] = {"VQ_LOW", "VQ_MEDIUM", "VQ_HIGH", "VQ_CUSTOM"};
constexpr const char* kVSync[] = {"Off", "On", "Adaptive"};
constexpr const char* kAnisotropic[] = {"1", "2", "4", "8", "16"};
constexpr const char* kShadow[] = {"Low", "Medium", "High"};
constexpr const char* kMsaa[] = {"Off", "MSAA2X", "MSAA4X", "MSAA8X", "CSAA16x", "CSAA16XQ", "MSAA16x"};
constexpr const char* kPostAa[] = {"FXAA", "SMAA_1x"};
constexpr const char* kHdao[] = {"Off", "HalfResolution", "FullResolution"};
constexpr const char* kToggle[] = {"Off", "On"};
constexpr const char* kWaterQuality[] = {"Low", "High"};
constexpr const char* kBackBufferCount[] = {"DoubleBuffer", "TripleBuffer"};
constexpr const char* kFrameLimit[] = {"30", "60"};
constexpr const char* kDecideButton[] = {"Circle", "Cross"};

constexpr Definition kDefinitions[] = {
    {"Language", kLanguage, 9},
    {"Resolution", nullptr, 0, true},
    {"ScreenMode", kScreenMode, 3},
    {"Quality", kQuality, 4},
    {"Brightness", nullptr, 0},
    {"VSync", kVSync, 3},
    {"Anisotropic", kAnisotropic, 5},
    {"Shadow", kShadow, 3},
    {"MSAA", kMsaa, 7},
    {"PostAA", kPostAa, 2},
    {"HDAO", kHdao, 3},
    {"WindowSize", nullptr, 0},
    {"DepthofField", kToggle, 2},
    {"Glare", kToggle, 2},
    {"SoftParticle", kToggle, 2},
    {"CharacterSelfShadow", kToggle, 2},
    {"WaterQuality", kWaterQuality, 2},
    {"BackBufferCount", kBackBufferCount, 2},
    {"FrameLimit", kFrameLimit, 2},
    {"DeviceID", nullptr, 0},
    {"LUIDLow", nullptr, 0},
    {"LUIDHigh", nullptr, 0},
    {"CameraRevise", kToggle, 2},
    {"MouseSensityX", nullptr, 0},
    {"MouseSensityY", nullptr, 0},
    {"DecideButton", kDecideButton, 2},
    {"Monitor", nullptr, 0},
    {"WindowPosX", nullptr, 0},
    {"WindowPosY", nullptr, 0},
    {"LastX", nullptr, 0},
    {"LastY", nullptr, 0},
};

std::mutex g_overrides_mutex;
std::shared_ptr<const std::vector<Override>> g_overrides = std::make_shared<const std::vector<Override>>();

bool Integer(std::string_view text, std::int32_t& value) {
  if (text.empty()) return false;
  const char* first = text.data();
  const char* last = first + text.size();
  const auto result = std::from_chars(first, last, value);
  return result.ec == std::errc{} && result.ptr == last;
}

bool Resolution(std::string_view text, std::uint32_t& value) {
  const std::size_t split = text.find_first_of("xX*");
  if (split == std::string_view::npos || split == 0 || split + 1 == text.size() ||
      text.find_first_of("xX*", split + 1) != std::string_view::npos)
    return false;
  std::int32_t width, height;
  if (!Integer(text.substr(0, split), width) || !Integer(text.substr(split + 1), height) ||
      width < 640 || width > 65535 || height < 360 || height > 65535)
    return false;
  value = (std::uint32_t(width) << 16) | std::uint32_t(height);
  return true;
}

}  // namespace

std::string List() {
  std::string out;
  for (const Definition& definition : kDefinitions) {
    out += definition.name;
    out += ": ";
    if (definition.resolution) {
      out += "WIDTHxHEIGHT (640..65535 x 360..65535)";
    } else if (definition.values) {
      for (std::uint32_t i = 0; i < definition.value_count; ++i) {
        if (i) out += ", ";
        out += definition.values[i];
        out += " (" + std::to_string(i) + ")";
      }
    } else {
      out += "signed 32-bit integer";
    }
    out += '\n';
  }
  return out;
}

bool ParseOverride(std::string_view argument, Override& out, std::string& error) {
  const std::size_t equals = argument.find('=');
  if (equals == std::string_view::npos || equals == 0 || equals + 1 == argument.size()) {
    error = "expected Name=Value with a nonempty name and value";
    return false;
  }
  const std::string_view name = argument.substr(0, equals);
  const std::string_view requested = argument.substr(equals + 1);
  const auto definition = std::find_if(std::begin(kDefinitions), std::end(kDefinitions),
                                       [&](const Definition& d) { return name == d.name; });
  if (definition == std::end(kDefinitions)) {
    error = "unknown setting '" + std::string(name) + "'";
    return false;
  }
  std::uint32_t value = 0;
  if (definition->resolution) {
    if (!Resolution(requested, value)) {
      error = "Resolution expects WIDTHxHEIGHT, at least 640x360, with both dimensions at most 65535";
      return false;
    }
  } else if (definition->values) {
    bool found = false;
    for (std::uint32_t i = 0; i < definition->value_count; ++i) {
      if (requested == definition->values[i]) {
        value = i;
        found = true;
        break;
      }
    }
    if (!found) {
      std::int32_t index;
      if (!Integer(requested, index) || index < 0 || std::uint32_t(index) >= definition->value_count) {
        error = "unknown value '" + std::string(requested) + "' for " + definition->name + "; expected ";
        for (std::uint32_t i = 0; i < definition->value_count; ++i) {
          if (i) error += ", ";
          error += definition->values[i];
        }
        error += " or an index from 0 to " + std::to_string(definition->value_count - 1);
        return false;
      }
      value = std::uint32_t(index);
    }
  } else {
    std::int32_t integer;
    if (!Integer(requested, integer)) {
      error = std::string(definition->name) + " expects a signed 32-bit integer";
      return false;
    }
    value = std::uint32_t(integer);
  }
  out = Override{std::uint32_t(definition - kDefinitions), value,
                 definition->name, std::string(requested)};
  return true;
}

std::uint32_t ValueFor(std::span<const Override> overrides, std::uint32_t index,
                       std::uint32_t incoming) {
  for (auto it = overrides.rbegin(); it != overrides.rend(); ++it)
    if (it->index == index) return it->value;
  return incoming;
}

bool IndexOf(std::string_view name, std::uint32_t& index) {
  const auto definition = std::find_if(std::begin(kDefinitions), std::end(kDefinitions),
                                       [&](const Definition& d) { return name == d.name; });
  if (definition == std::end(kDefinitions)) return false;
  index = std::uint32_t(definition - kDefinitions);
  return true;
}

std::shared_ptr<const std::vector<Override>> Overrides() {
  std::lock_guard lock(g_overrides_mutex);
  return g_overrides;
}

bool AddOverride(std::string_view argument, std::string& error) {
  Override override;
  if (!ParseOverride(argument, override, error)) return false;
  std::lock_guard lock(g_overrides_mutex);
  auto next = std::make_shared<std::vector<Override>>(*g_overrides);
  for (auto& existing : *next) {
    if (existing.index == override.index) {
      existing = std::move(override);
      g_overrides = std::move(next);
      return true;
    }
  }
  next->push_back(std::move(override));
  g_overrides = std::move(next);
  return true;
}

}  // namespace ffxii::settings
