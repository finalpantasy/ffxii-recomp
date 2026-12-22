#include <cstdio>
#include <string>

#include "report.h"

using ffxii::report::Replace;
using ffxii::report::Trim;

int main() {
  int bad = 0;
  auto eq = [&](const std::string& got, const std::string& want) {
    if (got != want) ++bad, std::printf("got  %s\nwant %s\n", got.c_str(), want.c_str());
  };
  // Paths in either slash and any case.
  eq(Replace("a C:\\Homes\\Ann\\x c:/homes/ann/y", "C:\\Homes\\Ann", "<home>"), "a <home>\\x <home>/y");
  // A name only as a whole word.
  eq(Replace("D:/games/ann/ANN Joanna annex _ann", "Ann", "<user>", true), "D:/games/<user>/<user> Joanna annex _<user>");
  eq(Replace("abc", "", "x"), "abc");
  eq(Replace("ab", "abc", "x"), "ab");
  eq(Trim("one\ntwo\n", 10, 10), "one\ntwo\n");
  eq(Trim("aaaa\nbbbb\ncccc\ndddd\n", 6, 6), "aaaa\n[... 10 bytes left out ...]\ndddd\n");
  eq(Trim("aaaaaaaaaaaa", 3, 3), "aaa[... 6 bytes left out ...]\naaa");
  std::printf(bad ? "%d failed\n" : "all passed\n", bad);
  return bad != 0;
}
