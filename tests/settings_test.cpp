#include "../src/settings.h"

#include <algorithm>
#include <array>
#include <cstdint>
#include <cstdio>
#include <string>
#include <vector>

using ffxii::settings::Override;

static int g_fail = 0;
#define CHECK(x)                                                    \
  do {                                                              \
    if (!(x)) {                                                     \
      std::fprintf(stderr, "%s:%d: CHECK failed: %s\n", __FILE__, __LINE__, #x); \
      g_fail++;                                                     \
    }                                                               \
  } while (0)

static Override Good(const char* argument) {
  Override result{};
  std::string error;
  CHECK(ffxii::settings::ParseOverride(argument, result, error));
  return result;
}

static void Bad(const char* argument) {
  Override result{};
  std::string error;
  CHECK(!ffxii::settings::ParseOverride(argument, result, error));
  CHECK(!error.empty());
}

int main() {
  const std::string list = ffxii::settings::List();
  CHECK(std::count(list.begin(), list.end(), '\n') == 31);
  CHECK(list.find("Anisotropic: 1 (0), 2 (1), 4 (2), 8 (3), 16 (4)") != std::string::npos);
  CHECK(list.find("Resolution: WIDTHxHEIGHT") != std::string::npos);
  CHECK(list.find("MouseSensityX: signed 32-bit integer") != std::string::npos);
  CHECK(list.find("LastY: signed 32-bit integer\n") != std::string::npos);

  uint32_t index = 99;
  CHECK(ffxii::settings::IndexOf("Anisotropic", index) && index == 6);
  CHECK(!ffxii::settings::IndexOf("anisotropic", index));
  CHECK(Good("Anisotropic=16").index == 6);
  CHECK(Good("Anisotropic=16").value == 4);
  CHECK(Good("Anisotropic=4").value == 2);
  CHECK(Good("Anisotropic=3").value == 3);
  CHECK(Good("Shadow=High").value == 2);
  CHECK(Good("ScreenMode=SM_BORDERLESS").value == 2);
  CHECK(Good("Quality=VQ_CUSTOM").value == 3);
  CHECK(Good("VSync=Adaptive").value == 2);
  CHECK(Good("MSAA=CSAA16XQ").value == 5);
  CHECK(Good("PostAA=SMAA_1x").value == 1);
  CHECK(Good("HDAO=FullResolution").value == 2);
  CHECK(Good("DepthofField=Off").value == 0);
  CHECK(Good("CharacterSelfShadow=On").value == 1);
  CHECK(Good("WaterQuality=High").value == 1);
  CHECK(Good("BackBufferCount=TripleBuffer").value == 1);
  CHECK(Good("FrameLimit=60").value == 1);
  CHECK(Good("DecideButton=Cross").value == 1);
  CHECK(Good("Language=cn").value == 8);
  CHECK(Good("Resolution=3840x2160").value == 0x0F000870);
  CHECK(Good("Resolution=1280*720").value == 0x050002D0);
  CHECK(Good("Resolution=1920X1080").value == 0x07800438);
  CHECK(Good("WindowPosX=-120").value == std::uint32_t(-120));
  CHECK(Good("LUIDHigh=2147483647").value == 0x7FFFFFFF);
  CHECK(Good("LUIDLow=-2147483648").value == 0x80000000);

  Bad("");
  Bad("Anisotropic");
  Bad("=16");
  Bad("Anisotropic=");
  Bad("anisotropic=16");
  Bad("Anisotropic=3.0");
  Bad("Anisotropic=5");
  Bad("Anisotropic=-1");
  Bad("DepthofField=off");
  Bad("Resolution=3840");
  Bad("Resolution=3840x");
  Bad("Resolution=639x360");
  Bad("Resolution=640x359");
  Bad("Resolution=65536x360");
  Bad("Resolution=3840x2160x1");
  Bad("Brightness=2147483648");
  Bad("Brightness=1.5");
  Bad("Brightness= 1");

  std::array<Override, 3> overrides = {Good("Shadow=Low"), Good("Shadow=High"), Good("Glare=On")};
  CHECK(ffxii::settings::ValueFor(overrides, 7, 1) == 2);
  CHECK(ffxii::settings::ValueFor(overrides, 13, 0) == 1);
  CHECK(ffxii::settings::ValueFor(overrides, 8, 3) == 3);
  std::array<std::uint32_t, 31> fake_settings{};
  for (std::uint32_t index = 0; index < fake_settings.size(); ++index)
    fake_settings[index] = ffxii::settings::ValueFor(overrides, index, 99);
  CHECK(fake_settings[7] == 2 && fake_settings[13] == 1 && fake_settings[0] == 99);

  return g_fail ? 1 : 0;
}
