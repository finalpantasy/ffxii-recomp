#pragma once
// Host libvpx decode of the movie VP8 stream in place of the exe's bundled
// libvpx 1.6.0 (FFXII_VP8_HOST=1, or =verify to compare against the guest
// decoder frame by frame). See vp8_host.cpp.

namespace ffxii::vp8host {

// Installs the decode/get_frame/destroy entry hooks when FFXII_VP8_HOST is
// set. Returns how many were installed.
int Install();

}  // namespace ffxii::vp8host
