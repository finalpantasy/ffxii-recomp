// DXVK's D3D11-on-Vulkan DLLs carried inside the exe, so `Renderer = vulkan` works from
// the one-file release. See analysis/vulkan-plan.md, section 2.
#pragma once

#include <string>

namespace ffxii::dxvk_embed {

// True when this build carries the two DLLs.
bool Embedded();

// Writes dxvk_d3d11.dll and dxvk_dxgi.dll to `dir` unless identical copies are already
// there. Returns false (and sets `error`) when nothing is embedded or a write fails.
bool Extract(const std::string& dir, std::string& error);

}  // namespace ffxii::dxvk_embed
