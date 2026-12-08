#pragma once

#include <array>
#include <cstddef>
#include <cstdint>
#include <span>
#include <utility>

namespace ffxii::audio {

inline constexpr std::array<std::size_t, 6> kVorbis51ToWasapi{0, 2, 1, 5, 4, 3};

inline bool CorrectMovie51SourceIndex(std::size_t channels, std::uint64_t& source) {
  if (channels != kVorbis51ToWasapi.size()) return true;
  constexpr std::array<std::uint64_t, 6> retail{0, 2, 1, 4, 3, 5};
  for (std::size_t output = 0; output < retail.size(); ++output) {
    if (source == retail[output]) {
      source = kVorbis51ToWasapi[output];
      break;
    }
  }
  return true;
}

inline bool FixMovie51Pcm16(std::span<std::int16_t> interleaved, std::size_t channels) {
  if (channels != kVorbis51ToWasapi.size() || interleaved.size() % channels != 0) return false;
  constexpr std::size_t lfe = 3;
  constexpr std::size_t back_right = 5;
  for (std::size_t frame = 0; frame < interleaved.size(); frame += channels)
    std::swap(interleaved[frame + lfe], interleaved[frame + back_right]);
  return true;
}

}  // namespace ffxii::audio
