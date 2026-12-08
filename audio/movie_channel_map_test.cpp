#include "movie_channel_map.h"

#include <array>
#include <cassert>
#include <cstdint>
#include <iostream>
#include <vector>

using ffxii::audio::CorrectMovie51SourceIndex;
using ffxii::audio::FixMovie51Pcm16;
using ffxii::audio::kVorbis51ToWasapi;

namespace {

void MappingPlacesEverySpeakerOnce() {
  constexpr std::array<std::size_t, 6> expected{0, 2, 1, 5, 4, 3};
  assert(kVorbis51ToWasapi == expected);
  std::array<bool, 6> used{};
  for (const std::size_t source : kVorbis51ToWasapi) {
    assert(source < used.size());
    assert(!used[source]);
    used[source] = true;
  }
}

void ProbeCorrectsTheRetailSourceSelection() {
  constexpr std::array<std::uint64_t, 6> retail{0, 2, 1, 4, 3, 5};
  for (std::size_t output = 0; output < retail.size(); ++output) {
    std::uint64_t source = retail[output];
    assert(CorrectMovie51SourceIndex(6, source));
    assert(source == kVorbis51ToWasapi[output]);
  }
  for (const std::size_t channels : {std::size_t{1}, std::size_t{2}, std::size_t{8}}) {
    std::uint64_t source = 4;
    assert(CorrectMovie51SourceIndex(channels, source));
    assert(source == 4);
  }
}

void CorrectionSwapsOnlyBackRightAndLfe() {
  std::vector<std::int16_t> pcm{0, 1, 2, 30, 4, 50, 10, 11, 12, 31, 14, 51};
  const std::vector<std::int16_t> expected{0, 1, 2, 50, 4, 30, 10, 11, 12, 51, 14, 31};
  assert(FixMovie51Pcm16(pcm, 6));
  assert(pcm == expected);
}

void OtherLayoutsAndPartialFramesStayUntouched() {
  for (const std::size_t channels : {std::size_t{1}, std::size_t{2}, std::size_t{4}, std::size_t{8}}) {
    std::vector<std::int16_t> pcm(channels * 2);
    for (std::size_t i = 0; i < pcm.size(); ++i) pcm[i] = static_cast<std::int16_t>(i + 1);
    const auto original = pcm;
    assert(!FixMovie51Pcm16(pcm, channels));
    assert(pcm == original);
  }
  std::vector<std::int16_t> partial{1, 2, 3, 4, 5};
  const auto original = partial;
  assert(!FixMovie51Pcm16(partial, 6));
  assert(partial == original);
}

}  // namespace

int main() {
  MappingPlacesEverySpeakerOnce();
  ProbeCorrectsTheRetailSourceSelection();
  CorrectionSwapsOnlyBackRightAndLfe();
  OtherLayoutsAndPartialFramesStayUntouched();
  std::cout << "movie channel map: 4 tests passed\n";
}
