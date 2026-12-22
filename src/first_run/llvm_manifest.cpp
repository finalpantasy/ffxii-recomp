// lld can merge Windows manifests through libxml2. The game-code DLL has no
// manifest, so these replace LLVMWindowsManifest and libxml2 stays out.
#include <llvm/Support/MemoryBuffer.h>
#include <llvm/WindowsManifest/WindowsManifestMerger.h>
namespace llvm::windows_manifest {
class WindowsManifestMerger::WindowsManifestMergerImpl {};
WindowsManifestMerger::WindowsManifestMerger() = default;
WindowsManifestMerger::~WindowsManifestMerger() = default;
Error WindowsManifestMerger::merge(MemoryBufferRef) { return Error::success(); }
std::unique_ptr<MemoryBuffer> WindowsManifestMerger::getMergedManifest() { return nullptr; }
bool isAvailable() { return false; }
}
