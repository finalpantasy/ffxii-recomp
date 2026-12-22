#pragma once
// See code_compiler.cpp.
#include <cstddef>
#include <string>
#include <vector>

namespace ffxii::builder {

struct HeaderFile {
  std::string name;  // path below the include root, e.g. "x86/lifted.h"
  const char* data;  // null-terminated at data[size]
  size_t size;
};

// Compiles one generated file to a COFF object. Headers come only from `headers`.
bool CompileFile(const std::string& source, const std::string& object,
                 const std::vector<HeaderFile>& headers, int opt_level, std::string& error);

// Runs lld-link with these arguments (no program name).
bool Link(const std::vector<std::string>& args, std::string& error);

}  // namespace ffxii::builder
