#pragma once
// Host libvpx decode of the movie VP8 stream in place of the exe's bundled
// libvpx 1.6.0 (default; FFXII_VP8_HOST=0 turns it off, =verify to compare against the guest
// decoder frame by frame). See vp8_host.cpp.

namespace ffxii::vp8host {

// Installs the decode/get_frame/destroy entry hooks unless FFXII_VP8_HOST
// is 0 or off. Returns how many were installed.
int Install();

}  // namespace ffxii::vp8host
