#include "report.h"

namespace ffxii::report {
namespace {

char Fold(char c) {
  if (c >= 'A' && c <= 'Z') return char(c + 32);
  return c == '\\' ? '/' : c;
}
bool WordChar(char c) {
  return (c >= '0' && c <= '9') || (c >= 'a' && c <= 'z') || (c >= 'A' && c <= 'Z') || (static_cast<unsigned char>(c) & 0x80);
}

}  // namespace

std::string Replace(std::string text, std::string_view from, std::string_view to, bool word) {
  if (from.empty()) return text;
  std::string out;
  out.reserve(text.size());
  size_t i = 0;
  while (i < text.size()) {
    size_t n = 0;
    if (text.size() - i >= from.size())
      while (n < from.size() && Fold(text[i + n]) == Fold(from[n])) ++n;
    const bool hit = n == from.size() &&
                     (!word || ((i == 0 || !WordChar(text[i - 1])) && (i + n == text.size() || !WordChar(text[i + n]))));
    if (hit) {
      out += to;
      i += n;
    } else {
      out += text[i++];
    }
  }
  return out;
}

std::string Trim(const std::string& text, size_t head, size_t tail) {
  if (text.size() <= head + tail) return text;
  size_t a = head ? text.rfind('\n', head - 1) : std::string::npos;
  a = a == std::string::npos ? head : a + 1;
  size_t b = text.find('\n', text.size() - tail);
  b = b == std::string::npos ? text.size() - tail : b + 1;
  return text.substr(0, a) + "[... " + std::to_string(b - a) + " bytes left out ...]\n" + text.substr(b);
}

}  // namespace ffxii::report
