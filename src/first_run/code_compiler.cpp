// The compiler that turns the player's own translated game code into machine
// code, linked into the executable (LLVM, clang and lld, Apache-2.0 with LLVM
// exceptions). Runs only in worker processes started by the first-run build.
#include "code_compiler.h"

#include <clang/Basic/DiagnosticOptions.h>
#include <clang/CodeGen/CodeGenAction.h>
#include <clang/Frontend/CompilerInstance.h>
#include <clang/Frontend/CompilerInvocation.h>
#include <clang/Frontend/TextDiagnosticPrinter.h>
#include <lld/Common/Driver.h>
#include <llvm/Support/TargetSelect.h>
#include <llvm/Support/VirtualFileSystem.h>
#include <llvm/Support/raw_ostream.h>

LLD_HAS_DRIVER(coff)

extern "C" {
void LLVMInitializeX86TargetInfo();
void LLVMInitializeX86Target();
void LLVMInitializeX86TargetMC();
void LLVMInitializeX86AsmPrinter();
void LLVMInitializeX86AsmParser();
}

namespace ffxii::builder {

bool CompileFile(const std::string& source, const std::string& object,
                 const std::vector<HeaderFile>& headers, int opt_level, std::string& error) {
  static const bool init = [] {
    LLVMInitializeX86TargetInfo();
    LLVMInitializeX86Target();
    LLVMInitializeX86TargetMC();
    LLVMInitializeX86AsmPrinter();
    LLVMInitializeX86AsmParser();
    return true;
  }();
  (void)init;

  auto mem = llvm::makeIntrusiveRefCnt<llvm::vfs::InMemoryFileSystem>();
  for (const HeaderFile& h : headers)
    mem->addFile("C:/ffxii-headers/" + h.name, 0,
                 llvm::MemoryBuffer::getMemBuffer(llvm::StringRef(h.data, h.size), h.name, false));
  auto fs = llvm::makeIntrusiveRefCnt<llvm::vfs::OverlayFileSystem>(llvm::vfs::getRealFileSystem());
  fs->pushOverlay(mem);

  const std::string opt = "-O" + std::to_string(opt_level);
  // The same options as the developer build (CMakeLists.txt, ffxii_lifted).
  std::vector<const char*> args = {
      "-triple", "x86_64-w64-windows-gnu", opt.c_str(), "-emit-obj", "-clear-ast-before-backend",
      "-disable-llvm-verifier", "-discard-value-names", "-mrelocation-model", "pic",
      "-pic-level", "2", "-mframe-pointer=none", "-relaxed-aliasing", "-fmath-errno",
      "-ffp-contract=off", "-fno-rounding-math", "-mconstructor-aliases", "-funwind-tables=2",
      "-fno-sized-deallocation", "-fno-use-init-array", "-target-cpu", "x86-64", "-tune-cpu",
      "generic", "-std=gnu++20", "-fdeprecated-macro", "-fno-use-cxa-atexit",
      "-fgnuc-version=4.2.1", "-fcxx-exceptions", "-fexceptions",
      "-exception-model=seh", "-vectorize-loops", "-faddrsig", "-nostdsysteminc", "-nobuiltininc",
      "-internal-isystem", "C:/ffxii-headers/std", "-I", "C:/ffxii-headers", "-D", "NDEBUG", "-D", "FFXII_CODE_DLL=1",
      "-w", "-o", object.c_str(), "-x", "c++", source.c_str()};

  std::string text;
  llvm::raw_string_ostream os(text);
  auto inv = std::make_shared<clang::CompilerInvocation>();
  clang::DiagnosticOptions dopts;
  auto diags = clang::CompilerInstance::createDiagnostics(
      *fs, dopts, new clang::TextDiagnosticPrinter(os, dopts));
  if (!clang::CompilerInvocation::CreateFromArgs(*inv, args, *diags)) {
    error = "compiler options: " + text;
    return false;
  }
  clang::CompilerInstance ci(inv);
  ci.setVirtualFileSystem(fs);
  ci.createDiagnostics(new clang::TextDiagnosticPrinter(os, ci.getDiagnosticOpts()));
  clang::EmitObjAction act;
  const bool ok = ci.ExecuteAction(act);
  if (!ok) error = text.empty() ? "compile failed" : text;
  return ok;
}

bool Link(const std::vector<std::string>& args, std::string& error) {
  std::vector<const char*> a = {"lld-link"};
  for (const std::string& s : args) a.push_back(s.c_str());
  std::string text;
  llvm::raw_string_ostream os(text);
  const lld::DriverDef drivers[] = {{lld::WinLink, &lld::coff::link}};
  const lld::Result r = lld::lldMain(a, os, os, drivers);
  if (r.retCode) error = text.empty() ? "link failed" : text;
  return r.retCode == 0;
}

}  // namespace ffxii::builder
