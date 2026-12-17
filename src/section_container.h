// Split-container section files (External File Loader `<path>.dir/section_NNN.*`).
//
// A container keeps a header table of u32 section start offsets. Section n's
// slot is at base + 4n; it runs to the next larger slot value or the file end.
// A slot of 0 or 0xFFFFFFFF is an empty section and cannot be replaced.
// Replacing a section writes it at its old start, zero-pads it to the
// container's alignment and moves every slot above the old start by the size
// difference. Nothing is appended. EBP2 scripts use EbpReplaceSection.
//
// Header-only so host tests and the runtime share it without a new source file.

#pragma once

#include <cstdint>
#include <cstring>
#include <map>
#include <optional>
#include <string>

#include "text_formats.h"

namespace ffxii::text {

struct SlotLayout {
  const char* name;  // "ard" or "pack"
  size_t base;       // slot of section 0
  size_t first;      // first slot of the table
  size_t hdr_end;    // end of the table
  size_t align;      // replaced sections are padded to this
};

namespace slot_detail {
inline uint32_t Get(const Bytes& d, size_t at) {
  uint32_t v;
  std::memcpy(&v, d.data() + at, 4);
  return v;
}
inline void Put(Bytes& d, size_t at, uint32_t v) { std::memcpy(d.data() + at, &v, 4); }
}  // namespace slot_detail

// FF12AR03 (.ard): slots 0x08..0x30, section n at 0x08 + 4n (slot 0x0C is the tail).
// Offset-table pack: no magic, u32 0 is the table size, section n at 4n.
inline std::optional<SlotLayout> SlotLayoutOf(const Bytes& d) {
  using slot_detail::Get;
  if (d.size() >= 0x30 && std::memcmp(d.data(), "FF12AR03", 8) == 0)
    return SlotLayout{"ard", 0x08, 0x08, 0x30, 0x10};
  if (d.size() >= 16) {
    const size_t h = Get(d, 0);
    if (h >= 0x20 && h <= 0x1000 && h % 4 == 0 && h <= d.size()) {
      size_t prev = 0;
      for (size_t s = 0; s < h; s += 4) {
        const uint32_t v = Get(d, s);
        if (v == 0xFFFFFFFFu) continue;
        if (v < prev || v > d.size()) return std::nullopt;
        prev = v;
      }
      return SlotLayout{"pack", 0, 0, h, 0x40};
    }
  }
  return std::nullopt;
}

// Section n's byte range [start, end); false if the slot is outside the table or empty.
inline bool SlotRange(const Bytes& d, const SlotLayout& lay, size_t n, size_t& start, size_t& end) {
  using slot_detail::Get;
  const size_t at = lay.base + 4 * n;
  if (at + 4 > lay.hdr_end || at < lay.first || lay.hdr_end > d.size()) return false;
  start = Get(d, at);
  if (start == 0 || start > d.size()) return false;  // also 0xFFFFFFFF
  end = d.size();
  for (size_t s = lay.first; s < lay.hdr_end; s += 4) {
    const size_t v = Get(d, s);
    if (v > start && v < end) end = v;
  }
  return true;
}

inline bool SlotReplace(const Bytes& d, const SlotLayout& lay, size_t n, const Bytes& sec, Bytes& out,
                        std::string& err) {
  size_t t = 0, end = 0;
  if (!SlotRange(d, lay, n, t, end)) {
    err = std::string("no ") + lay.name + " section " + std::to_string(n) + " (empty or out of range)";
    return false;
  }
  Bytes padded = sec;
  while ((t + padded.size()) % lay.align) padded.push_back(0);
  const int64_t delta = int64_t(padded.size()) - int64_t(end - t);
  Bytes o;
  o.reserve(d.size() - (end - t) + padded.size());
  o.insert(o.end(), d.begin(), d.begin() + t);
  o.insert(o.end(), padded.begin(), padded.end());
  o.insert(o.end(), d.begin() + end, d.end());
  for (size_t s = lay.first; s < lay.hdr_end; s += 4) {
    const uint32_t v = slot_detail::Get(o, s);
    if (v > t && v != 0xFFFFFFFFu) slot_detail::Put(o, s, uint32_t(int64_t(v) + delta));
  }
  out = std::move(o);
  return true;
}

// Structure check of a rebuilt container: slots inside the file, nonzero slots in order.
inline bool SlotCheck(const Bytes& d, const SlotLayout& lay, std::string& err) {
  size_t prev = 0, tail = 0;
  for (size_t s = lay.first; s < lay.hdr_end; s += 4) {
    const uint32_t v = slot_detail::Get(d, s);
    if (v == 0 || v == 0xFFFFFFFFu) continue;
    if (v > d.size()) return err = "slot at " + std::to_string(s) + " beyond the file", false;
    if (std::strcmp(lay.name, "ard") == 0 && s == 0x0C) {  // the tail, the largest slot
      tail = v;
      continue;
    }
    if (v < prev) return err = "slot at " + std::to_string(s) + " out of order", false;
    prev = v;
  }
  if (tail && tail < prev) return err = "tail slot is before the last section", false;
  return true;
}

// Container kind name for reports ("ard", "pack", "ebp"), or nullptr if unknown.
inline const char* SectionContainerKind(const Bytes& d) {
  if (IsEbp(d)) return "ebp";
  if (const auto lay = SlotLayoutOf(d)) return lay->name;
  return nullptr;
}

// Replaces sections in ascending order on `d` (the layout comes from `d`).
// All or nothing: on the first failure `err` names it and `out` is untouched.
inline bool ApplySectionFiles(const Bytes& d, const std::map<int, Bytes>& secs, Bytes& out, std::string& err) {
  if (IsEbp(d)) {
    Bytes cur = d;
    for (const auto& [k, sec] : secs) {
      Bytes next;
      if (!EbpReplaceSection(cur, k, sec, next, err)) return false;
      cur = std::move(next);
    }
    out = std::move(cur);
    return true;
  }
  const auto lay = SlotLayoutOf(d);
  if (!lay) return err = "unknown container (no FF12AR03, EBP2 or offset table)", false;
  Bytes cur = d;
  for (const auto& [k, sec] : secs) {
    Bytes next;
    if (k < 0 || !SlotReplace(cur, *lay, size_t(k), sec, next, err)) {
      if (k < 0) err = "bad section number";
      return false;
    }
    cur = std::move(next);
  }
  if (!SlotCheck(cur, *lay, err)) return false;
  out = std::move(cur);
  return true;
}

// "<p>.dir/section_<digits>[.ext]" (already normalized to lower case): sets the
// container path and section number. Returns false for other paths.
inline bool ParseSectionPath(const std::string& path, std::string& container, int& n) {
  const size_t slash = path.rfind('/');
  if (slash == std::string::npos || slash < 5 || path.compare(slash - 4, 4, ".dir") != 0) return false;
  const std::string name = path.substr(slash + 1);
  if (name.compare(0, 8, "section_") != 0) return false;
  size_t i = 8, v = 0;
  while (i < name.size() && name[i] >= '0' && name[i] <= '9' && i < 8 + 6) v = v * 10 + size_t(name[i++] - '0');
  if (i == 8 || (i < name.size() && name[i] != '.')) return false;
  container = path.substr(0, slash - 4);
  n = int(v);
  return true;
}

}  // namespace ffxii::text
